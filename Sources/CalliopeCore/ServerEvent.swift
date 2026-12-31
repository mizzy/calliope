import Foundation

public enum ServerEvent: Equatable, Sendable {
    case executableMissing
    case launchFailed(domain: ErrorDomain, code: Int)
    case invalidResponse
    case exited(code: Int32)
    case signaled(signal: Int32)
    case restarting(seconds: TimeInterval)
    case readFailed(errno: Int32)
    case startAfterStop
    case ready
    case learningClearFailed
    case pingFailed(PingFailure)
    case stderr(StderrLine)
    case stderrHidden

    public enum ErrorDomain: String, Sendable {
        case cocoa = "NSCocoaErrorDomain"
        case posix = "NSPOSIXErrorDomain"
        case osStatus = "NSOSStatusErrorDomain"
        case mach = "NSMachErrorDomain"
        case unknown
    }

    public enum PingFailure: Equatable, Sendable {
        case invalidRequest
        case invalidResponse
        case remote(code: Int)
        case timeout
        case disconnected

        public init(_ error: ServerError) {
            switch error {
            case .invalidRequest: self = .invalidRequest
            case .invalidResponse: self = .invalidResponse
            case .remote(let code, _): self = .remote(code: code)
            case .timeout: self = .timeout
            case .disconnected: self = .disconnected
            }
        }
    }

    public struct StderrLine: Equatable, Sendable {
        fileprivate let text: String

        // 子プロセスの構造化ログだけを受け取る。
        init?(_ data: Data) {
            guard data.count <= 200,
                  let text = String(data: data, encoding: .utf8),
                  text.range(of: #"\Aevent=[a-z_]+( [a-z_]+=[A-Za-z0-9_.:-]+)*\z"#, options: .regularExpression) != nil else { return nil }
            self.text = text
        }
    }

    public static func launchFailed(_ error: NSError) -> Self {
        .launchFailed(domain: ErrorDomain(rawValue: error.domain) ?? .unknown, code: error.code)
    }

    public var line: String {
        switch self {
        case .executableMissing: return "event=executable_missing"
        case .launchFailed(let domain, let code): return "event=launch_failed domain=\(domain.rawValue) code=\(code)"
        case .invalidResponse: return "event=invalid_response"
        case .exited(let code): return "event=exited code=\(code)"
        case .signaled(let signal): return "event=signaled signal=\(signal)"
        case .restarting(let seconds): return "event=restarting seconds=\(seconds)"
        case .readFailed(let errno): return "event=read_failed errno=\(errno)"
        case .startAfterStop: return "event=start_after_stop"
        case .ready: return "event=ready"
        case .learningClearFailed: return "event=learning_clear_failed"
        case .pingFailed(let failure):
            switch failure {
            case .invalidRequest: return "event=ping_failed kind=invalid_request"
            case .invalidResponse: return "event=ping_failed kind=invalid_response"
            case .remote(let code): return "event=ping_failed kind=remote code=\(code)"
            case .timeout: return "event=ping_failed kind=timeout"
            case .disconnected: return "event=ping_failed kind=disconnected"
            }
        case .stderr(let line): return line.text
        case .stderrHidden: return "event=stderr_hidden"
        }
    }
}
