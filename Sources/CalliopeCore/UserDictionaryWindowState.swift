public struct UserDictionaryEntry: Codable, Equatable, Sendable {
    public let reading: String
    public let surface: String

    public init(reading: String, surface: String) {
        self.reading = reading
        self.surface = surface
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.reading.unicodeScalars.elementsEqual(rhs.reading.unicodeScalars)
            && lhs.surface.unicodeScalars.elementsEqual(rhs.surface.unicodeScalars)
    }
}

public struct UserDictionaryReply: Decodable, Sendable {
    public let entries: [UserDictionaryEntry]
    public let invalidLineCount: Int
    public let sync: UserDictionarySyncState?

    public init(entries: [UserDictionaryEntry], invalidLineCount: Int, sync: UserDictionarySyncState? = nil) {
        self.entries = entries
        self.invalidLineCount = invalidLineCount
        self.sync = sync
    }

    private enum CodingKeys: String, CodingKey {
        case entries
        case sync
        case invalidLineCount = "invalid_line_count"
    }
}

public struct UserDictionaryWindowState: Sendable {
    public enum Field: Sendable { case reading, surface }
    public enum Operation: Sendable { case list, register, delete }

    public struct Message: Equatable, Sendable {
        public let text: String
        public let isError: Bool

        public init(text: String, isError: Bool) {
            self.text = text
            self.isError = isError
        }
    }

    public private(set) var entries: [UserDictionaryEntry] = []
    public var selection: UserDictionaryEntry?
    public private(set) var invalidLineCount = 0
    public private(set) var hasLoadedEntries = false
    public private(set) var sync: UserDictionarySyncState?
    public private(set) var message: Message?
    public private(set) var focus: Field? = .reading
    private var messageOperation: Operation?
    public private(set) var isSaving = false
    public private(set) var isRegistering = false
    private var announcement: String?

    public init() {}

    public mutating func begin(_ operation: Operation) -> Bool {
        if operation != .list {
            guard !isSaving, operation != .delete || selection != nil else { return false }
            isSaving = true
            isRegistering = operation == .register
            focus = nil
        }
        return true
    }

    public mutating func complete(
        _ result: Result<UserDictionaryReply, ServerError>, operation: Operation, word: UserDictionaryEntry? = nil
    ) {
        if operation != .list { isSaving = false }
        if operation == .register { isRegistering = false }
        switch result {
        case .success(let reply):
            hasLoadedEntries = true
            entries = reply.entries
            invalidLineCount = reply.invalidLineCount
            sync = reply.sync
            if let selection, !entries.contains(selection) { self.selection = nil }
            switch operation {
            case .list:
                if messageOperation == .list { clearMessage() }
            case .register:
                if let word {
                    showMessage("\(display(word))を登録しました。", isError: false, operation: operation)
                    selection = entries.first { $0 == word }
                }
                focus = .reading
            case .delete:
                if let word {
                    showMessage("\(display(word))を削除しました。", isError: false, operation: operation)
                }
                selection = nil
            }
        case .failure(let error):
            if operation == .list, message?.isError == true,
               messageOperation == .register || messageOperation == .delete { return }
            if operation == .register { focus = .reading }
            switch error {
            case .remote(let code, let text):
                if code == -32003, let word {
                    showMessage("\(display(word))は、\(text)", isError: true, operation: operation)
                } else {
                    showMessage(text, isError: true, operation: operation)
                }
                if operation == .register, code == -32002 { focus = .surface }
            case .timeout, .disconnected, .invalidResponse, .invalidRequest:
                let text: String
                switch operation {
                case .list:
                    text = "ユーザー辞書を読み込めませんでした。もう一度、窓を開いてください。"
                case .register:
                    text = "Calliopeから応答がありませんでした。登録できたかどうかは、窓を開き直して確かめてください。"
                case .delete:
                    text = "Calliopeから応答がありませんでした。削除できたかどうかは、窓を開き直して確かめてください。"
                }
                showMessage(text, isError: true, operation: operation)
            }
        }
    }

    public mutating func clearMessage() {
        message = nil
        messageOperation = nil
        announcement = nil
    }

    public mutating func refresh(_ result: Result<UserDictionaryReply, ServerError>) {
        guard case .success = result else { return }
        complete(result, operation: .list)
    }

    public mutating func takeAnnouncement() -> String? {
        defer { announcement = nil }
        return announcement
    }

    private mutating func showMessage(_ text: String, isError: Bool, operation: Operation) {
        message = .init(text: text, isError: isError)
        messageOperation = operation
        announcement = text
    }

    public mutating func takeFocus() -> Field? {
        defer { focus = nil }
        return focus
    }

    private func display(_ word: UserDictionaryEntry) -> String {
        let reading = userDictionaryPreviewText(word.reading, limit: 30)
        let surface = userDictionaryDisplayText(userDictionaryPreviewText(word.surface, limit: 30)).text
        return "「\(reading)」→「\(surface)」"
    }
}
