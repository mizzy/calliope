import Foundation
import Testing
@testable import CalliopeCore

struct ContinuationLearningTests {
    @Test(arguments: [false, true], [false, true])
    func learnsChangedChunksInOrderOnlyAfterTheWholeCommit(changeSecond: Bool, focusCommit: Bool) throws {
        let messages = ContinuationMessages()
        let composition = composition(messages: messages)
        let client = ContinuationClient()
        try select("hasi", reading: "はし", candidates: ["橋", "箸"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        try select("kana", reading: "かな", candidates: ["仮名", "加奈"], composition: composition, client: client)
        if changeSecond { _ = composition.handle(.down, client: client) }
        #expect(messages.learned.isEmpty)
        #expect(client.commits.isEmpty)
        if focusCommit {
            composition.commitComposition(client: client)
        } else {
            _ = composition.handle(.enter, client: client)
        }
        #expect(client.commits == [changeSecond ? "箸加奈" : "箸仮名"])
        #expect(messages.learned.map(\.reading) == (changeSecond ? ["はし", "かな"] : ["はし"]))
        #expect(messages.learned.map { $0.segments.map(\.surface) } == (changeSecond ? [["箸"], ["加奈"]] : [["箸"]]))
        #expect(messages.learned.allSatisfy { $0.segments.allSatisfy(\.changed) })
        #expect(composition.markedText.isEmpty)
        _ = composition.handle(.enter, client: client)
        #expect(messages.learned.count == (changeSecond ? 2 : 1))
    }

    @Test(arguments: [false, true])
    func eachChunkRemembersWhetherItsConversionBeganSecurely(firstSecure: Bool) throws {
        var secure = firstSecure
        let messages = ContinuationMessages()
        let composition = composition(messages: messages, secure: { secure })
        let client = ContinuationClient()
        try select("hasi", reading: "はし", candidates: ["橋", "箸"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        type("kana", into: composition, client: client)
        secure = !firstSecure
        try convert(reading: "かな", candidates: ["仮名", "加奈"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        type("a", into: composition, client: client)
        secure = false
        #expect(messages.learned.isEmpty)
        _ = composition.handle(.enter, client: client)
        #expect(client.commits == ["箸加奈あ"])
        #expect(messages.learned.map(\.reading) == [firstSecure ? "かな" : "はし"])
    }

    @Test(arguments: [false, true])
    func poppingPreservesLearningHistoryAndSecureInput(secureStart: Bool) throws {
        var secure = secureStart
        let messages = ContinuationMessages()
        let composition = composition(messages: messages, secure: { secure })
        let client = ContinuationClient()
        try select("hasi", reading: "はし", candidates: ["橋", "箸"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        type("a", into: composition, client: client)
        secure = false
        _ = composition.handle(.escape, client: client)
        _ = composition.handle(.escape, client: client)
        #expect(composition.stateKind == "selecting")
        #expect(composition.candidateSelection?.index == 1)
        #expect(messages.learned.isEmpty)
        _ = composition.handle(.enter, client: client)
        #expect(messages.learned.map(\.reading) == (secureStart ? [] : ["はし"]))
    }

    @Test
    func secureInputAtCommitSuppressesEveryChunk() throws {
        var secure = false
        let messages = ContinuationMessages()
        let composition = composition(messages: messages, secure: { secure })
        let client = ContinuationClient()
        for _ in 0..<2 {
            try select("hasi", reading: "はし", candidates: ["橋", "箸"], composition: composition, client: client)
            _ = composition.handle(.down, client: client)
        }
        #expect(messages.learned.isEmpty)
        secure = true
        _ = composition.handle(.enter, client: client)
        #expect(client.commits == ["箸箸"])
        #expect(messages.learned.isEmpty)
    }

    @Test(arguments: ["reading", "emoji", "transform"])
    func ineligibleStackedChunksDoNotSuppressOtherLearning(kind: String) throws {
        let messages = ContinuationMessages()
        let composition = composition(messages: messages)
        let client = ContinuationClient()
        type("hasi", into: composition, client: client)
        let prefix: String
        if kind == "transform" {
            _ = composition.handle(.transform(.katakana), client: client)
            prefix = "ハシ"
        } else {
            let id = try requestID(composition.handle(.space(shift: false), client: client))
            if kind == "emoji" {
                _ = composition.receiveConversion(id: id, result: .success(ConversionResult(segments: [
                    ConversionSegment(reading: "はし", candidates: ["橋", "🥢"], emoji: ["🥢"]),
                ])), client: client)
                _ = composition.handle(.down, client: client)
                prefix = "🥢"
            } else {
                prefix = "はし"
            }
        }
        try select("kana", reading: "かな", candidates: ["仮名", "加奈"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        #expect(messages.learned.isEmpty)
        _ = composition.handle(.enter, client: client)
        #expect(client.commits == [prefix + "加奈"])
        #expect(messages.learned.map(\.reading) == ["かな"])
    }

    @Test
    func forgetTargetsOnlyTheActiveConversionAndUsesStackedContext() throws {
        let messages = ContinuationMessages()
        let composition = composition(messages: messages)
        let client = ContinuationClient()
        try select("hasi", reading: "はし", candidates: ["橋", "箸"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        try select("kana", reading: "かな", candidates: ["仮名", "加奈"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        let result = composition.handle(.forget, client: client)
        #expect(result.update.commit == nil)
        #expect(messages.learned.isEmpty)
        #expect(messages.forgotten == [ForgetParams(reading: "かな", segmentReading: "かな", surface: "加奈")])
        guard case .requestConversion(let id, let reading, _, let context, _) = try #require(result.effect) else { return }
        #expect(reading == "かな")
        #expect(context == "箸")
        #expect(composition.markedText == "箸かな")
        _ = composition.receiveConversion(id: id, result: .failure(.timeout), client: client)
        _ = composition.handle(.enter, client: client)
        #expect(client.commits == ["箸かな"])
        #expect(messages.learned.map(\.reading) == ["はし"])
    }

    @Test(arguments: ["key", "conversion", "candidate"])
    func applicationCommitDiscardsEveryChunkWithoutLearning(entry: String) throws {
        let messages = ContinuationMessages()
        let composition = composition(messages: messages)
        let client = ContinuationClient()
        try select("hasi", reading: "はし", candidates: ["橋", "箸"], composition: composition, client: client)
        _ = composition.handle(.down, client: client)
        type("kana", into: composition, client: client)
        var id: Int?
        if entry != "key" {
            id = try requestID(composition.handle(.space(shift: false), client: client))
            if entry == "candidate" {
                _ = composition.receiveConversion(id: try #require(id), result: .success(ConversionResult(segments: [
                    ConversionSegment(reading: "かな", candidates: ["仮名", "加奈"]),
                ])), client: client)
            }
        }
        #expect(client.commits.isEmpty)
        #expect(messages.learned.isEmpty)
        client.markedTextState = .absent
        switch entry {
        case "conversion":
            #expect(composition.receiveConversion(id: try #require(id), result: .failure(.timeout), client: client) == nil)
        case "candidate":
            #expect(composition.selectCandidate(at: 1, generation: composition.candidateGeneration, client: client) == nil)
        default:
            #expect(composition.handle(.enter, client: client).update.commit == nil)
        }
        #expect(messages.losses.count == 1)
        #expect(messages.learned.isEmpty)
        #expect(client.commits.isEmpty)
        #expect(composition.markedText.isEmpty)
        #expect(!composition.handle(.backspace, client: client).handled)
        type("a", into: composition, client: client)
        #expect(composition.handle(.enter, client: client).update.commit == "あ")
        #expect(messages.learned.isEmpty)
    }

    private func composition(messages: ContinuationMessages, secure: @escaping () -> Bool = { false }) -> ClientComposition {
        ClientComposition(correctsTypos: { false }, learnsConversions: { true }, isSecureInput: secure,
            onLearn: { messages.learned.append($0) }, onForget: { messages.forgotten.append($0) },
            onCompositionLost: { messages.losses.append("\($0):\($1)") })
    }

    private func select(
        _ input: String, reading: String, candidates: [String], composition: ClientComposition, client: ContinuationClient
    ) throws {
        type(input, into: composition, client: client)
        try convert(reading: reading, candidates: candidates, composition: composition, client: client)
    }

    private func convert(reading: String, candidates: [String], composition: ClientComposition, client: ContinuationClient) throws {
        let id = try requestID(composition.handle(.space(shift: false), client: client))
        #expect(composition.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: reading, candidates: candidates),
        ])), client: client) != nil)
    }

    private func requestID(_ result: KeyResult) throws -> Int {
        guard case .requestConversion(let id, _, _, _, _) = try #require(result.effect) else {
            throw ContinuationLearningError.missingConversion
        }
        return id
    }

    private func type(_ input: String, into composition: ClientComposition, client: ContinuationClient) {
        input.forEach { _ = composition.handle(.character($0), client: client) }
    }
}

private enum ContinuationLearningError: Error { case missingConversion }

private final class ContinuationMessages {
    var learned: [LearnParams] = []
    var forgotten: [ForgetParams] = []
    var losses: [String] = []
}

private final class ContinuationClient: CompositionClient {
    var markedTextState: MarkedTextState = .absent
    var commits: [String] = []
    func insertText(_ text: String) { commits.append(text); markedTextState = .absent }
    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?) {
        markedTextState = text.isEmpty ? .absent : .present(NSRange(location: 0, length: text.utf16.count))
    }
}
