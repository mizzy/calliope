import Foundation

/// stop()後はstartできない。再び起動する場合は新しいインスタンスを作る。
/// インスタンスの解放前にstop()を呼ばないと、子プロセスの再起動を続ける。
public final class ServerProcess {
    // 共有状態はqueueだけで読み書きし、パイプの読み書きは別のバックグラウンド処理に任せる。
    private let queue = DispatchQueue(label: "calliope.server.state")
    private let writeQueue = DispatchQueue(label: "calliope.server.stdin", qos: .utility)
    private let executableURL: URL
    private let arguments: [String]
    private let completionQueue: DispatchQueue
    private let log: (ServerEvent) -> Void
    private var process: Process?
    private var input: FileHandle?
    private var pending = PendingRequests()
    private var backoff: RestartBackoff
    private var onStart: (() -> Void)?
    private var started = false
    private var stopped = false
    private var missingExecutableLogged = false

    /// - Parameter log:複数のスレッドから呼び出されるため、スレッド安全なクロージャーを渡す。
    public init(
        executableURL: URL, arguments: [String] = [], completionQueue: DispatchQueue = .main,
        firstRestartDelay: TimeInterval = 1, log: @escaping (ServerEvent) -> Void
    ) {
        self.executableURL = executableURL
        self.arguments = arguments
        self.completionQueue = completionQueue
        self.log = log
        backoff = RestartBackoff(firstDelay: firstRestartDelay)
    }

    public func start(onStart: @escaping () -> Void) {
        queue.async {
            guard !self.stopped else {
                self.log(.startAfterStop)
                return
            }
            guard !self.started else { return }
            self.started = true
            self.onStart = onStart
            self.launch()
        }
    }

    public func send<Params: Encodable, Response: Decodable>(
        method: String, params: Params, timeout: TimeInterval, completion: @escaping (Result<Response, ServerError>) -> Void
    ) {
        queue.async {
            guard let process = self.process, process.isRunning, let input = self.input else {
                self.completionQueue.async { completion(.failure(ServerError.disconnected)) }
                return
            }
            let id = self.pending.add { result in
                self.completionQueue.async {
                    let decoded: Result<Response, ServerError> = result.flatMap { data in
                        do {
                            return .success(try JSONDecoder().decode(Response.self, from: data))
                        } catch {
                            return .failure(.invalidResponse)
                        }
                    }
                    completion(decoded)
                }
            }
            self.queue.asyncAfter(deadline: .now() + timeout) {
                guard self.process === process, self.pending.timeOut(id: id) else { return }
                if process.isRunning { kill(process.processIdentifier, SIGKILL) }
            }
            do {
                let data = try JSONRPCCodec.encodeRequest(id: id, method: method, params: params)
                self.writeQueue.async {
                    do {
                        try input.write(contentsOf: data)
                    } catch {
                        self.queue.async {
                            self.pending.complete(id: id, result: .failure(ServerError.disconnected))
                            if self.process === process, process.isRunning { kill(process.processIdentifier, SIGKILL) }
                        }
                    }
                }
            } catch {
                self.pending.complete(id: id, result: .failure(.invalidRequest))
            }
        }
    }

    public func stop() async {
        let child: Process? = await withCheckedContinuation { continuation in
            queue.async {
                self.stopped = true
                self.onStart = nil
                let child = self.process
                self.process = nil
                if let input = self.input { self.writeQueue.async { try? input.close() } }
                self.input = nil
                self.pending.failAll()
                if let child, child.isRunning { kill(child.processIdentifier, SIGKILL) }
                continuation.resume(returning: child)
            }
        }
        if let child {
            await withCheckedContinuation { continuation in
                DispatchQueue.global(qos: .utility).async {
                    child.waitUntilExit()
                    continuation.resume()
                }
            }
        }
    }

    private func launch() {
        guard !stopped, process == nil else { return }
        guard FileManager.default.isExecutableFile(atPath: executableURL.path) else {
            if !missingExecutableLogged {
                missingExecutableLogged = true
                log(.executableMissing)
            }
            scheduleRestart(afterUptime: 0, logRestart: false)
            return
        }
        let child = Process()
        let stdin = Pipe()
        let stdout = Pipe()
        let stderr = Pipe()
        child.executableURL = executableURL
        child.arguments = arguments
        child.standardInput = stdin
        child.standardOutput = stdout
        child.standardError = stderr
        let launchedAt = ProcessInfo.processInfo.systemUptime
        let stdoutDone = DispatchGroup()
        stdoutDone.enter()
        child.terminationHandler = { [weak self] child in
            guard let self else { return }
            let uptime = ProcessInfo.processInfo.systemUptime - launchedAt
            stdoutDone.notify(queue: self.queue) { self.terminated(child, uptime: uptime) }
        }
        do {
            try child.run()
        } catch {
            for pipe in [stdin, stdout, stderr] {
                try? pipe.fileHandleForReading.close()
                try? pipe.fileHandleForWriting.close()
            }
            stdoutDone.leave()
            log(.launchFailed(error as NSError))
            scheduleRestart(afterUptime: 0)
            return
        }
        missingExecutableLogged = false
        process = child
        input = stdin.fileHandleForWriting
        try? stdin.fileHandleForReading.close()
        try? stdout.fileHandleForWriting.close()
        try? stderr.fileHandleForWriting.close()
        readLines(from: stdout.fileHandleForReading, onEOF: { stdoutDone.leave() }) { [weak self, weak child] line in
            guard let self, let child else { return }
            // 各行をqueueへ届け終えてからEOFを通知し、終了直前の応答も処理する。
            self.queue.sync {
                guard self.process === child else { return }
                do {
                    let response = try JSONRPCCodec.decodeResponse(line)
                    self.pending.complete(id: response.id, result: response.result)
                } catch {
                    self.log(.invalidResponse)
                }
            }
        }
        var stderrHidden = false
        readLines(from: stderr.fileHandleForReading) { [log] line in
            if let line = ServerEvent.StderrLine(line) {
                log(.stderr(line))
            } else if !stderrHidden {
                stderrHidden = true
                log(.stderrHidden)
            }
        }
        if let onStart { completionQueue.async(execute: onStart) }
    }

    private func terminated(_ child: Process, uptime: TimeInterval) {
        guard process === child else { return }
        process = nil
        if let input { writeQueue.async { try? input.close() } }
        input = nil
        pending.failAll()
        if child.terminationReason == .uncaughtSignal {
            log(.signaled(signal: child.terminationStatus))
        } else {
            log(.exited(code: child.terminationStatus))
        }
        scheduleRestart(afterUptime: uptime)
    }

    private func scheduleRestart(afterUptime uptime: TimeInterval, logRestart: Bool = true) {
        guard !stopped else { return }
        let delay = backoff.nextDelay(afterUptime: uptime)
        if logRestart { log(.restarting(seconds: delay)) }
        queue.asyncAfter(deadline: .now() + delay) { self.launch() }
    }

    private func readLines(from handle: FileHandle, onEOF: @escaping () -> Void = {}, receive: @escaping (Data) -> Void) {
        DispatchQueue.global(qos: .utility).async {
            defer {
                try? handle.close()
                onEOF()
            }
            var splitter = LineSplitter()
            var buffer = [UInt8](repeating: 0, count: 64 * 1024)
            let descriptor = handle.fileDescriptor
            while true {
                let count = buffer.withUnsafeMutableBytes { bytes in
                    read(descriptor, bytes.baseAddress, bytes.count)
                }
                if count == 0 { break }
                if count < 0 {
                    let readError = errno
                    if readError == EINTR { continue }
                    self.log(.readFailed(errno: readError))
                    break
                }
                for line in splitter.append(Data(buffer.prefix(count))) where !line.isEmpty {
                    receive(line)
                }
            }
            for line in splitter.append(Data([0x0A])) where !line.isEmpty { receive(line) }
        }
    }
}
