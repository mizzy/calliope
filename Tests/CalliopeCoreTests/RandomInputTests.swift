import Foundation
import Testing
@testable import CalliopeCore

struct RandomInputTests {
    @Test(arguments: romajiProperties.indices)
    func romaji(propertyIndex: Int) throws {
        let (name, property) = romajiProperties[propertyIndex]
        try checkRandomCases(seed: 0x524F_4D41_4A49, generate: { random in
            (0..<(1 + random.index(12))).flatMap { _ in generateCharacters(&random) }
        }) { characters in
            property(characters).map { "\(name): \($0)" }
        }
    }

    @Test
    func keysWithLearning() throws {
        try checkRandomCases(seed: 0x4B45_5953, generate: generateOperations) {
            checkOperations($0, correctsTypos: false)
        }
    }

    @Test
    func keysWithCorrectionAndLearning() throws {
        try checkRandomCases(seed: 0x4655_4C4C, generate: generateOperations) {
            checkOperations($0, correctsTypos: true)
        }
    }

    @Test
    func conversionCancellation() throws {
        try checkCancellation(seed: 0x4341_4E43_454C, continuation: false)
    }

    @Test
    func continuationCancellation() throws {
        try checkCancellation(seed: 0x434F_4E54_494E, continuation: true)
    }
}

private struct SplitMix64 {
    var state: UInt64

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var value = state
        value = (value ^ (value >> 30)) &* 0xBF58_476D_1CE4_E5B9
        value = (value ^ (value >> 27)) &* 0x94D0_49BB_1331_11EB
        return value ^ (value >> 31)
    }

    mutating func index(_ count: Int) -> Int {
        Int(next() % UInt64(count))
    }
}

private struct RandomInputFailure: Error, CustomStringConvertible {
    let description: String
}

private func checkRandomCases<Element>(
    seed: UInt64,
    generate: (inout SplitMix64) -> [Element],
    minimize: ([Element], ([Element]) -> Bool) -> [Element] = { shrink($0, fails: $1) },
    property: @escaping ([Element]) -> String?
) throws {
    let count: Int
    if let value = ProcessInfo.processInfo.environment["CALLIOPE_RANDOM_CASES"] {
        guard let parsed = Int(value), parsed > 0 else {
            throw RandomInputFailure(description: "CALLIOPE_RANDOM_CASESには正の整数が必要: \(value.debugDescription)")
        }
        count = parsed
    } else {
        count = 1000
    }
    for index in 0..<count {
        try autoreleasepool {
            let caseSeed = seed &* 1_000_003 &+ UInt64(index) &* 0x2545_F491_4F6C_DD1D
            var random = SplitMix64(state: caseSeed)
            let input = generate(&random)
            if property(input) != nil {
                let minimal = minimize(input) { property($0) != nil }
                throw RandomInputFailure(description: """
                    \(index + 1)件目（CALLIOPE_RANDOM_CASESをこの値以上にすると再現）
                    種=\(caseSeed)（SplitMix64の初期状態）
                    最小の入力=\(String(reflecting: minimal))
                    性質: \(property(minimal)!)
                    """)
            }
        }
    }
}

private func shrink<Element>(_ input: [Element], fails: ([Element]) -> Bool) -> [Element] {
    var input = input
    var size = max(1, input.count / 2)
    while true {
        var index = 0
        var removed = false
        while index < input.count {
            var candidate = input
            candidate.removeSubrange(index..<min(index + size, input.count))
            if fails(candidate) {
                input = candidate
                removed = true
            } else {
                index += size
            }
        }
        if size == 1 && !removed { return input }
        size = max(1, size / 2)
    }
}

private enum Operation: CustomStringConvertible {
    case key(Key)
    case reply(Int)
    case fail
    case stale(Int)
    case click(Int)

    var description: String {
        switch self {
        case .key(.character(let character)): return String(character).debugDescription
        case .key(let key): return "\(key)"
        case .reply(let value): return "reply(\(value))"
        case .fail: return "fail"
        case .stale(let value): return "stale(\(value))"
        case .click(let index): return "click(\(index))"
        }
    }
}

private let syllables = RomajiTable.kana.keys.filter { $0.allSatisfy(\.isLetter) }.sorted()
private let printableCharacters = (0x21...0x7E).map { Character(UnicodeScalar($0)!) }

private func generateCharacters(_ random: inout SplitMix64) -> [Character] {
    switch random.index(20) {
    case 0..<9: return Array(syllables[random.index(syllables.count)])
    case 9..<12: return [Array("aiueoknstyhr")[random.index(12)]]
    case 12: return ["n"]
    case 13..<16: return [Array("0123456789")[random.index(10)]]
    case 16: return [Array("-,.[]!?/'")[random.index(9)]]
    case 17: return random.index(3) == 0 ? [Array("ABCKNZ")[random.index(6)]] : ["k"]
    default: return [printableCharacters[random.index(printableCharacters.count)]]
    }
}

private func generateOperations(_ random: inout SplitMix64) -> [Operation] {
    var operations: [Operation] = []
    for _ in 0..<(1 + random.index(29)) {
        if random.index(40) == 0 {
            let syllables = ["ka", "ki", "ku", "na", "mi", "ra", "yo", "ke"]
            for _ in 0..<(4 + random.index(2)) {
                operations += syllables[random.index(syllables.count)].map { .key(.character($0)) }
            }
            operations += [
                .key(.space(shift: false)), .reply(1 + 2 * random.index(500)),
                .key(random.index(2) == 0 ? .escape : .backspace), .key(.space(shift: false)),
            ]
            continue
        }
        switch random.index(26) {
        case 0..<10:
            operations += generateCharacters(&random).map { .key(.character($0)) }
        case 10..<14:
            operations.append(.key(.space(shift: false)))
            if random.index(5) > 0 { operations.append(.reply(random.index(1000))) }
        case 14:
            operations.append(.reply(random.index(1000)))
        case 15, 16:
            operations.append(.key(.backspace))
        case 17:
            operations.append(.key(.escape))
        case 18:
            operations.append(.key(random.index(2) == 0 ? .up : .down))
        case 19:
            operations.append(.key(random.index(2) == 0 ? .left(shift: false) : .right(shift: false)))
        case 20, 21:
            operations.append(.key(random.index(2) == 0 ? .left(shift: true) : .right(shift: true)))
            if random.index(5) > 0 { operations.append(.reply(random.index(1000))) }
        case 22:
            operations.append(.key(.transform(ScriptTransform.allCases[random.index(5)])))
        case 23:
            operations.append([.key(.enter), .key(.space(shift: true)), .key(.other), .fail][random.index(4)])
        case 24:
            operations.append(random.index(2) == 0 ? .stale(random.index(1000)) : .click(random.index(8)))
        default:
            operations.append(.key(.forget))
            if random.index(2) == 0 { operations.append(.reply(random.index(1000))) }
        }
    }
    return operations
}

// 候補は読みに目印をはさんだもの。目印はローマ字表から出ない文字。
private let candidateMarks = Set<Character>("〔〕【】〈〉⦅⦆")

private func withoutCandidateMarks(_ text: String) -> String {
    String(text.filter { !candidateMarks.contains($0) })
}

private func conversionReply(for effect: InputEffect, value: Int) -> ConversionResult {
    let original: String
    let segmentation: Segmentation
    let alternatives: ConversionAlternatives?
    switch effect {
    case .requestConversion(_, let reading, let requestedSegmentation, _, let requestedAlternatives):
        original = reading
        segmentation = requestedSegmentation
        alternatives = requestedAlternatives
    }
    var reading = original
    var corrected: String?
    if let alternatives, value % 2 == 1 {
        let readings = alternatives.swaps + alternatives.others
        if !readings.isEmpty {
            corrected = readings[value % readings.count]
            reading = corrected!
        }
    }
    let scalars = Array(reading.unicodeScalars)
    var cuts: [Int] = []
    switch segmentation {
    case .exact(let boundaries):
        cuts = boundaries
    case .resegmentTail(let boundaries):
        cuts = boundaries
        var position = boundaries.last ?? 0
        while true {
            position += 1 + (value + position) % 3
            if position >= scalars.count { break }
            cuts.append(position)
        }
    case .automatic:
        var position = 0
        while true {
            position += 1 + (value / 2 + position) % 4
            if position >= scalars.count { break }
            cuts.append(position)
        }
    }
    var segments: [ConversionSegment] = []
    var start = 0
    for end in cuts + [scalars.count] {
        var scalarView = String.UnicodeScalarView()
        scalarView.append(contentsOf: scalars[start..<end])
        start = end
        let text = String(scalarView)
        segments.append(ConversionSegment(
            reading: text, candidates: ["〔\(text)〕", "【\(text)】", "〈\(text)〉", "⦅\(text)⦆"], emoji: ["⦅\(text)⦆"]
        ))
    }
    return ConversionResult(segments: segments, correctedReading: corrected)
}

private func requestID(_ effect: InputEffect) -> Int {
    switch effect {
    case .requestConversion(let id, _, _, _, _): return id
    }
}

private final class RecordingClient: CompositionClient {
    var document = ""
    var marked = ""
    var focusedRange: NSRange?

    var markedTextState: MarkedTextState {
        marked.isEmpty ? .absent : .present(NSRange(location: document.utf16.count, length: marked.utf16.count))
    }

    func insertText(_ text: String) {
        document += text
        marked = ""
    }

    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?) {
        marked = text
        focusedRange = focusedSegmentRange
    }
}

private func digits(_ text: String) -> String {
    let halfwidth = text.applyingTransform(.fullwidthToHalfwidth, reverse: false) ?? text
    return String(halfwidth.filter { $0.isASCII && $0.isNumber })
}

private func hiragana(_ text: String) -> String {
    text.applyingTransform(.hiraganaToKatakana, reverse: true) ?? text
}

private func sameScalars(_ first: String, _ second: String) -> Bool {
    first.unicodeScalars.elementsEqual(second.unicodeScalars)
}

// 入力の読みを控える。応答の受理、文字種・補正の状態、積んだ部分の表示は実際の状態を参照する。
private struct ReadingModel {
    enum Phase { case composing, waiting, selecting, resizing }
    struct Part {
        var converter = RomajiConverter()
        var phase = Phase.composing
        var transformed = false
        var corrected = false
        var prefixText = ""
        var singleSegmentReading: String?
    }
    var stack: [Part] = []
    var current = Part()

    static func flushed(_ converter: RomajiConverter) -> RomajiConverter {
        var converter = converter
        return RomajiConverter(composed: converter.flush())
    }

    var text: String { (stack + [current]).map { $0.converter.markedText }.joined() }
    var transformed: Bool { current.transformed || stack.contains { $0.transformed } }
    var corrected: Bool { current.corrected || stack.contains { $0.corrected } }
    var flushedText: String {
        stack.map { $0.converter.markedText }.joined() + Self.flushed(current.converter).markedText
    }
}

private func checkOperations(_ operations: [Operation], correctsTypos: Bool) -> String? {
    var rejectedCorrection: String?
    var learned: [LearnParams] = []
    let composition = ClientComposition(
        correctsTypos: { correctsTypos }, learnsConversions: { true }, isSecureInput: { false },
        onLearn: { learned.append($0) }, onForget: { _ in }
    )
    let client = RecordingClient()
    var model = ReadingModel()
    var waiting: InputEffect?
    var waitingFocusedLength: Int?
    var previousRequest: InputEffect?
    for (index, operation) in operations.enumerated() {
        let before = composition.markedText
        let documentBefore = client.document
        let stateBefore = composition.stateKind
        let modelBefore = model
        let selectionBefore = composition.candidateSelection
        func failure(_ reason: String) -> String {
            "\(reason) | 操作\(index)=\(operation) | 前=\(before.debugDescription)[\(stateBefore)] "
                + "後=\(composition.markedText.debugDescription)[\(composition.stateKind)] "
                + "画面=\(client.marked.debugDescription) 確定=\(client.document.dropFirst(documentBefore.count).debugDescription) "
                + "期待=\(model.text.debugDescription)"
        }
        learned = []
        var commits = false
        var suffix = ""
        var expectedCandidateIndex: Int?
        switch operation {
        case .key(let key):
            let empty = model.current.converter.markedText.isEmpty
            switch (model.current.phase, key) {
            case (_, .character(let character)):
                if model.current.phase != .composing {
                    model.stack.append(model.current)
                    model.current = .init(prefixText: before)
                }
                model.current.converter.append(character)
            case (.composing, .space) where model.current.converter.keepsAlphabet:
                model.current.converter.append(" ")
            case (_, .space(shift: true)):
                commits = true
                suffix = "\u{3000}"
            case (.composing, .space):
                if !empty {
                    model.current.converter = ReadingModel.flushed(model.current.converter)
                    model.current.phase = .waiting
                }
            case (.composing, .transform):
                if !empty {
                    model.current.converter = ReadingModel.flushed(model.current.converter)
                    model.current.phase = .selecting
                    model.current.transformed = true
                    model.current.singleSegmentReading = nil
                }
            case (.selecting, .transform):
                model.current.transformed = true
                model.current.singleSegmentReading = nil
            case (.composing, .backspace), (.composing, .escape):
                if empty {
                    if let part = model.stack.popLast() {
                        model.current = part
                        if part.phase == .waiting { model.current.phase = .composing }
                        if part.phase == .resizing { model.current.phase = .selecting }
                    }
                } else if key == .backspace {
                    model.current.converter.backspace()
                } else {
                    model.current.converter = RomajiConverter()
                }
            case (_, .backspace), (_, .escape):
                model.current.phase = .composing
                model.current.transformed = false
                model.current.corrected = false
                model.current.singleSegmentReading = nil
            case (_, .enter), (_, .other):
                commits = true
            case (.composing, _):
                commits = model.stack.isEmpty
            case (.selecting, .forget):
                model.current.transformed = false
                model.current.corrected = false
                model.current.singleSegmentReading = nil
                model.current.phase = model.current.converter.keepsAlphabet ? .composing : .waiting
            default: break
            }
            if stateBefore == "selecting", let selectionBefore {
                switch key {
                case .up:
                    expectedCandidateIndex = (selectionBefore.index + selectionBefore.candidates.count - 1) % selectionBefore.candidates.count
                case .down, .space(shift: false):
                    expectedCandidateIndex = (selectionBefore.index + 1) % selectionBefore.candidates.count
                default: break
                }
            }
            let result = composition.handle(key, client: client)
            if case .requestConversion(_, let reading, _, _, let alternatives)? = result.effect,
               stateBefore == "composing", let rejectedCorrection,
               sameScalars(rejectedCorrection, reading) {
                if alternatives != nil { return failure("取り消した打ち間違いの補正がまた出る") }
            }
            if modelBefore.current.corrected, key == .escape || key == .backspace {
                let expected = model.current.prefixText + model.current.converter.markedText
                if !sameScalars(composition.markedText, expected) {
                    return failure("補正の取り消しで元の読みに戻らない: 期待=\(expected.debugDescription)")
                }
                rejectedCorrection = model.current.converter.markedText
            } else if key != .space(shift: false) {
                rejectedCorrection = nil
            }
            if let effect = result.effect {
                previousRequest = waiting ?? previousRequest
                waiting = effect
                waitingFocusedLength = nil
                if stateBefore == "selecting", let selectionBefore, selectionBefore.transformRowCount == 0,
                   key == .left(shift: true) || key == .right(shift: true) {
                    waitingFocusedLength = withoutCandidateMarks(selectionBefore.selectedCandidate).unicodeScalars.count
                        + (key == .left(shift: true) ? -1 : 1)
                }
                model.current.singleSegmentReading = nil
                if model.current.phase == .selecting { model.current.phase = .resizing }
            }
            if !result.handled && !composition.markedText.isEmpty {
                return failure("キーをアプリへ渡したのに未確定が残る")
            }
            if !before.isEmpty && !result.handled && !commits && key != .other {
                return failure("未確定があるのにキーがアプリへ渡る")
            }
        case .reply(let value):
            if let effect = waiting {
                let reply = conversionReply(for: effect, value: value)
                let update = composition.receiveConversion(
                    id: requestID(effect), result: .success(reply), client: client
                )
                if update != nil { model.current.phase = .selecting }
                if (stateBefore == "converting" || stateBefore == "resizing") && composition.stateKind != "selecting" {
                    return failure("正しい答えを受け取らない")
                }
                if stateBefore == "converting", update != nil {
                    model.current.corrected = composition.candidateSelection?.correctionDisplayText != nil
                    model.current.singleSegmentReading = reply.segments.count == 1 ? reply.segments[0].reading : nil
                }
                if stateBefore == "resizing", let expected = waitingFocusedLength {
                    guard let selection = composition.candidateSelection,
                          withoutCandidateMarks(selection.selectedCandidate).unicodeScalars.count == expected else {
                        return failure("伸縮の答えで注目文節の読みの長さが変わらない: 期待=\(expected)")
                    }
                }
                previousRequest = effect
                waiting = nil
                waitingFocusedLength = nil
            }
        case .fail:
            if let effect = waiting {
                if composition.receiveConversion(id: requestID(effect), result: .failure(.timeout), client: client) != nil {
                    model.current.phase = model.current.phase == .resizing ? .selecting : .composing
                }
                previousRequest = effect
                waiting = nil
                waitingFocusedLength = nil
            }
        case .stale(let value):
            if let effect = previousRequest,
               composition.receiveConversion(
                   id: requestID(effect), result: .success(conversionReply(for: effect, value: value)), client: client
               ) != nil {
                return failure("古い答えを受け取った")
            }
        case .click(let index):
            if stateBefore == "selecting", let selectionBefore {
                expectedCandidateIndex = selectionBefore.candidates.indices.contains(index) ? index : selectionBefore.index
            }
            _ = composition.selectCandidate(at: index, generation: composition.candidateGeneration, client: client)
            if stateBefore == "selecting" {
                model.current.transformed = model.current.transformed || (composition.candidateSelection?.transformRowCount ?? 0) > 0
            }
        }
        if let expected = expectedCandidateIndex, composition.candidateSelection?.index != expected {
            return failure("候補の番号が動かない: 期待=\(expected) 実際=\(String(describing: composition.candidateSelection?.index))")
        }
        if commits { model = ReadingModel() }
        if !sameScalars(client.marked, composition.markedText) {
            return failure("画面の未確定が内部と違う")
        }
        let inserted = String(client.document.unicodeScalars.dropFirst(documentBefore.unicodeScalars.count))
        if commits {
            var expected = before
            // 確定時の末尾のnだけは「ん」になる。
            if modelBefore.current.phase == .composing, !sameScalars(modelBefore.text, modelBefore.flushedText) {
                expected = String(before.dropLast(modelBefore.current.converter.markedText.count))
                    + ReadingModel.flushed(modelBefore.current.converter).markedText
            }
            if !sameScalars(inserted, expected + suffix) {
                return failure("見えていたものと違う確定: 期待=\((expected + suffix).debugDescription)")
            }
        } else if !inserted.isEmpty {
            return failure("確定の操作でないのに確定した")
        }
        if !model.corrected {
            // F6〜F10で文字種を変えたあとは数字の増減と確定だけを見る。
            if !model.transformed && !sameScalars(hiragana(withoutCandidateMarks(composition.markedText)), hiragana(model.text)) {
                return failure("打った文字と表示が違う")
            }
            if digits(composition.markedText) != digits(model.text) { return failure("数字が増減した") }
        }
        if commits, stateBefore == "selecting", modelBefore.stack.isEmpty,
           let reading = modelBefore.current.singleSegmentReading, let selectionBefore,
           selectionBefore.transformRowCount == 0, [1, 2].contains(selectionBefore.index),
           selectionBefore.selectedCandidate == (selectionBefore.index == 1 ? "【\(reading)】" : "〈\(reading)〉") {
            guard learned.count == 1, sameScalars(learned[0].reading, reading),
                  learned[0].segments.count == 1,
                  sameScalars(learned[0].segments[0].reading, reading),
                  sameScalars(learned[0].segments[0].surface, selectionBefore.selectedCandidate) else {
                return failure("候補を変えた1文節の学習が1件届かない: 読み=\(reading) 学習=\(learned)")
            }
        }
        if let selection = composition.candidateSelection {
            guard let range = composition.focusedSegmentRange,
                  range.location >= 0, range.length >= 0, range.location <= composition.markedText.utf16.count,
                  range.length <= composition.markedText.utf16.count - range.location,
                  sameScalars((composition.markedText as NSString).substring(with: range), selection.selectedCandidate) else {
                return failure("注目範囲と候補が合わない")
            }
            if client.focusedRange != range { return failure("画面の注目範囲が古い") }
            if Set(selection.candidates.map { Array($0.unicodeScalars) }).count != selection.candidates.count,
               selection.transformRowCount == 0 {
                return failure("候補が重なる")
            }
        } else if composition.stateKind == "selecting" {
            return failure("候補がない")
        }
        if !learned.isEmpty && !commits { return failure("確定していないのに学習した") }
        var remaining = Substring(inserted)
        for learning in learned {
            let surface = learning.segments.map(\.surface).joined()
            guard let range = remaining.range(of: surface, options: .literal) else {
                return failure("確定していない語を学習した: \(surface.debugDescription)")
            }
            remaining = remaining[range.upperBound...]
            if !sameScalars(learning.segments.map(\.reading).joined(), learning.reading) {
                return failure("学習の読みが文節と合わない")
            }
            if !correctsTypos && !sameScalars(hiragana(withoutCandidateMarks(surface)), hiragana(learning.reading)) {
                return failure("学習の表記と読みが合わない")
            }
        }
        if let effect = waiting, composition.stateKind != "converting" && composition.stateKind != "resizing" {
            previousRequest = effect
            waiting = nil
            waitingFocusedLength = nil
        }
    }
    return nil
}

private func sessionState(_ session: InputSession) -> String {
    "\(session.stateKind)|\(session.markedText)|"
        + "\(session.candidateSelection.map { "\($0.candidates)@\($0.index)" } ?? "-")|"
        + "\(session.focusedSegmentRange.map { "\($0)" } ?? "-")|context=\(session.context.debugDescription)"
}

private func drive(_ session: inout InputSession, operations: [Operation]) -> [String] {
    var waiting: InputEffect?
    var log: [String] = []
    for operation in operations {
        switch operation {
        case .key(let key):
            let result = session.handle(key)
            if let effect = result.effect { waiting = effect }
            log.append("\(result.handled)|\(result.update.commit ?? "-")|" + sessionState(session))
        case .reply(let value):
            if let effect = waiting {
                _ = session.receiveConversion(id: requestID(effect), result: .success(conversionReply(for: effect, value: value)))
                waiting = nil
            }
            log.append(sessionState(session))
        case .fail:
            if let effect = waiting {
                _ = session.receiveConversion(id: requestID(effect), result: .failure(.timeout))
                waiting = nil
            }
            log.append(sessionState(session))
        default: break
        }
    }
    return log
}

private func checkCancellation(seed: UInt64, continuation: Bool) throws {
    try checkRandomCases(seed: seed, generate: { random in
        var parts = [generateOperations(&random), generateOperations(&random), generateOperations(&random)]
        parts[0] += generateCharacters(&random).map { .key(.character($0)) }
        if continuation { parts[0] += [.key(.space(shift: false)), .reply(random.index(1000))] }
        return parts
    }, minimize: { parts, fails in
        var parts = parts
        var previousCount: Int
        repeat {
            previousCount = parts.reduce(0) { $0 + $1.count }
            for index in parts.indices {
                let previous = parts
                parts[index] = shrink(parts[index]) { candidate in
                    var shortened = previous
                    shortened[index] = candidate
                    return fails(shortened)
                }
            }
        } while parts.reduce(0, { $0 + $1.count }) != previousCount
        return parts
    }) { checkCancellation($0, continuation: continuation) }
}

// 前置き、変換中の操作または追加入力、そのあとの操作を比べる。
private func checkCancellation(_ parts: [[Operation]], continuation: Bool) -> String? {
    var session = InputSession(correctsTypos: { false })
    _ = drive(&session, operations: parts[0])
    var baseline: InputSession
    if !continuation {
        guard session.stateKind == "composing", !session.markedText.isEmpty, !session.keepsAlphabet else { return nil }
        // 変換を始めると末尾のnは「ん」に決まり、取り消しても戻さない仕様のため除く
        if session.markedText.hasSuffix("n") || session.markedText.hasSuffix("ny") { return nil }
        baseline = session
        let result = session.handle(.space(shift: false))
        guard let effect = result.effect else { return nil }
        _ = session.receiveConversion(id: requestID(effect), result: .success(conversionReply(for: effect, value: 7)))
        let inner = parts[1].filter { operation in
            switch operation {
            case .key(.up), .key(.down), .key(.left), .key(.right), .key(.transform), .key(.space(shift: false)), .reply:
                return true
            default: return false
            }
        }
        _ = drive(&session, operations: inner)
        _ = session.handle(.escape)
    } else {
        guard session.stateKind == "selecting" else { return nil }
        baseline = session
        let typed = parts[1].compactMap { operation -> Key? in
            if case .key(let key) = operation, case .character = key { return key }
            return nil
        }
        guard !typed.isEmpty else { return nil }
        let prefixCount = session.markedText.count
        for key in typed { _ = session.handle(key) }
        for _ in 0..<max(0, session.markedText.count - prefixCount) { _ = session.handle(.backspace) }
        _ = session.handle(.backspace)
    }
    let name = continuation ? "続きの取り消し" : "変換の取り消し"
    if sessionState(session) != sessionState(baseline) {
        return "\(name)直後: \(sessionState(session)) / はじめから: \(sessionState(baseline))"
    }
    let actual = drive(&session, operations: parts[2])
    let expected = drive(&baseline, operations: parts[2])
    for (index, (first, second)) in zip(actual, expected).enumerated() where first != second {
        return "\(name)のあと\(index): \(first) / はじめから: \(second)"
    }
    return nil
}

private func converter(for characters: [Character]) -> RomajiConverter {
    var converter = RomajiConverter()
    for character in characters { converter.append(character) }
    return converter
}

private let romajiProperties: [(String, ([Character]) -> String?)] = [
    ("数字が消えず順も変わらない", { characters in
        let original = converter(for: characters)
        let expected = digits(String(characters))
        var flushed = original
        let actual = digits(flushed.flush().text)
        let visible = digits(original.markedText)
        return actual == expected && visible == expected ? nil : "表示=\(visible) 確定=\(actual) 入力=\(expected)"
    }),
    ("打ったキーを全部おぼえている", { characters in
        var converter = converter(for: characters)
        let actual = converter.flush().typed
        return actual == String(characters) ? nil : "記録=\(actual.debugDescription) 入力=\(String(characters).debugDescription)"
    }),
    ("BackSpaceは末尾の1文字だけ消す", { characters in
        var converter = converter(for: characters)
        let before = converter.markedText
        let keptAlphabet = converter.keepsAlphabet
        converter.backspace()
        if keptAlphabet && !converter.keepsAlphabet { return nil }
        return sameScalars(converter.markedText, String(before.dropLast())) ? nil : "\(before) -> \(converter.markedText)"
    }),
    ("英字の入力をやめるBackSpaceも文字数は1つ減る", { characters in
        var converter = converter(for: characters)
        let before = converter.markedText
        if before.isEmpty { return nil }
        converter.backspace()
        return converter.markedText.count == before.count - 1 ? nil : "\(before) -> \(converter.markedText)"
    }),
    ("見えている文字数だけ消すと空になる", { characters in
        var converter = converter(for: characters)
        for _ in 0..<converter.markedText.count { converter.backspace() }
        return converter.markedText.isEmpty ? nil : converter.markedText
    }),
    ("確定は表示と同じ（末尾のnだけ「ん」）", { characters in
        var converter = converter(for: characters)
        let before = converter.markedText
        var expected = before
        // 英字入力中のnは確定済みの文字として保持される。
        if !converter.keepsAlphabet, let suffix = ["ny", "n"].first(where: { before.hasSuffix($0) }) {
            expected = String(before.dropLast(suffix.count)) + "ん" + suffix.dropFirst()
        }
        let actual = converter.flush().text
        return sameScalars(actual, expected) ? nil : "\(before) -> \(actual) 期待=\(expected)"
    }),
    ("1文字打って消すと前の表示に戻る", { characters in
        guard let last = characters.last else { return nil }
        var converter = converter(for: Array(characters.dropLast()))
        let before = converter.markedText
        converter.append(last)
        let after = converter.markedText
        if after.count != before.count + 1 || !after.hasPrefix(before) { return nil }
        converter.backspace()
        return sameScalars(converter.markedText, before) ? nil : "\(before) -> \(converter.markedText)"
    }),
]
