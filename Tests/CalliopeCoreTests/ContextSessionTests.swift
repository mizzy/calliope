import Foundation
import Testing
@testable import CalliopeCore

struct ContextSessionTests {
    @Test
    func consecutiveCommitsAreJoinedAndRequestsKeepTheirContext() throws {
        var session = InputSession(correctsTypos: { false })
        try commit("前の文。", into: &session)
        try commit("次の文。", into: &session)
        #expect(session.context == "前の文。次の文。")
        type("kana", into: &session)
        let effect = try #require(session.handle(.space(shift: false)).effect)
        #expect(effect == .requestConversion(id: 3, reading: "かな", segmentation: .automatic, context: "前の文。次の文。"))
        _ = session.handle(.other)
        #expect(session.context.isEmpty)
        #expect(effect == .requestConversion(id: 3, reading: "かな", segmentation: .automatic, context: "前の文。次の文。"))
    }

    @Test(arguments: [39, 40, 41])
    func contextKeepsFortyWholeCharacters(length: Int) throws {
        var session = InputSession(correctsTypos: { false })
        let characters = ["👨‍👩‍👧‍👦", "か\u{3099}", "🇯🇵"]
        let text = (0..<length).map { characters[$0 % characters.count] }.joined()
        try commit(text, into: &session)
        #expect(session.context.count == min(length, 40))
        #expect(session.context.unicodeScalars.elementsEqual(String(text.suffix(40)).unicodeScalars))
        try commit("終", into: &session)
        #expect(session.context.unicodeScalars.elementsEqual(String((text + "終").suffix(40)).unicodeScalars))
    }

    @Test(arguments: [Key.enter, .left(shift: false), .right(shift: false), .up, .down, .backspace, .other, .space(shift: false)])
    func passingKeysToTheAppClearsContext(key: Key) throws {
        var session = InputSession(correctsTypos: { false })
        try commit("文脈", into: &session)
        #expect(!session.handle(key).handled)
        #expect(session.context.isEmpty)
    }

    @Test(arguments: [Key.other, .left(shift: false), .right(shift: false), .up, .down])
    func commitAndPassingTheKeyClearsBothOldAndNewContext(key: Key) throws {
        var session = InputSession(correctsTypos: { false })
        try commit("前", into: &session)
        type("ato", into: &session)
        let result = session.handle(key)
        #expect(result.update.commit == "あと")
        #expect(!result.handled)
        #expect(session.context.isEmpty)
    }

    @Test
    func handledEnterKeepsContextAndIdleEnterClearsIt() throws {
        var session = InputSession(correctsTypos: { false })
        type("mae", into: &session)
        #expect(session.handle(.enter).handled)
        #expect(session.context == "まえ")
        #expect(!session.handle(.enter).handled)
        #expect(session.context.isEmpty)
    }

    @Test
    func continuedTypingPreservesContextUntilFullWidthSpaceCommitsEverything() throws {
        var session = InputSession(correctsTypos: { false })
        try commit("前", into: &session)
        type("a", into: &session)
        let request = try #require(session.handle(.space(shift: false)).effect)
        guard case .requestConversion(let id, _, _, _, _) = request else { return }
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "あ", candidates: ["亜"]),
        ])))
        #expect(session.handle(.character("i")).update.commit == nil)
        #expect(session.context == "前")
        #expect(session.handle(.space(shift: true)).update.commit == "亜い　")
        #expect(session.context == "前亜い　")
    }

    @Test(arguments: [false, true])
    func discardingOrExternallyCommittingClearsContext(hasComposition: Bool) throws {
        for discard in [false, true] {
            var session = InputSession(correctsTypos: { false })
            try commit("前", into: &session)
            if hasComposition { type("ato", into: &session) }
            if discard { session.discardComposition() } else { _ = session.commitComposition() }
            #expect(session.context.isEmpty)
            #expect(session.markedText.isEmpty)
        }
    }

    @Test
    func resizeRequestsIncludeContextWithoutChangingTheWaitingState() throws {
        var session = InputSession(correctsTypos: { false })
        try commit("前", into: &session)
        type("kana", into: &session)
        let effect = try #require(session.handle(.space(shift: false)).effect)
        guard case .requestConversion(let id, _, _, let context, _) = effect else { return }
        #expect(context == "前")
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "かな", candidates: ["仮名"]),
        ])))
        #expect(session.handle(.left(shift: true)).effect == .requestConversion(id: 3, reading: "かな", segmentation: .resegmentTail([1]), context: "前"))
        #expect(session.stateKind == "resizing")
        #expect(session.markedText == "仮名")
    }

    @Test
    func jsonIncludesTheExactContext() throws {
        let context = "文脈😀か\u{3099}\n\""
        for segmentation in [Segmentation.automatic, .exact([1]), .resegmentTail([1])] {
            let data = try JSONRPCCodec.encodeRequest(id: 1, method: "convert", params: ConversionParams(
                reading: "かな", limit: 10, segmentation: segmentation, context: context
            ))
            let request = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
            let params = try #require(request["params"] as? [String: Any])
            #expect((params["context"] as? String)?.unicodeScalars.elementsEqual(context.unicodeScalars) == true)
        }
    }

    private func commit(_ text: String, into session: inout InputSession) throws {
        type("a", into: &session)
        let effect = try #require(session.handle(.space(shift: false)).effect)
        guard case .requestConversion(let id, _, _, _, _) = effect else { return }
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "あ", candidates: [text]),
        ])))
        #expect(session.handle(.enter).update.commit == text)
    }

    private func type(_ text: String, into session: inout InputSession) {
        for character in text { _ = session.handle(.character(character)) }
    }
}
