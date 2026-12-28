public enum Key: Equatable, Sendable {
    case character(Character)
    case space(shift: Bool)
    case enter
    case backspace
    case escape
    case other

    public init(keyCode: UInt16, characters: String?, shift: Bool, commandLike: Bool) {
        guard !commandLike else { self = .other; return }
        switch keyCode {
        case 49: self = .space(shift: shift)
        case 36, 76: self = .enter
        case 51: self = .backspace
        case 53: self = .escape
        default:
            guard let characters, characters.count == 1,
                  let character = characters.first, let ascii = character.asciiValue,
                  (0x21...0x7E).contains(ascii) else { self = .other; return }
            self = .character(character)
        }
    }
}

public struct KeyResult: Sendable {
    public let handled: Bool
    public let commit: String?
    public let refreshMarkedText: Bool
}

public struct InputSession {
    public static let fullWidthSpace = "\u{3000}"
    private var converter = RomajiConverter()

    public var markedText: String { converter.markedText }

    public init() {}

    public mutating func handle(_ key: Key) -> KeyResult {
        let before = markedText
        var handled = true
        var commit: String? = nil
        switch key {
        case .character(let character):
            converter.append(character)
        case .space(let shift):
            if shift {
                commit = converter.flush() + Self.fullWidthSpace
            } else {
                handled = !before.isEmpty
            }
        case .enter, .other:
            handled = key == .enter && !before.isEmpty
            if !before.isEmpty { commit = converter.flush() }
        case .backspace:
            converter.backspace()
            handled = !before.isEmpty
        case .escape:
            converter = RomajiConverter()
            handled = !before.isEmpty
        }
        // Empty marked text can delete a selection when there is no composition.
        return KeyResult(
            handled: handled,
            commit: commit,
            refreshMarkedText: markedText != before
        )
    }

    public mutating func commitComposition() -> KeyResult {
        handle(.other)
    }
}
