import Foundation

public enum Key: Equatable, Sendable {
    case character(Character)
    case space(shift: Bool)
    case enter
    case backspace
    case forget
    case escape
    case down
    case up
    case left(shift: Bool)
    case right(shift: Bool)
    case transform(ScriptTransform)
    case other

    public init(
        keyCode: UInt16, characters: String?, charactersIgnoringModifiers: String?,
        shift: Bool, control: Bool, commandOrOption: Bool
    ) {
        guard !commandOrOption else { self = .other; return }
        if control {
            if keyCode == 51 { self = .forget; return }
            switch charactersIgnoringModifiers?.lowercased() {
            case "j": self = .transform(.hiragana)
            case "k": self = .transform(.katakana)
            case "l": self = .transform(.fullWidthAlphanumeric)
            case ";": self = .transform(.halfWidthKatakana)
            case ":", "'": self = .transform(.halfWidthAlphanumeric)
            default: self = .other
            }
            return
        }
        switch keyCode {
        case 49: self = .space(shift: shift)
        case 36, 76: self = .enter
        case 51: self = .backspace
        case 53: self = .escape
        case 125: self = .down
        case 126: self = .up
        case 123: self = .left(shift: shift)
        case 124: self = .right(shift: shift)
        case 97: self = .transform(.hiragana)
        case 98: self = .transform(.katakana)
        case 100: self = .transform(.halfWidthKatakana)
        case 101: self = .transform(.fullWidthAlphanumeric)
        case 109: self = .transform(.halfWidthAlphanumeric)
        default:
            guard let characters, characters.count == 1,
                  let character = characters.first, let ascii = character.asciiValue,
                  (0x21...0x7E).contains(ascii) else { self = .other; return }
            self = .character(character)
        }
    }
}

public enum InputEffect: Equatable, Sendable {
    case requestConversion(
        id: Int, reading: String, segmentation: Segmentation, context: String,
        alternatives: ConversionAlternatives? = nil
    )
}

public struct InputUpdate: Sendable {
    public let commit: String?
    public let refreshMarkedText: Bool
    public let learning: LearnParams?
    public let forget: ForgetParams?

    init(commit: String?, refreshMarkedText: Bool, learning: LearnParams? = nil, forget: ForgetParams? = nil) {
        self.commit = commit
        self.refreshMarkedText = refreshMarkedText
        self.learning = learning
        self.forget = forget
    }
}

public struct KeyResult: Sendable {
    public let handled: Bool
    public let effect: InputEffect?
    public let update: InputUpdate
}

private func scalars(_ text: String) -> [Unicode.Scalar] { Array(text.unicodeScalars) }

public struct CandidateSelection: Equatable, Sendable {
    public private(set) var candidates: [String]
    public private(set) var index = 0
    public private(set) var transformRowCount = 0
    public fileprivate(set) var correctionDisplayText: String?
    public var selectedCandidate: String { candidates[index] }
    private var emoji: [String] = []
    fileprivate var canLearn: Bool {
        index >= transformRowCount && !emoji.contains { scalars($0) == scalars(selectedCandidate) }
    }
    fileprivate var changed: Bool { index > transformRowCount }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.index == rhs.index && lhs.transformRowCount == rhs.transformRowCount
            && lhs.candidates.map(scalars) == rhs.candidates.map(scalars)
            && lhs.correctionDisplayText == rhs.correctionDisplayText
    }

    fileprivate init?(reading: String, candidates: [String], emoji: [String] = []) {
        var seen = Set<[Unicode.Scalar]>()
        let candidates = candidates.filter { !$0.isEmpty && seen.insert(scalars($0)).inserted }
        guard !candidates.isEmpty else { return nil }
        self.candidates = seen.contains(scalars(reading)) ? candidates : candidates + [reading]
        self.emoji = emoji
    }

    fileprivate init(reading: String, typed: String, transform: ScriptTransform) {
        candidates = []
        self.transform(transform, reading: reading, typed: typed)
    }

    fileprivate mutating func move(by offset: Int) {
        index = (index + offset + candidates.count) % candidates.count
    }

    fileprivate mutating func select(at index: Int) -> Bool {
        guard candidates.indices.contains(index) else { return false }
        self.index = index
        return true
    }

    fileprivate mutating func transform(_ transform: ScriptTransform, reading: String, typed: String) {
        let transforms = ScriptTransform.allCases
        let targetIndex = transforms.firstIndex(of: transform)!
        if transformRowCount == 0 {
            candidates.insert(contentsOf: transforms.map { $0.apply(reading: reading, typed: typed) }, at: 0)
            transformRowCount = transforms.count
        } else if index == targetIndex {
            candidates[targetIndex] = transform.apply(reading: reading, typed: typed, current: candidates[targetIndex])
        }
        index = targetIndex
    }
}

private enum SelectionReading: Equatable {
    case original(TypedReading)
    case corrected(TypedReading, original: TypedReading)

    init?(original: TypedReading, corrected: String?, alternatives: [TypedReading]) {
        if let corrected {
            guard let reading = alternatives.first(where: {
                $0.text.unicodeScalars.elementsEqual(corrected.unicodeScalars)
            }) else { return nil }
            self = .corrected(reading, original: original)
        } else {
            self = .original(original)
        }
    }

    var value: TypedReading {
        switch self {
        case .original(let reading), .corrected(let reading, _): return reading
        }
    }

    var original: TypedReading {
        switch self {
        case .original(let reading), .corrected(_, let reading): return reading
        }
    }

    var correctionDisplayText: String? {
        if case .corrected(let reading, let original) = self {
            return typoCorrectionDisplayText(original: original.text, corrected: reading.text)
        }
        return nil
    }
}

/// 空でない文節列、元の読み、範囲内の注目位置を一緒に保持する。
private struct SegmentSelection: Equatable {
    private struct Segment: Equatable {
        let reading: String
        var selection: CandidateSelection
    }

    let source: SelectionReading
    var reading: TypedReading { source.value }
    private var segments: [Segment]
    private var focusedIndex = 0
    private var initialSegments: [LearnParams.Segment]

    init?(source: SelectionReading, segments: [ConversionSegment]) {
        let reading = source.value
        guard !segments.isEmpty,
              segments.map(\.reading).joined().unicodeScalars.elementsEqual(reading.text.unicodeScalars) else { return nil }
        var normalized: [Segment] = []
        for segment in segments {
            guard !segment.reading.isEmpty,
                  let selection = CandidateSelection(reading: segment.reading, candidates: segment.candidates, emoji: segment.emoji) else { return nil }
            normalized.append(Segment(reading: segment.reading, selection: selection))
        }
        self.source = source
        self.segments = normalized
        initialSegments = normalized.map {
            LearnParams.Segment(reading: $0.reading, surface: $0.selection.selectedCandidate, changed: false)
        }
    }

    init(reading: TypedReading, transform: ScriptTransform) {
        source = .original(reading)
        segments = [Segment(reading: reading.text, selection: CandidateSelection(
            reading: reading.text, typed: reading.typed,
            transform: transform
        ))]
        initialSegments = [LearnParams.Segment(reading: reading.text, surface: segments[0].selection.selectedCandidate, changed: false)]
    }

    var markedText: String { segments.map { $0.selection.selectedCandidate }.joined() }
    var learnParams: LearnParams? {
        let selected = segments.map {
            LearnParams.Segment(reading: $0.reading, surface: $0.selection.selectedCandidate, changed: $0.selection.changed)
        }
        guard segments.allSatisfy({ $0.selection.canLearn }),
              !initialSegments.elementsEqual(selected, by: {
                  scalars($0.reading) == scalars($1.reading) && scalars($0.surface) == scalars($1.surface)
              }) else { return nil }
        return LearnParams(reading: reading.text, segments: selected)
    }
    var forgetParams: ForgetParams {
        ForgetParams(reading: reading.text, segmentReading: segments[focusedIndex].reading, surface: candidateSelection.selectedCandidate)
    }
    var candidateSelection: CandidateSelection {
        var selection = segments[focusedIndex].selection
        selection.correctionDisplayText = source.correctionDisplayText
        return selection
    }
    var focusedRange: NSRange {
        NSRange(
            location: segments[..<focusedIndex].reduce(0) { $0 + $1.selection.selectedCandidate.utf16.count },
            length: candidateSelection.selectedCandidate.utf16.count
        )
    }

    mutating func moveFocus(by offset: Int) {
        let index = focusedIndex + offset
        if segments.indices.contains(index) { focusedIndex = index }
    }

    mutating func moveCandidate(by offset: Int) {
        segments[focusedIndex].selection.move(by: offset)
    }

    mutating func selectCandidate(at index: Int) -> Bool {
        segments[focusedIndex].selection.select(at: index)
    }

    mutating func transform(_ transform: ScriptTransform) {
        let segment = segments[focusedIndex]
        let start = segments[..<focusedIndex].reduce(0) { $0 + $1.reading.unicodeScalars.count }
        let typed = reading.typed(inScalarRange: start..<(start + segment.reading.unicodeScalars.count))
        segments[focusedIndex].selection.transform(transform, reading: segment.reading, typed: typed)
    }

    func resize(by offset: Int) -> (segmentation: Segmentation, focusedLength: Int)? {
        guard candidateSelection.candidates.count > candidateSelection.transformRowCount else { return nil }
        let focusedLength = segments[focusedIndex].reading.unicodeScalars.count + offset
        var boundaries: [Int] = []
        var start = 0
        for segment in segments[..<focusedIndex] {
            start += segment.reading.unicodeScalars.count
            boundaries.append(start)
        }
        let end = start + focusedLength
        guard focusedLength >= 1, end <= reading.text.unicodeScalars.count else { return nil }
        if end < reading.text.unicodeScalars.count {
            boundaries.append(end)
            return (.resegmentTail(boundaries), focusedLength)
        }
        return (.exact(boundaries), focusedLength)
    }

    func replacingTail(with segments: [ConversionSegment], focusedLength: Int) -> Self? {
        guard var replacement = Self(source: source, segments: segments),
              replacement.segments.indices.contains(focusedIndex),
              replacement.segments[focusedIndex].reading.unicodeScalars.count == focusedLength else { return nil }
        for index in 0..<focusedIndex {
            guard replacement.segments[index].reading.unicodeScalars.elementsEqual(self.segments[index].reading.unicodeScalars) else {
                return nil
            }
            replacement.segments[index] = self.segments[index]
        }
        replacement.focusedIndex = focusedIndex
        replacement.initialSegments = initialSegments
        return replacement
    }
}

struct InputSession {
    static let fullWidthSpace = "\u{3000}"
    private enum State {
        case composing(RomajiConverter)
        case converting(reading: TypedReading, alternatives: [TypedReading], requestID: Int)
        case selecting(SegmentSelection)
        case resizing(previous: SegmentSelection, requestID: Int, focusedLength: Int)
    }

    private var state = State.composing(RomajiConverter()) {
        didSet {
            if case .selecting(let before) = oldValue, case .selecting(let after) = state, before == after { return }
            candidateGeneration = UUID()
        }
    }
    private var nextRequestID = 0
    private let correctsTypos: () -> Bool
    private let learnsConversions: () -> Bool
    private let isSecureInput: () -> Bool
    private var beganWithSecureInput = false
    private var rejectedCorrection: String?
    private(set) var context = ""

    /// 遅れて届く候補クリックの対象。移動や伸縮後に同じ表示へ戻っても再利用しない。
    private(set) var candidateGeneration = UUID()

    /// 診断用の状態名。入力内容や候補は含めない。
    var stateKind: String {
        switch state {
        case .composing: return "composing"
        case .converting: return "converting"
        case .selecting: return "selecting"
        case .resizing: return "resizing"
        }
    }

    var markedText: String {
        switch state {
        case .composing(let converter): return converter.markedText
        case .converting(let reading, _, _): return reading.text
        case .selecting(let selection), .resizing(let selection, _, _): return selection.markedText
        }
    }

    var keepsAlphabet: Bool {
        if case .composing(let converter) = state { return converter.keepsAlphabet }
        return false
    }

    var candidateSelection: CandidateSelection? {
        segmentSelection?.candidateSelection
    }

    /// 未確定文字列の中の注目文節の範囲。AppKitへ渡すUTF-16単位。
    var focusedSegmentRange: NSRange? {
        segmentSelection?.focusedRange
    }

    private var segmentSelection: SegmentSelection? {
        switch state {
        case .selecting(let selection), .resizing(let selection, _, _): return selection
        default: return nil
        }
    }

    init(
        correctsTypos: @escaping () -> Bool, learnsConversions: @escaping () -> Bool = { false },
        isSecureInput: @escaping () -> Bool = { false }
    ) {
        self.correctsTypos = correctsTypos
        self.learnsConversions = learnsConversions
        self.isSecureInput = isSecureInput
    }

    mutating func handle(_ key: Key) -> KeyResult {
        let before = markedText
        let rangeBefore = focusedSegmentRange
        let learningBefore = segmentSelection?.learnParams
        var handled = true
        var commit: String? = nil
        var effect: InputEffect? = nil
        var forget: ForgetParams? = nil
        switch (state, key) {
        case (.composing(var converter), .character(let character)):
            converter.append(character)
            if scalars(converter.markedText) != scalars(before) { rejectedCorrection = nil }
            state = .composing(converter)
        case (.composing(var converter), .space) where converter.keepsAlphabet:
            converter.append(" ")
            state = .composing(converter)
        case (.composing(let converter), .space(shift: false)):
            if before.isEmpty {
                handled = false
            } else {
                effect = beginConversion(converter)
            }
        case (.composing(var converter), .transform(let transform)):
            if before.isEmpty {
                handled = false
            } else {
                beganWithSecureInput = isSecureInput()
                state = .selecting(SegmentSelection(reading: converter.flush(), transform: transform))
            }
        case (.converting, .space(shift: false)), (.converting, .up), (.converting, .down),
             (.converting, .left), (.converting, .right), (.converting, .transform), (.converting, .forget),
             (.resizing, .space(shift: false)), (.resizing, .up), (.resizing, .down),
             (.resizing, .left), (.resizing, .right), (.resizing, .transform), (.resizing, .forget):
            break
        case (.selecting(var selection), .transform(let transform)):
            selection.transform(transform)
            state = .selecting(selection)
        case (.selecting(var selection), .space(shift: false)),
             (.selecting(var selection), .down):
            selection.moveCandidate(by: 1)
            state = .selecting(selection)
        case (.selecting(var selection), .up):
            selection.moveCandidate(by: -1)
            state = .selecting(selection)
        case (.selecting(var selection), .left(shift: false)),
             (.selecting(var selection), .right(shift: false)):
            selection.moveFocus(by: key == .left(shift: false) ? -1 : 1)
            state = .selecting(selection)
        case (.selecting(let selection), .left(shift: true)),
             (.selecting(let selection), .right(shift: true)):
            let offset = key == .left(shift: true) ? -1 : 1
            if let resized = selection.resize(by: offset) {
                nextRequestID += 1
                state = .resizing(
                    previous: selection, requestID: nextRequestID, focusedLength: resized.focusedLength
                )
                effect = .requestConversion(
                    id: nextRequestID, reading: selection.reading.text, segmentation: resized.segmentation, context: context
                )
            }
        case (.selecting(let selection), .forget):
            let converter = RomajiConverter(composed: selection.source.original)
            if converter.keepsAlphabet {
                state = .composing(converter)
            } else {
                forget = selection.forgetParams
                effect = beginConversion(converter)
            }
        case (_, .space(shift: true)):
            commit = (takeDisplayedText() ?? "") + Self.fullWidthSpace
        case (_, .character(let character)):
            commit = takeDisplayedText()
            var converter = RomajiConverter()
            converter.append(character)
            state = .composing(converter)
        case (.converting(let reading, _, _), .escape), (.converting(let reading, _, _), .backspace):
            // 仮名はローマ字に戻さず、末尾の1文字削除と末尾への追加入力を受け付ける。末尾に残った英小文字は次の入力とつながる。
            state = .composing(RomajiConverter(composed: reading))
        case (.selecting(let selection), .escape), (.selecting(let selection), .backspace),
             (.resizing(let selection, _, _), .escape), (.resizing(let selection, _, _), .backspace):
            switch selection.source {
            case .original(let reading):
                state = .composing(RomajiConverter(composed: reading))
            case .corrected(_, let original):
                rejectedCorrection = original.text
                state = .composing(RomajiConverter(composed: original))
            }
        case (.composing(var converter), .backspace):
            converter.backspace()
            if scalars(converter.markedText) != scalars(before) { rejectedCorrection = nil }
            state = .composing(converter)
            handled = !before.isEmpty
        case (.composing, .escape):
            state = .composing(RomajiConverter())
            handled = !before.isEmpty
        case (_, .enter), (_, .other), (_, .forget), (_, .down), (_, .up), (_, .left), (_, .right):
            commit = takeDisplayedText()
            handled = key == .enter && commit != nil
        }
        // 確定を先に反映し、キーをアプリへ渡すときは文脈を捨てる。
        if let commit { context = String((context + commit).suffix(40)) }
        if !handled { context = "" }
        return KeyResult(
            handled: handled, effect: effect,
            update: update(commit: commit, before: before, rangeBefore: rangeBefore,
                learning: commit != nil && learnsConversions() && !beganWithSecureInput && !isSecureInput() ? learningBefore : nil, forget: forget)
        )
    }

    mutating func receiveConversion(id: Int, result: Result<ConversionResult, ServerError>) -> InputUpdate? {
        // 待機中だけが要求IDを持つ。取り消しや確定のあとには照合先がない。
        let before = markedText
        let rangeBefore = focusedSegmentRange
        switch state {
        case .converting(let reading, let alternatives, let requestID) where id == requestID:
            if case .success(let conversion) = result,
               let source = SelectionReading(original: reading, corrected: conversion.correctedReading, alternatives: alternatives),
               let selection = SegmentSelection(source: source, segments: conversion.segments) {
                state = .selecting(selection)
            } else {
                state = .composing(RomajiConverter(composed: reading))
            }
        case .resizing(let previous, let requestID, let focusedLength) where id == requestID:
            if case .success(let conversion) = result,
               conversion.correctedReading == nil,
               let selection = previous.replacingTail(with: conversion.segments, focusedLength: focusedLength) {
                state = .selecting(selection)
            } else {
                state = .selecting(previous)
            }
        default:
            return nil
        }
        return update(before: before, rangeBefore: rangeBefore)
    }

    mutating func selectCandidate(at index: Int, generation: UUID) -> InputUpdate? {
        let before = markedText
        let rangeBefore = focusedSegmentRange
        guard generation == candidateGeneration,
              case .selecting(var selection) = state, selection.selectCandidate(at: index) else {
            return nil
        }
        state = .selecting(selection)
        return update(before: before, rangeBefore: rangeBefore)
    }

    mutating func commitComposition() -> InputUpdate {
        handle(.other).update
    }

    mutating func discardComposition() {
        state = .composing(RomajiConverter())
        context = ""
    }

    private mutating func beginConversion(_ converter: RomajiConverter) -> InputEffect {
        beganWithSecureInput = isSecureInput()
        var converter = converter
        let reading = converter.flush()
        let alternatives = correctsTypos() && rejectedCorrection != reading.text ? typoAlternatives(for: reading) : []
        nextRequestID += 1
        state = .converting(reading: reading, alternatives: alternatives, requestID: nextRequestID)
        return .requestConversion(
            id: nextRequestID, reading: reading.text, segmentation: .automatic, context: context,
            alternatives: alternatives.isEmpty ? nil : ConversionAlternatives(alternatives)
        )
    }

    private mutating func takeDisplayedText() -> String? {
        defer { state = .composing(RomajiConverter()) }
        switch state {
        case .composing(var converter):
            let text = converter.flush().text
            return text.isEmpty ? nil : text
        case .converting(let reading, _, _): return reading.text
        case .selecting(let selection), .resizing(let selection, _, _): return selection.markedText
        }
    }

    private func update(
        commit: String? = nil, before: String, rangeBefore: NSRange?,
        learning: LearnParams? = nil, forget: ForgetParams? = nil
    ) -> InputUpdate {
        InputUpdate(
            commit: commit,
            // insertTextで未確定領域が消えるので、同じ文字列で始まる次の入力も描き直す。
            refreshMarkedText: scalars(markedText) != scalars(before) || focusedSegmentRange != rangeBefore
                || (commit != nil && !markedText.isEmpty),
            learning: learning, forget: forget
        )
    }
}
