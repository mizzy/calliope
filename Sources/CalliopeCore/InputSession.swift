public enum Key: Equatable, Sendable {
    case character(Character)
    case space(shift: Bool)
    case enter
    case backspace
    case escape
    case down
    case up
    case other

    public init(keyCode: UInt16, characters: String?, shift: Bool, commandLike: Bool) {
        guard !commandLike else { self = .other; return }
        switch keyCode {
        case 49: self = .space(shift: shift)
        case 36, 76: self = .enter
        case 51: self = .backspace
        case 53: self = .escape
        case 125: self = .down
        case 126: self = .up
        default:
            guard let characters, characters.count == 1,
                  let character = characters.first, let ascii = character.asciiValue,
                  (0x21...0x7E).contains(ascii) else { self = .other; return }
            self = .character(character)
        }
    }
}

public enum InputEffect: Equatable, Sendable {
    case requestConversion(id: Int, reading: String)
}

public struct InputUpdate: Sendable {
    public let commit: String?
    public let refreshMarkedText: Bool
    public let candidateListChanged: Bool
}

public struct KeyResult: Sendable {
    public let handled: Bool
    public let effect: InputEffect?
    public let update: InputUpdate
}

public struct CandidateSelection: Equatable, Sendable {
    public let candidates: [String]
    public private(set) var index = 0
    public var selectedCandidate: String { candidates[index] }

    fileprivate init?(reading: String, candidates: [String]) {
        var seen = Set<String>()
        let candidates = candidates.filter { !$0.isEmpty && seen.insert($0).inserted }
        guard !candidates.isEmpty else { return nil }
        self.candidates = candidates.contains(reading) ? candidates : candidates + [reading]
    }

    fileprivate mutating func move(by offset: Int) {
        index = (index + offset + candidates.count) % candidates.count
    }

    fileprivate mutating func select(_ candidate: String) -> Bool {
        guard let index = candidates.firstIndex(of: candidate) else { return false }
        self.index = index
        return true
    }
}

public struct InputSession {
    public static let fullWidthSpace = "\u{3000}"
    private enum State {
        case composing(RomajiConverter)
        case converting(reading: String, requestID: Int)
        case selecting(reading: String, selection: CandidateSelection)
    }

    private var state = State.composing(RomajiConverter())
    private var nextRequestID = 0

    public var markedText: String {
        switch state {
        case .composing(let converter): return converter.markedText
        case .converting(let reading, _): return reading
        case .selecting(_, let selection): return selection.selectedCandidate
        }
    }

    public var candidateSelection: CandidateSelection? {
        guard case .selecting(_, let selection) = state else { return nil }
        return selection
    }

    public init() {}

    public mutating func handle(_ key: Key) -> KeyResult {
        let before = markedText
        let previousCandidates = candidateSelection?.candidates
        var handled = true
        var commit: String? = nil
        var effect: InputEffect? = nil
        switch (state, key) {
        case (.composing(var converter), .character(let character)):
            converter.append(character)
            state = .composing(converter)
        case (.composing(var converter), .space(shift: false)):
            if before.isEmpty {
                handled = false
            } else {
                let reading = converter.flush()
                nextRequestID += 1
                state = .converting(reading: reading, requestID: nextRequestID)
                effect = .requestConversion(id: nextRequestID, reading: reading)
            }
        case (.converting, .space(shift: false)), (.converting, .up), (.converting, .down):
            break
        case (.selecting(let reading, var selection), .space(shift: false)),
             (.selecting(let reading, var selection), .down):
            selection.move(by: 1)
            state = .selecting(reading: reading, selection: selection)
        case (.selecting(let reading, var selection), .up):
            selection.move(by: -1)
            state = .selecting(reading: reading, selection: selection)
        case (_, .space(shift: true)):
            commit = (takeDisplayedText() ?? "") + Self.fullWidthSpace
        case (_, .character(let character)):
            commit = takeDisplayedText()
            var converter = RomajiConverter()
            converter.append(character)
            state = .composing(converter)
        case (.converting(let reading, _), .escape), (.converting(let reading, _), .backspace),
             (.selecting(let reading, _), .escape), (.selecting(let reading, _), .backspace):
            // 読みはローマ字に戻さず、末尾の1文字削除と末尾への追加入力を受け付ける。
            state = .composing(RomajiConverter(composed: reading))
        case (.composing(var converter), .backspace):
            converter.backspace()
            state = .composing(converter)
            handled = !before.isEmpty
        case (.composing, .escape):
            state = .composing(RomajiConverter())
            handled = !before.isEmpty
        case (_, .enter), (_, .other), (_, .down), (_, .up):
            commit = takeDisplayedText()
            handled = key == .enter && commit != nil
        }
        return KeyResult(
            handled: handled, effect: effect,
            update: update(commit: commit, before: before, previousCandidates: previousCandidates)
        )
    }

    public mutating func receiveConversion(id: Int, result: Result<ConversionResult, ServerError>) -> InputUpdate? {
        // 待機中だけが要求IDを持つ。取り消しや確定のあとには照合先がない。
        guard case .converting(let reading, let requestID) = state, id == requestID else {
            return nil
        }
        let before = markedText
        let previousCandidates = candidateSelection?.candidates
        switch result {
        case .success(let conversion):
            if let selection = CandidateSelection(reading: reading, candidates: conversion.candidates) {
                state = .selecting(reading: reading, selection: selection)
            } else {
                state = .composing(RomajiConverter(composed: reading))
            }
        case .failure:
            state = .composing(RomajiConverter(composed: reading))
        }
        return update(before: before, previousCandidates: previousCandidates)
    }

    public mutating func selectCandidate(_ candidate: String) -> InputUpdate? {
        guard case .selecting(let reading, var selection) = state, selection.select(candidate) else {
            return nil
        }
        state = .selecting(reading: reading, selection: selection)
        return handle(.enter).update
    }

    public mutating func highlightCandidate(_ candidate: String) -> InputUpdate? {
        guard case .selecting(let reading, var selection) = state,
              selection.selectedCandidate != candidate, selection.select(candidate) else {
            return nil
        }
        let before = markedText
        let previousCandidates = candidateSelection?.candidates
        state = .selecting(reading: reading, selection: selection)
        return update(before: before, previousCandidates: previousCandidates)
    }

    public mutating func commitComposition() -> InputUpdate {
        handle(.other).update
    }

    private mutating func takeDisplayedText() -> String? {
        defer { state = .composing(RomajiConverter()) }
        switch state {
        case .composing(var converter):
            let text = converter.flush()
            return text.isEmpty ? nil : text
        case .converting(let reading, _): return reading
        case .selecting(_, let selection): return selection.selectedCandidate
        }
    }

    private func update(commit: String? = nil, before: String, previousCandidates: [String]?) -> InputUpdate {
        InputUpdate(
            commit: commit,
            // insertTextで未確定領域が消えるので、同じ文字列で始まる次の入力も描き直す。
            refreshMarkedText: markedText != before || (commit != nil && !markedText.isEmpty),
            candidateListChanged: candidateSelection?.candidates != previousCandidates
        )
    }
}
