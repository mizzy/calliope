import Foundation
import Testing
@testable import CalliopeCore

struct TypoSessionTests {
    @Test
    func readsPreferenceOnlyWhenSpaceStartsConversion() throws {
        var enabled = false
        var reads = 0
        var session = InputSession(correctsTypos: { reads += 1; return enabled })
        type("onegiashimasu", into: &session)
        #expect(reads == 0)
        #expect(try self.request(session.handle(.space(shift: false))).alternatives == nil)
        #expect(reads == 1)
        _ = session.handle(.escape)
        enabled = true
        #expect(try self.request(session.handle(.space(shift: false))).alternatives != nil)
        #expect(reads == 2)
        _ = session.handle(.escape)
        _ = session.handle(.transform(.hiragana))
        _ = session.handle(.enter)
        #expect(reads == 2)
    }

    @Test(arguments: [
        ("onegiashimasu", "おねぎあします", "おねがいします"),
        ("urlwookuru", "うrlをおくる", "うろをおくる"),
    ], [Key.backspace, .escape])
    func correctionAlwaysHasNoticeAndCanBeReverted(input: (String, String, String), key: Key) throws {
        var session = InputSession(correctsTypos: { true })
        type(input.0, into: &session)
        #expect(session.markedText == input.1)
        let request = try self.request(session.handle(.space(shift: false)))
        let alternatives = try #require(request.alternatives)
        #expect((alternatives.swaps + alternatives.others).contains(input.2))
        #expect(session.markedText == input.1)
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(
            segments: [ConversionSegment(reading: input.2, candidates: ["変換結果"])], correctedReading: input.2
        )))
        #expect(session.markedText == "変換結果")
        #expect(session.candidateSelection?.correctionDisplayText == "\(input.1) → \(input.2)")
        _ = session.handle(key)
        #expect(session.markedText == input.1)
        #expect(session.candidateSelection == nil)
        let retry = try self.request(session.handle(.space(shift: false)))
        #expect(retry.reading == input.1)
        #expect(retry.alternatives == nil)
        _ = session.receiveConversion(id: retry.id, result: .failure(.timeout))
        #expect(try self.request(session.handle(.space(shift: false))).alternatives == nil)
    }

    @Test(arguments: ["append", "delete", "commit", "discard"])
    func editingOrEndingCompositionAllowsCorrectionAgain(action: String) throws {
        var session = try corrected()
        _ = session.handle(.escape)
        switch action {
        case "append": type("ka", into: &session)
        case "delete": _ = session.handle(.backspace)
        case "commit":
            _ = session.handle(.enter)
            type("onegiashimasu", into: &session)
        default:
            session.discardComposition()
            type("onegiashimasu", into: &session)
        }
        #expect(try self.request(session.handle(.space(shift: false))).alternatives != nil)
    }

    @Test(arguments: ["selecting", "converting", "resizing"])
    func rejectedCorrectionSurvivesStackingAndRestoringCurrentChunk(state: String) throws {
        var session = try corrected()
        _ = session.handle(.escape)
        let retry = try request(session.handle(.space(shift: false)))
        #expect(retry.alternatives == nil)
        if state != "converting" {
            _ = session.receiveConversion(id: retry.id, result: .success(ConversionResult(segments: [
                ConversionSegment(reading: retry.reading, candidates: ["元の読み"]),
            ])))
            if state == "resizing" { _ = session.handle(.left(shift: true)) }
        }
        #expect(session.stateKind == state)
        let before = session.markedText
        let selection = session.candidateSelection
        let appended = session.handle(.character("a"))
        #expect(appended.update.commit == nil)
        #expect(session.markedText == before + "あ")
        _ = session.handle(.backspace)
        _ = session.handle(.backspace)
        #expect(session.markedText == before)
        #expect(session.candidateSelection == selection)
        #expect(session.stateKind == (state == "converting" ? "composing" : "selecting"))
        if state != "converting" { _ = session.handle(.escape) }
        let restored = try request(session.handle(.space(shift: false)))
        #expect(restored.reading == retry.reading)
        #expect(restored.alternatives == nil)
    }

    @Test
    func correctionSurvivesFocusMovementCandidateSelectionAndTransforms() throws {
        var session = try corrected()
        let notice = session.candidateSelection?.correctionDisplayText
        for key in [Key.right(shift: false), .down, .left(shift: false), .up, .transform(.halfWidthAlphanumeric)] {
            #expect(session.handle(key).effect == nil)
            #expect(session.candidateSelection?.correctionDisplayText == notice)
        }
        #expect(session.candidateSelection?.selectedCandidate == "onegai")
        #expect(session.selectCandidate(at: 0, generation: session.candidateGeneration) != nil)
        #expect(session.candidateSelection?.correctionDisplayText == notice)
        _ = session.handle(.backspace)
        #expect(session.markedText == "おねぎあします")
        #expect(try self.request(session.handle(.space(shift: false))).alternatives == nil)
    }

    @Test(arguments: ["pending", "success", "failure", "invalidCorrection"], [Key.backspace, .escape])
    func correctionSurvivesResizeAndRestoresOriginal(outcome: String, key: Key) throws {
        var session = try corrected()
        let notice = session.candidateSelection?.correctionDisplayText
        let resize = try self.request(session.handle(.left(shift: true)))
        #expect(resize.reading == "おねがいします")
        #expect(resize.segmentation == .resegmentTail([3]))
        #expect(resize.alternatives == nil)
        #expect(session.candidateSelection?.correctionDisplayText == notice)
        let result = ConversionResult(segments: [
            ConversionSegment(reading: "おねが", candidates: ["尾根が"]),
            ConversionSegment(reading: "いします", candidates: ["いします"]),
        ], correctedReading: outcome == "invalidCorrection" ? "おねがいします" : nil)
        if outcome == "success" || outcome == "invalidCorrection" {
            _ = session.receiveConversion(id: resize.id, result: .success(result))
            #expect(session.markedText == (outcome == "success" ? "尾根がいします" : "お願いします"))
        } else if outcome == "failure" {
            _ = session.receiveConversion(id: resize.id, result: .failure(.timeout))
            #expect(session.markedText == "お願いします")
        }
        #expect(session.candidateSelection?.correctionDisplayText == notice)
        _ = session.handle(key)
        #expect(session.markedText == "おねぎあします")
        #expect(session.receiveConversion(id: resize.id, result: .success(result)) == nil)
        #expect(try self.request(session.handle(.space(shift: false))).alternatives == nil)
    }

    @Test
    func commitsCorrectedDisplayAndUsesItAsContext() throws {
        var session = try corrected()
        let commit = session.handle(.enter)
        #expect(commit.effect == nil)
        #expect(commit.update.commit == "お願いします")
        #expect(session.candidateSelection == nil)
        type("onegiashimasu", into: &session)
        let next = try self.request(session.handle(.space(shift: false)))
        #expect(next.context == "お願いします")
        #expect(next.alternatives != nil)
    }

    @Test(arguments: [true, false])
    func rejectsCorrectedReadingsThatWereNotSent(enabled: Bool) throws {
        var session = InputSession(correctsTypos: { enabled })
        type("onegiashimasu", into: &session)
        let request = try self.request(session.handle(.space(shift: false)))
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(
            segments: [ConversionSegment(reading: "べつのよみ", candidates: ["別の読み"])], correctedReading: "べつのよみ"
        )))
        #expect(session.markedText == "おねぎあします")
        #expect(session.stateKind == "composing")
        #expect(session.candidateSelection == nil)
    }

    @Test
    func disabledAndEmptyAlternativesPreserveRequestBytes() throws {
        var enabled = false
        var session = InputSession(correctsTypos: { enabled })
        type("onegiashimasu", into: &session)
        let request = try self.request(session.handle(.space(shift: false)))
        #expect(request.alternatives == nil)
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        for alternatives in [request.alternatives, ConversionAlternatives(swaps: [], others: [])] {
            let bytes = try encoder.encode(ConversionParams(
                reading: request.reading, limit: 10, segmentation: request.segmentation,
                context: request.context, alternatives: alternatives
            ))
            #expect(bytes == Data(#"{"context":"","limit":10,"reading":"おねぎあします"}"#.utf8))
        }
        enabled = true
        _ = session.handle(.escape)
        #expect(try self.request(session.handle(.space(shift: false))).alternatives != nil)
    }

    @Test
    func sendsTwoArraysAndDecodesCorrection() throws {
        var session = InputSession(correctsTypos: { true })
        type("onegiashimasu", into: &session)
        let request = try self.request(session.handle(.space(shift: false)))
        let data = try JSONEncoder().encode(ConversionParams(
            reading: request.reading, limit: 10, segmentation: request.segmentation,
            context: request.context, alternatives: request.alternatives
        ))
        let params = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let alternatives = try #require(params["alternatives"] as? [String: [String]])
        #expect(alternatives["swaps"]?.contains("おねがいします") == true)
        #expect(alternatives["others"]?.isEmpty == false)
        let reply = try JSONDecoder().decode(ConversionReply.self, from: Data(#"{"segments":[{"reading":"おねがいします","candidates":["お願いします"],"emoji":[]}],"corrected_reading":"おねがいします"}"#.utf8))
        #expect(reply.result(isDrawableEmoji: { _ in false }).correctedReading == "おねがいします")
    }

    @Test(arguments: ScriptTransform.allCases)
    func directTransformsDoNotRequestCorrection(transform: ScriptTransform) {
        var session = InputSession(correctsTypos: { true })
        type("onegiashimasu", into: &session)
        #expect(session.handle(.transform(transform)).effect == nil)
        #expect(session.candidateSelection?.correctionDisplayText == nil)
    }

    private func corrected() throws -> InputSession {
        var session = InputSession(correctsTypos: { true })
        type("onegiashimasu", into: &session)
        let request = try self.request(session.handle(.space(shift: false)))
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "おねがい", candidates: ["お願い", "おねがい"]),
            ConversionSegment(reading: "します", candidates: ["します", "為ます"]),
        ], correctedReading: "おねがいします")))
        try #require(session.candidateSelection?.correctionDisplayText != nil)
        return session
    }

    private func request(_ result: KeyResult) throws -> (
        id: Int, reading: String, segmentation: Segmentation, context: String, alternatives: ConversionAlternatives?
    ) {
        let effect = try #require(result.effect)
        switch effect {
        case .requestConversion(let id, let reading, let segmentation, let context, let alternatives):
            return (id, reading, segmentation, context, alternatives)
        }
    }

    private func type(_ input: String, into session: inout InputSession) {
        input.forEach { _ = session.handle(.character($0)) }
    }
}
