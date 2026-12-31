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
    public let learning: [LearnParams]
    public let forget: ForgetParams?

    init(commit: String?, refreshMarkedText: Bool, learning: [LearnParams] = [], forget: ForgetParams? = nil) {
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

        var markedText: String {
            switch self {
            case .composing(let converter): return converter.markedText
            case .converting(let reading, _, _): return reading.text
            case .selecting(let selection), .resizing(let selection, _, _): return selection.markedText
            }
        }

        var segmentSelection: SegmentSelection? {
            switch self {
            case .selecting(let selection), .resizing(let selection, _, _): return selection
            default: return nil
            }
        }
    }

    private enum Chunk {
        case converted(SegmentSelection, beganWithSecureInput: Bool, rejectedCorrection: String?)
        case reading(TypedReading, beganWithSecureInput: Bool, rejectedCorrection: String?)

        var markedText: String {
            switch self {
            case .converted(let selection, _, _): return selection.markedText
            case .reading(let reading, _, _): return reading.text
            }
        }

        var beganWithSecureInput: Bool {
            switch self {
            case .converted(_, let secure, _), .reading(_, let secure, _): return secure
            }
        }

        var rejectedCorrection: String? {
            switch self {
            case .converted(_, _, let rejected), .reading(_, _, let rejected): return rejected
            }
        }

        var learnParams: LearnParams? {
            guard case .converted(let selection, false, _) = self else { return nil }
            return selection.learnParams
        }

        var restoredState: State {
            switch self {
            case .converted(let selection, _, _): return .selecting(selection)
            case .reading(let reading, _, _): return .composing(RomajiConverter(composed: reading))
            }
        }
    }

    /// 積んだ部分と編集中の部分を一緒に表示・確定・破棄する。
    private struct Composition {
        var state = State.composing(RomajiConverter())
        private(set) var chunks: [Chunk] = []
        var beganWithSecureInput = false
        var rejectedCorrection: String?

        var prefixText: String { chunks.map(\.markedText).joined() }
        var markedText: String { prefixText + state.markedText }
        var hasChunks: Bool { !chunks.isEmpty }
        var learnParams: [LearnParams] {
            var learning = chunks.compactMap(\.learnParams)
            if !beganWithSecureInput, let current = state.segmentSelection?.learnParams {
                learning.append(current)
            }
            return learning
        }

        mutating func append(_ character: Character) {
            var converter: RomajiConverter
            switch state {
            case .composing(let current):
                converter = current
            case .converting(let reading, _, _):
                chunks.append(.reading(
                    reading, beganWithSecureInput: beganWithSecureInput, rejectedCorrection: rejectedCorrection
                ))
                converter = RomajiConverter()
            case .selecting(let selection), .resizing(let selection, _, _):
                chunks.append(.converted(
                    selection, beganWithSecureInput: beganWithSecureInput, rejectedCorrection: rejectedCorrection
                ))
                converter = RomajiConverter()
            }
            let before = converter.markedText
            converter.append(character)
            if scalars(converter.markedText) != scalars(before) { rejectedCorrection = nil }
            state = .composing(converter)
        }

        mutating func restoreLastChunk() {
            guard let chunk = chunks.popLast() else { return }
            state = chunk.restoredState
            beganWithSecureInput = chunk.beganWithSecureInput
            rejectedCorrection = chunk.rejectedCorrection
        }

        mutating func takeDisplayedText() -> String? {
            let current: String
            switch state {
            case .composing(var converter): current = converter.flush().text
            default: current = state.markedText
            }
            let text = prefixText + current
            self = Self()
            return text.isEmpty ? nil : text
        }
    }

    private var composition = Composition() {
        didSet {
            if case .selecting(let before) = oldValue.state, case .selecting(let after) = composition.state,
               before == after { return }
            candidateGeneration = UUID()
        }
    }
    private var nextRequestID = 0
    private let correctsTypos: () -> Bool
    private let learnsConversions: () -> Bool
    private let isSecureInput: () -> Bool
    private(set) var context = ""

    /// 遅れて届く候補クリックの対象。移動や伸縮後に同じ表示へ戻っても再利用しない。
    private(set) var candidateGeneration = UUID()

    /// 診断用の状態名。入力内容や候補は含めない。
    var stateKind: String {
        switch composition.state {
        case .composing: return "composing"
        case .converting: return "converting"
        case .selecting: return "selecting"
        case .resizing: return "resizing"
        }
    }

    var markedText: String { composition.markedText }

    var keepsAlphabet: Bool {
        if case .composing(let converter) = composition.state { return converter.keepsAlphabet }
        return false
    }

    var candidateSelection: CandidateSelection? {
        composition.state.segmentSelection?.candidateSelection
    }

    /// 未確定文字列の中の注目文節の範囲。AppKitへ渡すUTF-16単位。
    var focusedSegmentRange: NSRange? {
        guard var range = composition.state.segmentSelection?.focusedRange else { return nil }
        range.location += composition.prefixText.utf16.count
        return range
    }

    private var conversionContext: String { String((context + composition.prefixText).suffix(40)) }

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
        let learningBefore = composition.learnParams
        var handled = true
        var commit: String? = nil
        var effect: InputEffect? = nil
        var forget: ForgetParams? = nil
        switch (composition.state, key) {
        case (_, .character(let character)):
            composition.append(character)
        case (.composing(var converter), .space) where converter.keepsAlphabet:
            converter.append(" ")
            composition.state = .composing(converter)
        case (.composing(let converter), .space(shift: false)):
            if converter.markedText.isEmpty {
                handled = composition.hasChunks
            } else {
                effect = beginConversion(converter)
            }
        case (.composing(var converter), .transform(let transform)):
            if converter.markedText.isEmpty {
                handled = composition.hasChunks
            } else {
                composition.beganWithSecureInput = isSecureInput()
                composition.state = .selecting(SegmentSelection(reading: converter.flush(), transform: transform))
            }
        case (.composing, .left) where composition.hasChunks,
             (.composing, .right) where composition.hasChunks,
             (.composing, .up) where composition.hasChunks,
             (.composing, .down) where composition.hasChunks,
             (.composing, .forget) where composition.hasChunks:
            break
        case (.converting, .space(shift: false)), (.converting, .up), (.converting, .down),
             (.converting, .left), (.converting, .right), (.converting, .transform), (.converting, .forget),
             (.resizing, .space(shift: false)), (.resizing, .up), (.resizing, .down),
             (.resizing, .left), (.resizing, .right), (.resizing, .transform), (.resizing, .forget):
            break
        case (.selecting(var selection), .transform(let transform)):
            selection.transform(transform)
            composition.state = .selecting(selection)
        case (.selecting(var selection), .space(shift: false)),
             (.selecting(var selection), .down):
            selection.moveCandidate(by: 1)
            composition.state = .selecting(selection)
        case (.selecting(var selection), .up):
            selection.moveCandidate(by: -1)
            composition.state = .selecting(selection)
        case (.selecting(var selection), .left(shift: false)),
             (.selecting(var selection), .right(shift: false)):
            selection.moveFocus(by: key == .left(shift: false) ? -1 : 1)
            composition.state = .selecting(selection)
        case (.selecting(let selection), .left(shift: true)),
             (.selecting(let selection), .right(shift: true)):
            let offset = key == .left(shift: true) ? -1 : 1
            if let resized = selection.resize(by: offset) {
                nextRequestID += 1
                composition.state = .resizing(
                    previous: selection, requestID: nextRequestID, focusedLength: resized.focusedLength
                )
                effect = .requestConversion(
                    id: nextRequestID, reading: selection.reading.text, segmentation: resized.segmentation, context: conversionContext
                )
            }
        case (.selecting(let selection), .forget):
            let converter = RomajiConverter(composed: selection.source.original)
            if converter.keepsAlphabet {
                composition.state = .composing(converter)
            } else {
                forget = selection.forgetParams
                effect = beginConversion(converter)
            }
        case (_, .space(shift: true)):
            commit = (composition.takeDisplayedText() ?? "") + Self.fullWidthSpace
        case (.converting(let reading, _, _), .escape), (.converting(let reading, _, _), .backspace):
            // 仮名はローマ字に戻さず、末尾の1文字削除と末尾への追加入力を受け付ける。末尾に残った英小文字は次の入力とつながる。
            composition.state = .composing(RomajiConverter(composed: reading))
        case (.selecting(let selection), .escape), (.selecting(let selection), .backspace),
             (.resizing(let selection, _, _), .escape), (.resizing(let selection, _, _), .backspace):
            switch selection.source {
            case .original(let reading):
                composition.state = .composing(RomajiConverter(composed: reading))
            case .corrected(_, let original):
                composition.rejectedCorrection = original.text
                composition.state = .composing(RomajiConverter(composed: original))
            }
        case (.composing(let converter), .backspace) where converter.markedText.isEmpty && composition.hasChunks,
             (.composing(let converter), .escape) where converter.markedText.isEmpty && composition.hasChunks:
            composition.restoreLastChunk()
        case (.composing(var converter), .backspace):
            let readingBefore = converter.markedText
            converter.backspace()
            if scalars(converter.markedText) != scalars(readingBefore) { composition.rejectedCorrection = nil }
            composition.state = .composing(converter)
            handled = !before.isEmpty
        case (.composing, .escape):
            composition.state = .composing(RomajiConverter())
            handled = !before.isEmpty
        case (_, .enter), (_, .other), (_, .forget), (_, .down), (_, .up), (_, .left), (_, .right):
            commit = composition.takeDisplayedText()
            handled = key == .enter && commit != nil
        }
        // 確定を先に反映し、キーをアプリへ渡すときは文脈を捨てる。
        if let commit { context = String((context + commit).suffix(40)) }
        if !handled { context = "" }
        return KeyResult(
            handled: handled, effect: effect,
            update: update(commit: commit, before: before, rangeBefore: rangeBefore,
                learning: commit != nil && learnsConversions() && !isSecureInput() ? learningBefore : [], forget: forget)
        )
    }

    mutating func receiveConversion(id: Int, result: Result<ConversionResult, ServerError>) -> InputUpdate? {
        // 待機中だけが要求IDを持つ。取り消しや確定のあとには照合先がない。
        let before = markedText
        let rangeBefore = focusedSegmentRange
        switch composition.state {
        case .converting(let reading, let alternatives, let requestID) where id == requestID:
            if case .success(let conversion) = result,
               let source = SelectionReading(original: reading, corrected: conversion.correctedReading, alternatives: alternatives),
               let selection = SegmentSelection(source: source, segments: conversion.segments) {
                composition.state = .selecting(selection)
            } else {
                composition.state = .composing(RomajiConverter(composed: reading))
            }
        case .resizing(let previous, let requestID, let focusedLength) where id == requestID:
            if case .success(let conversion) = result,
               conversion.correctedReading == nil,
               let selection = previous.replacingTail(with: conversion.segments, focusedLength: focusedLength) {
                composition.state = .selecting(selection)
            } else {
                composition.state = .selecting(previous)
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
              case .selecting(var selection) = composition.state, selection.selectCandidate(at: index) else {
            return nil
        }
        composition.state = .selecting(selection)
        return update(before: before, rangeBefore: rangeBefore)
    }

    mutating func commitComposition() -> InputUpdate {
        handle(.other).update
    }

    mutating func discardComposition() {
        composition = Composition()
        context = ""
    }

    private mutating func beginConversion(_ converter: RomajiConverter) -> InputEffect {
        composition.beganWithSecureInput = isSecureInput()
        var converter = converter
        let reading = converter.flush()
        let alternatives = correctsTypos() && composition.rejectedCorrection != reading.text ? typoAlternatives(for: reading) : []
        nextRequestID += 1
        composition.state = .converting(reading: reading, alternatives: alternatives, requestID: nextRequestID)
        return .requestConversion(
            id: nextRequestID, reading: reading.text, segmentation: .automatic, context: conversionContext,
            alternatives: alternatives.isEmpty ? nil : ConversionAlternatives(alternatives)
        )
    }

    private func update(
        commit: String? = nil, before: String, rangeBefore: NSRange?,
        learning: [LearnParams] = [], forget: ForgetParams? = nil
    ) -> InputUpdate {
        InputUpdate(
            commit: commit,
            refreshMarkedText: scalars(markedText) != scalars(before) || focusedSegmentRange != rangeBefore,
            learning: learning, forget: forget
        )
    }
}
