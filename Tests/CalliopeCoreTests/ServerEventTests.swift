import Foundation
import Testing
@testable import CalliopeCore

struct ServerEventTests {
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
