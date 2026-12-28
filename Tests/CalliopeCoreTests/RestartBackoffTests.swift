import Testing
@testable import CalliopeCore

struct RestartBackoffTests {
    @Test
    func doublesAndCapsAtSixtySeconds() {
        var backoff = RestartBackoff()
        for expected in [1.0, 2, 4, 8, 16, 32, 60] {
            #expect(backoff.nextDelay(afterUptime: 1) == expected)
        }
        for _ in 0..<100 {
            #expect(backoff.nextDelay(afterUptime: 1) == 60)
        }
    }

    @Test
    func doesNotResetBeforeSixtySeconds() {
        var backoff = RestartBackoff()
        for _ in 0..<10 { _ = backoff.nextDelay(afterUptime: 0) }
        #expect(backoff.nextDelay(afterUptime: 59.999) == 60)
    }

    @Test
    func customFirstDelayStillCapsAndResets() {
        var backoff = RestartBackoff(firstDelay: 0.25)
        #expect(backoff.nextDelay(afterUptime: 0) == 0.25)
        #expect(backoff.nextDelay(afterUptime: 0) == 0.5)
        for _ in 0..<10 { _ = backoff.nextDelay(afterUptime: 0) }
        #expect(backoff.nextDelay(afterUptime: 0) == 60)
        #expect(backoff.nextDelay(afterUptime: 60) == 0.25)
        var capped = RestartBackoff(firstDelay: 120)
        #expect(capped.nextDelay(afterUptime: 0) == 60)
    }

    @Test(arguments: [60.0, 60.001, 120])
    func resetsAfterAtLeastSixtySeconds(uptime: Double) {
        var backoff = RestartBackoff()
        for _ in 0..<10 { _ = backoff.nextDelay(afterUptime: 1) }
        #expect(backoff.nextDelay(afterUptime: uptime) == 1)
        #expect(backoff.nextDelay(afterUptime: 0) == 2)
        #expect(backoff.nextDelay(afterUptime: uptime) == 1)
    }
}
