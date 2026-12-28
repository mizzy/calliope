import Foundation

struct RestartBackoff {
    private let firstDelay: TimeInterval
    private var delay: TimeInterval

    init(firstDelay: TimeInterval = 1) {
        precondition(firstDelay > 0)
        self.firstDelay = min(firstDelay, 60)
        delay = self.firstDelay
    }

    mutating func nextDelay(afterUptime uptime: TimeInterval) -> TimeInterval {
        if uptime >= 60 { delay = firstDelay }
        defer { delay = min(delay * 2, 60) }
        return delay
    }
}
