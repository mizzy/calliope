import Foundation
import Testing
@testable import CalliopeCore

struct ServerEventTests {
    @Test(arguments: [
        "event=dictionary_missing",
        "event=dictionary_load_failed reason=NotFound",
        "event=dictionary_load_failed reason=InvalidData",
        "event=user_dictionary_load_failed reason=IsADirectory",
        "event=reranker_loaded",
        "event=reranker_model_missing",
        "event=reranker_load_failed reason=InvalidData",
        "event=reranker_score_failed reason=InvalidInput",
        "event=reranker_timeout",
        "event=io_failed reason=BrokenPipe",
        "event=panic location=main.rs:42",
        "event=panic location=A_z-0.1:2.rs:42",
    ] + [
        "GitNotFound", "InvalidRemote", "Authentication", "Connection", "RepositoryUnavailable",
        "RemoteMismatch", "RemoteRewrite", "Busy", "PushRejected", "PushPermissionDenied", "Timeout",
        "PublicRepository", "PrivacyUnknown", "PrivacyUnknownApprovable", "IdentityMissing",
        "RemoteNotFile", "DefaultBranchUnknown", "DictionaryTooLarge", "Dictionary", "State", "ConcurrentUpdates",
    ].map { "event=sync_failed reason=\($0)" } + [
        "git", "config", "init", "remote", "ls-remote", "fetch", "rev-parse", "ls-tree", "cat-file",
        "hash-object", "read-tree", "update-index", "write-tree", "commit-tree", "push", "check-ref-format",
    ].map { "event=sync_failed reason=Git command=\($0)" })
    func serverStderrEventsAreAccepted(line: String) throws {
        let parsed = try #require(ServerEvent.StderrLine(Data(line.utf8)))
        #expect(ServerEvent.stderr(parsed).line == line)
    }

    @Test(arguments: [
        "event=秘密", "event=panic location=/Users/private/main.rs:42",
        "event=sync_failed reason=user@example.com", "event=sync_failed reason=secret%20word",
        "event=ready\n", "event=ready\r", "event=ready\t", "event=ready\u{0}",
        "event=ready\u{1B}", "event=ready\u{7F}",
        "event=", "event=Ready", "event=ready1", "event=ready ", "event=ready  key=value",
        "event=ready Key=value", "event=ready key=", "event=ready key=value=extra",
        "prefix event=ready",
    ])
    func invalidStderrEventsAreRejected(line: String) {
        #expect(ServerEvent.StderrLine(Data(line.utf8)) == nil)
    }

    @Test
    func stderrEventsAreLimitedTo200CharactersWithoutTruncation() throws {
        let line = "event=" + String(repeating: "a", count: 194)
        let parsed = try #require(ServerEvent.StderrLine(Data(line.utf8)))
        #expect(ServerEvent.stderr(parsed).line == line)
        #expect(ServerEvent.StderrLine(Data((line + "a").utf8)) == nil)
        #expect(ServerEvent.StderrLine(Data("event=ready".utf8) + Data([0xFF])) == nil)
    }

    @Test
    func launchFailureHidesDescriptionAndUnknownDomain() {
        let secret = "/Users/private/秘密の登録語\n\u{1B}"
        let error = NSError(domain: NSCocoaErrorDomain, code: 4, userInfo: [NSLocalizedDescriptionKey: secret])
        #expect(ServerEvent.launchFailed(error).line == "event=launch_failed domain=NSCocoaErrorDomain code=4")
        let unknown = NSError(domain: secret, code: 5)
        #expect(ServerEvent.launchFailed(unknown).line == "event=launch_failed domain=unknown code=5")
    }

    @Test
    func pingFailureKeepsOnlyKindAndRemoteCode() {
        let error = ServerError.remote(code: -32004, message: "/Users/private/秘密の登録語\n\u{1B}")
        #expect(ServerEvent.pingFailed(.init(error)).line == "event=ping_failed kind=remote code=-32004")
        #expect(ServerEvent.pingFailed(.init(.invalidRequest)).line == "event=ping_failed kind=invalid_request")
        #expect(ServerEvent.pingFailed(.init(.invalidResponse)).line == "event=ping_failed kind=invalid_response")
        #expect(ServerEvent.pingFailed(.init(.timeout)).line == "event=ping_failed kind=timeout")
        #expect(ServerEvent.pingFailed(.init(.disconnected)).line == "event=ping_failed kind=disconnected")
    }

    @Test
    func lifecycleEventsUseFixedFields() {
        #expect(ServerEvent.executableMissing.line == "event=executable_missing")
        #expect(ServerEvent.invalidResponse.line == "event=invalid_response")
        #expect(ServerEvent.exited(code: 3).line == "event=exited code=3")
        #expect(ServerEvent.signaled(signal: 9).line == "event=signaled signal=9")
        #expect(ServerEvent.restarting(seconds: 2).line == "event=restarting seconds=2.0")
        #expect(ServerEvent.readFailed(errno: 5).line == "event=read_failed errno=5")
        #expect(ServerEvent.startAfterStop.line == "event=start_after_stop")
        #expect(ServerEvent.ready.line == "event=ready")
        #expect(ServerEvent.stderrHidden.line == "event=stderr_hidden")
    }
}
