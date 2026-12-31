import Foundation
import Testing
@testable import CalliopeCore

@Suite(.serialized)
struct ServerProcessTests {
    @Test
    func startAfterStopIsRejectedAndLogged() async throws {
        try await withServer(arguments: ["-c", roundTripScript]) { fixture in
            try await fixture.waitForStart()
            await fixture.server.stop()
            let before = await fixture.numberOfStarts()
            fixture.start()
            await fixture.server.stop()
            let after = await fixture.numberOfStarts()
            let logs = await fixture.collectedLogs()
            #expect(after == before)
            #expect(logs == [.startAfterStop])
        }
    }

    @Test
    func repeatedStartWhileRunningIsSilent() async throws {
        try await withServer(arguments: ["-c", roundTripScript]) { fixture in
            try await fixture.waitForStart()
            fixture.start()
            await fixture.server.stop()
            let count = await fixture.numberOfStarts()
            let logs = await fixture.collectedLogs()
            #expect(count == 1)
            #expect(logs.isEmpty)
        }
    }

    @Test
    func responseIsDecodedOnCompletionQueue() async throws {
        struct Response: Decodable, Sendable {
            let onExpectedQueue: Bool

            init(from decoder: any Decoder) throws {
                onExpectedQueue = DispatchQueue.getSpecific(key: responseDecodingQueueKey) == true
            }
        }
        try await withServer(arguments: ["-c", roundTripScript]) { fixture in
            fixture.markDecodingQueue()
            try await fixture.waitForStart()
            let replies = AsyncStream<Result<Response, ServerError>>.makeStream()
            fixture.server.send(method: "ping", params: EmptyParams(), timeout: 5) {
                (result: Result<Response, ServerError>) in replies.continuation.yield(result)
            }
            let reply = try await next(replies.stream)
            #expect(try reply.get().onExpectedQueue)
        }
    }

    @Test(arguments: [
        #"{"jsonrpc":"2.0","id":1,"result":{},"error":{"code":-1,"message":"error"}}"#,
        #"{"jsonrpc":"2.0","id":1}"#,
    ])
    func malformedResponseFailsWithoutKillingChild(response: String) async throws {
        let script = "IFS= read -r line; printf '%s\\n' '\(response)'; "
            + #"IFS= read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{}}'; while IFS= read -r line; do :; done"#
        try await withServer(arguments: ["-c", script]) { fixture in
            try await fixture.waitForStart()
            fixture.send()
            let first = try await fixture.waitForReply()
            try #require(first == .failure(.invalidResponse))
            fixture.send()
            let second = try await fixture.waitForReply()
            #expect(second == .success)
            await fixture.server.stop()
            let starts = await fixture.numberOfStarts()
            let logs = await fixture.collectedLogs()
            #expect(starts == 1)
            #expect(!logs.contains {
                switch $0 {
                case .exited, .signaled, .restarting: return true
                default: return false
                }
            })
        }
    }

    @Test(.enabled(
        if: ProcessInfo.processInfo.environment["CALLIOPE_SERVER_PATH"] != nil,
        "CALLIOPE_SERVER_PATHが未設定です。make testで実サーバーとの結合テストを実行します。"
    ))
    func realServerPing() async throws {
        let path = try #require(ProcessInfo.processInfo.environment["CALLIOPE_SERVER_PATH"])
        try await withServer(executableURL: URL(fileURLWithPath: path), arguments: []) { fixture in
            try await fixture.waitForStart()
            fixture.send(timeout: 30)
            let reply = try await fixture.waitForReply(timeout: .seconds(30))
            #expect(reply == .success)
        }
    }

    @Test(.enabled(
        if: ProcessInfo.processInfo.environment["CALLIOPE_SERVER_PATH"] != nil
            && ProcessInfo.processInfo.environment["CALLIOPE_DICTIONARY_PATH"] != nil,
        "CALLIOPE_SERVER_PATHまたはCALLIOPE_DICTIONARY_PATHが未設定です。make testで実行します。"
    ), arguments: [
        ("nihongowonyuuryokusuru", "にほんごをにゅうりょくする", "日本語を入力する"),
        ("sushi", "すし", "寿司"),
        (
            "kyouhaiitenkidesuka?", "きょうはいいてんきですか？",
            "今日はいい天気ですか？"
        ),
    ])
    func realServerConversionUpdatesSession(
        input: String, expectedReading: String, expectedText: String
    ) async throws {
        let executable = try #require(ProcessInfo.processInfo.environment["CALLIOPE_SERVER_PATH"])
        let dictionary = try #require(ProcessInfo.processInfo.environment["CALLIOPE_DICTIONARY_PATH"])
        try await withServer(executableURL: URL(fileURLWithPath: executable), arguments: [dictionary]) { fixture in
            try await fixture.waitForStart()
            // 起動通知は辞書の読み込み完了を保証しないため、pingの応答を待つ。
            fixture.send(timeout: 30)
            let ready = try await fixture.waitForReply(timeout: .seconds(30))
            try #require(ready == .success)
            var session = InputSession(correctsTypos: { false })
            for character in input { _ = session.handle(.character(character)) }
            #expect(session.markedText == expectedReading)
            let effect = try #require(session.handle(.space(shift: false)).effect)
            guard case .requestConversion(let id, let reading, let segmentation, let context, _) = effect else {
                Issue.record("Spaceで変換要求が必要")
                return
            }
            #expect(reading == expectedReading)
            #expect(segmentation == .automatic)
            let replies = AsyncStream<Result<ConversionReply, ServerError>>.makeStream()
            fixture.server.send(method: "convert", params: ConversionParams(reading: reading, limit: 10, segmentation: segmentation, context: context), timeout: 30) {
                (result: Result<ConversionReply, ServerError>) in replies.continuation.yield(result)
            }
            #expect(session.markedText == reading)
            let drawability = EmojiDrawability()
            let reply = try await next(replies.stream, timeout: .seconds(30))
                .map { $0.result(isDrawableEmoji: drawability.isDrawable) }
            let segments = try reply.get().segments
            #expect(segments.map { $0.candidates[0] }.joined() == expectedText)
            if expectedReading == "すし" {
                #expect(segments.last?.candidates.last == "🍣")
            }
            let update = session.receiveConversion(id: id, result: reply)
            let result = try #require(update)
            #expect(result.refreshMarkedText)
            #expect(session.markedText == expectedText)
            for (index, segment) in segments.enumerated() {
                if index > 0 { _ = session.handle(.right(shift: false)) }
                let selection = try #require(session.candidateSelection)
                #expect(selection.candidates == segment.candidates)
                #expect(selection.candidates.contains(segment.reading))
            }
            for _ in 1..<segments.count { _ = session.handle(.left(shift: false)) }
            let resizeEffect = try #require(session.handle(.left(shift: true)).effect)
            guard case .requestConversion(let resizeID, let resizeReading, let resizeSegmentation, let resizeContext, _) = resizeEffect else {
                Issue.record("Shift+左で再変換要求が必要")
                return
            }
            #expect(resizeSegmentation == .resegmentTail([segments[0].reading.unicodeScalars.count - 1]))
            let resizedReplies = AsyncStream<Result<ConversionReply, ServerError>>.makeStream()
            fixture.server.send(method: "convert", params: ConversionParams(
                reading: resizeReading, limit: 10, segmentation: resizeSegmentation, context: resizeContext
            ), timeout: 30) {
                (result: Result<ConversionReply, ServerError>) in resizedReplies.continuation.yield(result)
            }
            #expect(session.markedText == expectedText)
            let resizedReply = try await next(resizedReplies.stream, timeout: .seconds(30))
                .map { $0.result(isDrawableEmoji: drawability.isDrawable) }
            let resizedSegments = try resizedReply.get().segments
            #expect(resizedSegments.map(\.reading).joined() == expectedReading)
            #expect(resizedSegments[0].reading.unicodeScalars.count == segments[0].reading.unicodeScalars.count - 1)
            #expect(session.receiveConversion(id: resizeID, result: resizedReply) != nil)
            let resizedText = resizedSegments.map { $0.candidates[0] }.joined()
            #expect(session.markedText == resizedText)
            #expect(session.handle(.enter).update.commit == resizedText)
        }
    }

    @Test(.enabled(
        if: ProcessInfo.processInfo.environment["CALLIOPE_SERVER_PATH"] != nil
            && ProcessInfo.processInfo.environment["CALLIOPE_DICTIONARY_PATH"] != nil,
        "実サーバーと実辞書が必要です。make testで実行します。"
    ), arguments: [
        ("onegiashimasu", "おねぎあします", "おねがいします"),
        ("arigtaou", "ありgたおう", "ありがとう"),
        ("ohayougozaimasu", "おはようございます", Optional<String>.none),
        ("shiryouwookurimasu", "しりょうをおくります", Optional<String>.none),
        ("10punmattekudasai", "10ぷんまってください", Optional<String>.none),
        ("kaigiha15jikaradesu", "かいぎは15じからです", Optional<String>.none),
        ("2026nen12gatsu31nichi", "2026ねん12がつ31にち", Optional<String>.none),
        ("jikangatarimasen", "じかんがたりません", Optional<String>.none),
        ("okanehatarimasuka", "おかねはたりますか", Optional<String>.none),
        ("nandemokuemasu", "なんでもくえます", Optional<String>.none),
        ("mizumoharimasen", "みずもはりません", Optional<String>.none),
        ("koppuhawarimasen", "こっぷはわりません", Optional<String>.none),
    ])
    func realServerTypoConversionUsesAllGeneratedAlternatives(
        input: String, original: String, corrected: String?
    ) async throws {
        let executable = try #require(ProcessInfo.processInfo.environment["CALLIOPE_SERVER_PATH"])
        let dictionary = try #require(ProcessInfo.processInfo.environment["CALLIOPE_DICTIONARY_PATH"])
        try await withServer(executableURL: URL(fileURLWithPath: executable), arguments: [dictionary]) { fixture in
            try await fixture.waitForStart()
            var session = InputSession(correctsTypos: { true })
            for character in input { _ = session.handle(.character(character)) }
            let pendingN = input.hasSuffix("n") && !input.hasSuffix("nn")
            #expect(session.markedText == (pendingN ? String(original.dropLast()) + "n" : original))
            let effect = try #require(session.handle(.space(shift: false)).effect)
            #expect(session.markedText == original)
            guard case .requestConversion(let id, let reading, let segmentation, let context, let alternatives) = effect else { return }
            if input.contains(where: { $0.isASCII && $0.isNumber }) {
                #expect(alternatives == nil)
            } else {
                try #require(alternatives != nil)
            }
            let replies = AsyncStream<Result<ConversionReply, ServerError>>.makeStream()
            fixture.server.send(method: "convert", params: ConversionParams(
                reading: reading, limit: 10, segmentation: segmentation, context: context, alternatives: alternatives
            ), timeout: 30) { (result: Result<ConversionReply, ServerError>) in
                replies.continuation.yield(result)
            }
            let reply = try await next(replies.stream, timeout: .seconds(30)).map { $0.result(isDrawableEmoji: { _ in false }) }
            let conversion = try reply.get()
            #expect(conversion.correctedReading == corrected)
            #expect(conversion.segments.map(\.reading).joined() == (corrected ?? original))
            #expect(session.receiveConversion(id: id, result: reply) != nil)
            let selection = try #require(session.candidateSelection)
            #expect(selection.correctionDisplayText == corrected.map { typoCorrectionDisplayText(original: original, corrected: $0) })
            _ = session.handle(.backspace)
            #expect(session.markedText == original)
            if corrected != nil {
                let retry = try #require(session.handle(.space(shift: false)).effect)
                guard case .requestConversion(_, let reading, _, _, let alternatives) = retry else { return }
                #expect(reading == original)
                #expect(alternatives == nil)
            }
        }
    }

    @Test
    func deliversTypedResult() async throws {
        struct Response: Decodable, Sendable {
            let text: String
        }
        try await withServer(arguments: [
            "-c", #"IFS= read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"text":"漢字"}}'"#,
        ]) { fixture in
            try await fixture.waitForStart()
            let replies = AsyncStream<Result<Response, ServerError>>.makeStream()
            fixture.server.send(method: "convert", params: EmptyParams(), timeout: 5) {
                (result: Result<Response, ServerError>) in replies.continuation.yield(result)
            }
            let reply = try await next(replies.stream)
            #expect(try reply.get().text == "漢字")
        }
    }

    @Test
    func encodingFailureIsInvalidRequest() async throws {
        struct Params: Encodable {
            let value: Double
        }
        try await withServer(arguments: ["-c", roundTripScript]) { fixture in
            try await fixture.waitForStart()
            let replies = AsyncStream<Result<EmptyResult, ServerError>>.makeStream()
            fixture.server.send(method: "ping", params: Params(value: .nan), timeout: 5) {
                (result: Result<EmptyResult, ServerError>) in replies.continuation.yield(result)
            }
            let reply = try await next(replies.stream)
            guard case .failure(let error) = reply else {
                Issue.record("符号化できない要求は失敗する必要がある")
                return
            }
            #expect(error == .invalidRequest)
        }
    }

    @Test
    func mismatchedResultIsInvalidResponse() async throws {
        struct Response: Decodable, Sendable {
            let text: String
        }
        try await withServer(arguments: ["-c", roundTripScript]) { fixture in
            try await fixture.waitForStart()
            let replies = AsyncStream<Result<Response, ServerError>>.makeStream()
            fixture.server.send(method: "ping", params: EmptyParams(), timeout: 5) {
                (result: Result<Response, ServerError>) in replies.continuation.yield(result)
            }
            let reply = try await next(replies.stream)
            guard case .failure(let error) = reply else {
                Issue.record("要求した型に復号できない結果は失敗する必要がある")
                return
            }
            #expect(error == .invalidResponse)
        }
    }

    @Test
    func deliversRemoteError() async throws {
        try await withServer(arguments: [
            "-c", #"IFS= read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"Method not found"}}'"#,
        ]) { fixture in
            try await fixture.waitForStart()
            fixture.send()
            let reply = try await fixture.waitForReply()
            #expect(reply == .failure(.remote(code: -32601, message: "Method not found")))
        }
    }

    @Test
    func roundTrip() async throws {
        try await withServer(arguments: ["-c", roundTripScript]) { fixture in
            try await fixture.waitForStart()
            fixture.send()
            let reply = try await fixture.waitForReply()
            #expect(reply == .success)
        }
    }

    @Test
    func responseLargerThanReadBufferIsDelivered() async throws {
        try await withServer(arguments: [
            "-c", #"IFS= read -r line; printf '{"jsonrpc":"2.0","id":1,"result":{},"padding":"'; printf '%131072s' ''; printf '"}\n'"#,
        ]) { fixture in
            try await fixture.waitForStart()
            fixture.send()
            let reply = try await fixture.waitForReply()
            #expect(reply == .success)
        }
    }

    @Test
    func immediateExitFailsRequestsAsDisconnected() async throws {
        try await withServer(arguments: ["-c", "exit 3"], firstDelay: 5) { fixture in
            try await fixture.waitForStart()
            let event = try await next(fixture.logs)
            #expect(event == .exited(code: 3))
            fixture.send()
            let reply = try await fixture.waitForReply()
            #expect(reply == .failure(.disconnected))
        }
    }

    @Test
    func launchFailureHidesExecutablePath() async throws {
        let executable = FileManager.default.temporaryDirectory.appendingPathComponent("秘密の登録語-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: executable) }
        try "#!/Users/private/秘密の登録語\n".write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: executable.path)
        try await withServer(executableURL: executable, arguments: [], firstDelay: 5) { fixture in
            let event = try await next(fixture.logs)
            guard case .launchFailed = event else {
                Issue.record("起動失敗の通知が必要")
                return
            }
            #expect(!event.line.contains("秘密の登録語"))
            #expect(!event.line.contains(executable.path))
            #expect(!event.line.contains("/Users/"))
        }
    }

    @Test
    func unreadableResponseHidesContents() async throws {
        let script = #"printf '%s\n' '/Users/private/秘密の登録語'; "# + roundTripScript
        try await withServer(arguments: ["-c", script]) { fixture in
            let event = try await next(fixture.logs)
            #expect(event == .invalidResponse)
            #expect(event.line == "event=invalid_response")
        }
    }

    @Test
    func stderrHidesUnstructuredLinesOncePerChild() async throws {
        let drained = AsyncStream<Void>.makeStream()
        let script = #"printf '%s\n' '/Users/private/秘密の登録語' 'https://secret.example/repo.git' 'event=drained' '別の秘密の語' >&2; IFS= read -r line; exit 3"#
        try await withServer(arguments: ["-c", script], onLog: { event in
            if event.line == "event=drained" { drained.continuation.yield(()) }
        }) { fixture in
            try await fixture.waitForStart()
            _ = try await next(drained.stream)
            fixture.send()
            try await fixture.waitForStart()
            _ = try await next(drained.stream)
            await fixture.server.stop()
            let logs = await fixture.collectedLogs()
            #expect(logs.filter { $0 == .stderrHidden }.count == 2)
            #expect(logs.filter { $0.line == "event=drained" }.count == 2)
            #expect(!logs.contains { $0.line.contains("秘密") || $0.line.contains("/Users/") || $0.line.contains("secret.example") })
        }
    }

    @Test
    func emptyStderrLinesAreIgnored() async throws {
        let drained = try #require(ServerEvent.StderrLine(Data("event=drained".utf8)))
        let script = #"printf '\n\nevent=drained\n' >&2; "# + roundTripScript
        try await withServer(arguments: ["-c", script]) { fixture in
            let event = try await next(fixture.logs)
            #expect(event == .stderr(drained))
        }
    }

    @Test
    func stderrEventAt200CharactersIsForwarded() async throws {
        let line = "event=" + String(repeating: "a", count: 194)
        let script = "printf '%s\\n' '\(line)' >&2; " + roundTripScript
        try await withServer(arguments: ["-c", script]) { fixture in
            let event = try await next(fixture.logs)
            #expect(event.line == line)
            #expect(event.line.count == 200)
        }
    }

    @Test(arguments: [
        "event=" + String(repeating: "あ", count: 210),
        "event=" + String(repeating: "a", count: 195),
        "event=panic location=/Users/private/main.rs:42",
        "event=sync_failed reason=user@example.com",
        "event=sync_failed reason=secret%20word",
        "event=ready\u{1B}",
    ])
    func invalidStderrEventsAreHidden(line: String) async throws {
        let script = "printf '%s\\n' '\(line)' >&2; " + roundTripScript
        try await withServer(arguments: ["-c", script]) { fixture in
            let event = try await next(fixture.logs)
            #expect(event == .stderrHidden)
        }
    }

    @Test
    func signalIsDistinguishedFromExitCode() async throws {
        try await withServer(arguments: ["-c", "kill -KILL $$"], firstDelay: 5) { fixture in
            let event = try await next(fixture.logs)
            #expect(event == .signaled(signal: SIGKILL))
        }
    }

    @Test
    func immediateExitIsRestarted() async throws {
        try await withServer(arguments: ["-c", "exit 3"]) { fixture in
            try await fixture.waitForStart()
            try await fixture.waitForStart()
        }
    }

    @Test
    func closedStdinIsReportedAsDisconnectedAndRestarted() async throws {
        try await withServer(arguments: [
            "-c", #"exec 0<&-; printf 'stdin closed\n' >&2; exec /bin/sleep 100"#,
        ]) { fixture in
            try await fixture.waitForStart()
            _ = try await next(fixture.logs) { $0 == .stderrHidden }
            fixture.send()
            let reply = try await fixture.waitForReply()
            #expect(reply == .failure(.disconnected))
            try await fixture.waitForStart()
        }
    }

    @Test
    func repeatedStartWhileExecutableIsMissingIsIgnored() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let executable = directory.appendingPathComponent("server")
        let missing = AsyncStream<Void>.makeStream()
        let secondStart = AsyncStream<Void>.makeStream()
        let gate = DispatchSemaphore(value: 0)
        defer { gate.signal() }
        try await withServer(executableURL: executable, arguments: [], onLog: { message in
            if message == .executableMissing {
                missing.continuation.yield(())
                _ = gate.wait(timeout: .now() + 15)
            }
        }) { fixture in
            _ = try await next(missing.stream)
            fixture.server.start { secondStart.continuation.yield(()) }
            try ("#!/bin/sh\n" + roundTripScript + "\n").write(to: executable, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: executable.path)
            gate.signal()
            try await fixture.waitForStart()
            await fixture.server.stop()
            _ = await fixture.numberOfStarts()
            secondStart.continuation.finish()
            var secondCallbacks = 0
            for await _ in secondStart.stream { secondCallbacks += 1 }
            #expect(secondCallbacks == 0)
        }
    }

    @Test
    func silentChildIsKilledAndRestarted() async throws {
        try await expectTimeoutAndRestart(executableURL: URL(fileURLWithPath: "/bin/sleep"), arguments: ["100"])
    }

    @Test
    func childIgnoringSIGTERMIsKilledAndRestarted() async throws {
        // execでSIGTERMの無視を引き継ぎ、孫プロセスを残さずに検証する。
        try await expectTimeoutAndRestart(
            arguments: ["-c", #"trap "" TERM; printf 'ignoring TERM\n' >&2; exec /bin/sleep 100"#],
            waitForStderr: true
        )
    }

    @Test
    func stoppedChildIsKilledAndRestarted() async throws {
        try await expectTimeoutAndRestart(
            arguments: ["-c", #"printf 'stopping\n' >&2; kill -STOP $$"#], waitForStderr: true
        )
    }

    @Test
    func lastResponseBeforeExitIsDelivered() async throws {
        for _ in 0..<5 {
            try await withServer(arguments: [
                "-c", #"IFS= read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{}}'"#,
            ]) { fixture in
                try await fixture.waitForStart()
                fixture.send()
                let reply = try await fixture.waitForReply()
                #expect(reply == .success)
            }
        }
    }

    @Test
    func missingExecutableIsRetriedWhenItReappears() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let executable = directory.appendingPathComponent("server")
        let missing = AsyncStream<Result<Void, Error>>.makeStream()
        let ready = AsyncStream<Void>.makeStream()
        var created = false
        try await withServer(executableURL: executable, arguments: [], onLog: { message in
            if message == .stderrHidden {
                ready.continuation.yield(())
                return
            }
            guard message == .executableMissing else { return }
            do {
                if !created {
                    created = true
                    // 最初の欠落ログ内で作成し、テストタスクの再開が遅くてもバックオフを進ませない。
                    try ("#!/bin/sh\nprintf '%s\\n' 'script loaded' >&2\n" + responseAndExitScript + "\n").write(
                        to: executable, atomically: true, encoding: .utf8
                    )
                    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: executable.path)
                }
                missing.continuation.yield(.success(()))
            } catch {
                missing.continuation.yield(.failure(error))
            }
        }) { fixture in
            let creation = try await next(missing.stream)
            try creation.get()
            try await fixture.waitForStart()
            _ = try await next(ready.stream)
            try FileManager.default.removeItem(at: executable)
            fixture.send()
            let reply = try await fixture.waitForReply()
            #expect(reply == .success)
            let missingAgain = try await next(missing.stream)
            try missingAgain.get()
            await fixture.server.stop()
            let logs = await fixture.collectedLogs()
            #expect(logs.filter { $0 == .executableMissing }.count == 2)
            #expect(logs.filter { if case .restarting = $0 { return true }; return false }.count == 1)
        }
    }

    @Test
    func missingExecutableIsLoggedOnceAndRetriedSilently() async throws {
        let executable = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString).appendingPathComponent("missing-server")
        let missing = AsyncStream<Void>.makeStream()
        try await withServer(executableURL: executable, arguments: [], onLog: { message in
            if message == .executableMissing { missing.continuation.yield(()) }
        }) { fixture in
            _ = try await next(missing.stream)
            try await Task.sleep(for: .seconds(1))
            await fixture.server.stop()
            let logs = await fixture.collectedLogs()
            #expect(logs == [.executableMissing])
        }
    }

    @Test
    func stopPreventsScheduledRelaunch() async throws {
        try await withServer(arguments: ["-c", "exit 3"], firstDelay: 1) { fixture in
            try await fixture.waitForStart()
            _ = try await next(fixture.logs) { if case .restarting = $0 { return true }; return false }
            await fixture.server.stop()
            let before = await fixture.numberOfStarts()
            try await Task.sleep(for: .milliseconds(1500))
            let after = await fixture.numberOfStarts()
            #expect(after == before)
        }
    }
}

private let roundTripScript = #"while IFS= read -r line; do printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{}}'; done"#
private let responseAndExitScript = #"IFS= read -r line; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{}}'"#
private let responseDecodingQueueKey = DispatchSpecificKey<Bool>()

private enum Reply: Equatable, Sendable {
    case success
    case failure(ServerError)
}

private enum WaitError: Error {
    case timedOut
    case streamEnded
}

private func next<Value: Sendable>(
    _ stream: AsyncStream<Value>, timeout: Duration = .seconds(15),
    matching predicate: @escaping @Sendable (Value) -> Bool = { _ in true }
) async throws -> Value {
    try await withThrowingTaskGroup(of: Value.self) { group in
        group.addTask {
            for await value in stream where predicate(value) { return value }
            throw WaitError.streamEnded
        }
        group.addTask {
            try await Task.sleep(for: timeout)
            throw WaitError.timedOut
        }
        defer { group.cancelAll() }
        return try await group.next()!
    }
}

private final class ServerFixture {
    let server: ServerProcess
    let starts: AsyncStream<Bool>
    private let responses: AsyncStream<(Reply, Bool)>
    let logs: AsyncStream<ServerEvent>
    private let startSink: AsyncStream<Bool>.Continuation
    private let responseSink: AsyncStream<(Reply, Bool)>.Continuation
    private let logSink: AsyncStream<ServerEvent>.Continuation
    private let completionQueue: DispatchQueue
    private let queueKey = DispatchSpecificKey<Bool>()
    // 開始回数はcompletionQueueだけで読み書きする。
    private var startsDelivered = 0

    init(executableURL: URL, arguments: [String], firstDelay: TimeInterval, onLog: @escaping (ServerEvent) -> Void) {
        // テストでもIMEと同じくSIGPIPEを無視する。
        signal(SIGPIPE, SIG_IGN)
        let startStream = AsyncStream<Bool>.makeStream()
        let responseStream = AsyncStream<(Reply, Bool)>.makeStream()
        let logStream = AsyncStream<ServerEvent>.makeStream()
        starts = startStream.stream
        startSink = startStream.continuation
        responses = responseStream.stream
        responseSink = responseStream.continuation
        logs = logStream.stream
        logSink = logStream.continuation
        let completionQueue = DispatchQueue(label: "calliope.server.tests")
        self.completionQueue = completionQueue
        completionQueue.setSpecific(key: queueKey, value: true)
        server = ServerProcess(
            executableURL: executableURL, arguments: arguments, completionQueue: completionQueue,
            firstRestartDelay: firstDelay, log: { message in
                logStream.continuation.yield(message)
                onLog(message)
            }
        )
    }

    func start() {
        server.start { [weak self] in
            guard let self else { return }
            self.startsDelivered += 1
            self.startSink.yield(DispatchQueue.getSpecific(key: self.queueKey) == true)
        }
    }

    func waitForStart() async throws {
        let onExpectedQueue = try await next(starts)
        try #require(onExpectedQueue, "開始通知のキューが違う")
    }

    func numberOfStarts() async -> Int {
        await withCheckedContinuation { continuation in
            completionQueue.async { continuation.resume(returning: self.startsDelivered) }
        }
    }

    func waitForReply(timeout: Duration = .seconds(15)) async throws -> Reply {
        let (reply, onExpectedQueue) = try await next(responses, timeout: timeout)
        try #require(onExpectedQueue, "完了通知のキューが違う")
        return reply
    }

    func markDecodingQueue() {
        completionQueue.setSpecific(key: responseDecodingQueueKey, value: true)
    }

    func collectedLogs() async -> [ServerEvent] {
        logSink.finish()
        var messages: [ServerEvent] = []
        for await message in logs { messages.append(message) }
        return messages
    }

    func send(timeout: TimeInterval = 5) {
        let sink = responseSink
        let key = queueKey
        server.send(method: "ping", params: EmptyParams(), timeout: timeout) { (result: Result<EmptyResult, ServerError>) in
            let reply: Reply
            switch result {
            case .success:
                reply = .success
            case .failure(let error):
                reply = .failure(error)
            }
            sink.yield((reply, DispatchQueue.getSpecific(key: key) == true))
        }
    }
}

private func withServer(
    executableURL: URL = URL(fileURLWithPath: "/bin/sh"), arguments: [String], firstDelay: TimeInterval = 0.05,
    onLog: @escaping (ServerEvent) -> Void = { _ in },
    body: (ServerFixture) async throws -> Void
) async throws {
    let fixture = ServerFixture(executableURL: executableURL, arguments: arguments, firstDelay: firstDelay, onLog: onLog)
    fixture.start()
    do {
        try await body(fixture)
        await fixture.server.stop()
    } catch {
        await fixture.server.stop()
        throw error
    }
}

private func expectTimeoutAndRestart(
    executableURL: URL = URL(fileURLWithPath: "/bin/sh"), arguments: [String], waitForStderr: Bool = false
) async throws {
    try await withServer(executableURL: executableURL, arguments: arguments) { fixture in
        try await fixture.waitForStart()
        if waitForStderr { _ = try await next(fixture.logs) { $0 == .stderrHidden } }
        fixture.send(timeout: 0.2)
        let reply = try await fixture.waitForReply()
        #expect(reply == .failure(.timeout))
        try await fixture.waitForStart()
    }
}
