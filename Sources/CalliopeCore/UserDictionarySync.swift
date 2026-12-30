import Foundation

public func userDictionarySyncArguments(remote: String?, approvedRemote: String?, homeDirectory: String) -> [String] {
    let parent = (homeDirectory as NSString).appendingPathComponent("Library/Application Support/Calliope/sync")
    var arguments = ["--sync-state", parent]
    guard let remote, !remote.isEmpty else { return arguments }
    arguments += ["--sync-remote", remote]
    if let approvedRemote, !approvedRemote.isEmpty {
        arguments += ["--sync-approved", approvedRemote]
    }
    return arguments
}

public struct UserDictionarySyncState: Decodable, Equatable, Sendable {
    public struct Last: Decodable, Equatable, Sendable {
        public let at: TimeInterval
        public let error: String?

        public init(at: TimeInterval, error: String?) {
            self.at = at
            self.error = error
        }
    }

    public let running: Bool
    public let last: Last?

    public init(running: Bool, last: Last?) {
        self.running = running
        self.last = last
    }
}

public func userDictionarySyncMessage(
    _ sync: UserDictionarySyncState?, now: Date = Date(), timeZone: TimeZone = .current
) -> UserDictionaryWindowState.Message? {
    guard let sync else { return nil }
    guard let last = sync.last else {
        return .init(text: sync.running ? "同期しています…" : "同期: まだしていません。", isError: false)
    }
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = timeZone
    let date = Date(timeIntervalSince1970: last.at)
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.calendar = calendar
    formatter.timeZone = timeZone
    formatter.dateFormat = calendar.isDate(date, inSameDayAs: now) ? "HH:mm" : "MM/dd HH:mm"
    let time = formatter.string(from: date)
    if let error = last.error {
        return .init(text: "同期: \(time)に失敗しました。\(error)", isError: true)
    }
    return .init(text: "同期: \(time)に済みました。", isError: false)
}
