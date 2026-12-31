import Foundation
import Testing
@testable import CalliopeCore

struct LearningSessionTests {
    @Test(arguments: [Key.enter, .other, .space(shift: true)])
    func learnsOnlyWhenAChangedSelectionIsCommitted(key: Key) throws {
        var session = try selecting()
        _ = session.handle(.down)
        let result = session.handle(key)
        let learning = try #require(result.update.learning.first)
        #expect(learning.reading == "はしをかう")
        #expect(learning.segments.map(\.reading) == ["はしを", "かう"])
        #expect(learning.segments.map(\.surface) == ["箸を", "買う"])
        #expect(learning.segments.map(\.changed) == [true, false])
        #expect(session.handle(.enter).update.learning.isEmpty)
        var unchanged = try selecting()
        #expect(unchanged.handle(key).update.learning.isEmpty)
    }

    @Test
    func returningToFirstCandidateAndCancellingDoNotLearn() throws {
        var session = try selecting()
        _ = session.handle(.down)
        _ = session.handle(.up)
        #expect(session.handle(.enter).update.learning.isEmpty)
        session = try selecting()
        _ = session.handle(.down)
        #expect(session.handle(.escape).update.learning.isEmpty)
        #expect(session.handle(.enter).update.learning.isEmpty)
    }

    @Test(arguments: [false, true], [false, true])
    func learningRequiresPreferenceAndNonSecureInput(enabled: Bool, secure: Bool) throws {
        var session = try selecting(enabled: { enabled }, secure: { secure })
        _ = session.handle(.down)
        #expect((!session.handle(.enter).update.learning.isEmpty) == (enabled && !secure))
    }

    @Test
    func readsPreferenceAndSecureInputAtCommit() throws {
        var enabled = true
        var secure = false
        var session = try selecting(enabled: { enabled }, secure: { secure })
        _ = session.handle(.down)
        secure = true
        #expect(session.handle(.enter).update.learning.isEmpty)
        secure = false
        session = try selecting(enabled: { enabled }, secure: { secure })
        _ = session.handle(.down)
        enabled = false
        #expect(session.handle(.enter).update.learning.isEmpty)
    }

    @Test(arguments: [false, true])
    func secureConversionDoesNotLearnAfterSecurityEnds(resize: Bool) throws {
        var secure = true
        var reads = 0
        var session = try selecting(secure: { reads += 1; return secure })
        #expect(reads == 1)
        _ = session.handle(.down)
        if resize {
            guard case .requestConversion(let id, _, _, _, _) = try #require(session.handle(.left(shift: true)).effect) else { return }
            _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
                ConversionSegment(reading: "はし", candidates: ["箸"]),
                ConversionSegment(reading: "をかう", candidates: ["を買う"]),
            ])))
        }
        secure = false
        #expect(session.handle(.enter).update.learning.isEmpty)
        type("hasiwokau", into: &session)
        guard case .requestConversion(let next, _, _, _, _) = try #require(session.handle(.space(shift: false)).effect) else { return }
        _ = session.receiveConversion(id: next, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はしを", candidates: ["橋を", "箸を"]),
            ConversionSegment(reading: "かう", candidates: ["買う"]),
        ])))
        _ = session.handle(.down)
        #expect(!session.handle(.enter).update.learning.isEmpty)
    }

    @Test(arguments: ScriptTransform.allCases)
    func enteringScriptSelectionChecksSecureInput(transform: ScriptTransform) {
        var reads = 0
        var session = InputSession(correctsTypos: { false }, learnsConversions: { true }, isSecureInput: { reads += 1; return true })
        type("hasi", into: &session)
        #expect(reads == 0)
        _ = session.handle(.transform(transform))
        #expect(reads == 1)
        #expect(session.handle(.enter).update.learning.isEmpty)
    }

    @Test
    func anySelectedEmojiOrTransformSuppressesTheEntireConversion() throws {
        var session = try selecting()
        _ = session.handle(.down)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        #expect(session.candidateSelection?.selectedCandidate == "🛒")
        #expect(session.handle(.enter).update.learning.isEmpty)
        for transform in ScriptTransform.allCases {
            session = try selecting()
            _ = session.handle(.down)
            _ = session.handle(.right(shift: false))
            _ = session.handle(.transform(transform))
            #expect(session.handle(.enter).update.learning.isEmpty)
        }
        session = try selecting()
        _ = session.handle(.transform(.katakana))
        let original = try #require(session.candidateSelection).transformRowCount
        _ = session.selectCandidate(at: original, generation: session.candidateGeneration)
        #expect(session.handle(.enter).update.learning.isEmpty)
    }

    @Test
    func resizingLearnsWholeConversionWithoutMarkingFirstCandidatesAsChanged() throws {
        var session = try selecting()
        let effect = try #require(session.handle(.left(shift: true)).effect)
        guard case .requestConversion(let id, _, _, _, _) = effect else { return }
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はし", candidates: ["箸"]),
            ConversionSegment(reading: "をかう", candidates: ["を買う"]),
        ])))
        let learning = try #require(session.handle(.enter).update.learning.first)
        #expect(learning.segments.map(\.reading) == ["はし", "をかう"])
        #expect(learning.segments.map(\.changed) == [false, false])
    }

    @Test
    func joiningSegmentsAndCommittingTheRestoredFirstCandidateKeepsItsSurface() throws {
        var session = InputSession(correctsTypos: { false }, learnsConversions: { true })
        type("hasi", into: &session)
        guard case .requestConversion(let first, _, _, _, _) = try #require(session.handle(.space(shift: false)).effect) else { return }
        _ = session.receiveConversion(id: first, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "は", candidates: ["は"]),
            ConversionSegment(reading: "し", candidates: ["し"]),
        ])))
        guard case .requestConversion(let resized, let reading, let segmentation, _, _) = try #require(session.handle(.right(shift: true)).effect) else { return }
        #expect(reading == "はし")
        #expect(segmentation == .exact([]))
        _ = session.receiveConversion(id: resized, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はし", candidates: ["箸", "はし"]),
        ])))
        let update = session.handle(.enter).update
        #expect(update.commit == "箸")
        #expect(update.learning.count == 1)
        let learning = try #require(update.learning.first)
        #expect(learning.reading == "はし")
        #expect(learning.segments.map(\.reading) == ["はし"])
        #expect(learning.segments.map(\.surface) == ["箸"])
        #expect(learning.segments.map(\.changed) == [false])
    }

    @Test
    func correctedConversionLearnsTheCorrectedReading() throws {
        var session = InputSession(correctsTypos: { true }, learnsConversions: { true })
        type("onegiashimasu", into: &session)
        let effect = try #require(session.handle(.space(shift: false)).effect)
        guard case .requestConversion(let id, _, _, _, _) = effect else { return }
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "おねがいします", candidates: ["お願いします", "御願いします"]),
        ], correctedReading: "おねがいします")))
        _ = session.handle(.down)
        #expect(session.handle(.enter).update.learning.first?.reading == "おねがいします")
    }

    @Test(arguments: [false, true])
    func controlDeleteForgetsFocusedCandidateAndRestartsAutomaticConversion(enabled: Bool) throws {
        var session = try selecting(enabled: { enabled })
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        let key = Key(keyCode: 51, characters: "\u{8}", charactersIgnoringModifiers: "\u{7f}", shift: false, control: true, commandOrOption: false)
        let result = session.handle(key)
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(result.update.learning.isEmpty)
        let forget = try #require(result.update.forget)
        #expect(forget.reading == "はしをかう")
        #expect(forget.segmentReading == "かう")
        #expect(forget.surface == "🛒")
        guard case .requestConversion(_, let reading, let segmentation, _, _) = try #require(result.effect) else { return }
        #expect(reading == "はしをかう")
        #expect(segmentation == .automatic)
        #expect(session.markedText == "はしをかう")
        #expect(session.candidateSelection == nil)
        let waiting = session.handle(key)
        #expect(waiting.handled)
        #expect(waiting.update.commit == nil)
        #expect(waiting.update.forget == nil)
        #expect(waiting.effect == nil)
        #expect(session.markedText == "はしをかう")
    }

    @Test
    func controlDeleteRetriesTypoCorrectionWithoutRejectingIt() throws {
        var session = InputSession(correctsTypos: { true }, learnsConversions: { true })
        type("onegiashimasu", into: &session)
        guard case .requestConversion(let firstID, let original, _, _, let alternatives) = try #require(session.handle(.space(shift: false)).effect) else { return }
        let conversion = ConversionResult(segments: [ConversionSegment(reading: "おねがいします", candidates: ["お願いします"])], correctedReading: "おねがいします")
        _ = session.receiveConversion(id: firstID, result: .success(conversion))
        let result = session.handle(.forget)
        #expect(result.update.forget?.reading == "おねがいします")
        guard case .requestConversion(let nextID, let reading, let segmentation, _, let retriedAlternatives) = try #require(result.effect) else { return }
        #expect(reading == original)
        #expect(segmentation == .automatic)
        #expect(retriedAlternatives == alternatives)
        #expect(retriedAlternatives?.swaps.contains("おねがいします") == true)
        _ = session.receiveConversion(id: nextID, result: .success(conversion))
        #expect(session.markedText == "お願いします")
    }

    @Test(arguments: ScriptTransform.allCases)
    func controlDeleteRestoresKeptAlphabetWithoutForgettingOrAddingSpace(transform: ScriptTransform) {
        var session = InputSession(correctsTypos: { true }, learnsConversions: { true })
        type("ABC", into: &session)
        _ = session.handle(.transform(transform))
        let result = session.handle(.forget)
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.forget == nil)
        #expect(result.update.learning.isEmpty)
        #expect(result.update.commit == nil)
        #expect(session.markedText == "ABC")
        #expect(session.stateKind == "composing")
    }

    @Test
    func controlDeleteDuringResizeLeavesThePendingResponseUsable() throws {
        var session = try selecting()
        let generation = session.candidateGeneration
        guard case .requestConversion(let id, _, _, _, _) = try #require(session.handle(.left(shift: true)).effect) else { return }
        let waitingGeneration = session.candidateGeneration
        let result = session.handle(.forget)
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(result.update.forget == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.stateKind == "resizing")
        #expect(session.candidateGeneration == waitingGeneration)
        #expect(waitingGeneration != generation)
        #expect(session.receiveConversion(id: id, result: .failure(.timeout)) != nil)
        #expect(session.stateKind == "selecting")
    }

    @Test
    func controlDeleteWhileComposingKeepsTheUnknownControlKeyBehavior() {
        var session = InputSession(correctsTypos: { false }, learnsConversions: { true })
        type("hasi", into: &session)
        let result = session.handle(.forget)
        #expect(!result.handled)
        #expect(result.update.commit == "はし")
        #expect(result.update.learning.isEmpty)
        #expect(result.update.forget == nil)
        #expect(result.effect == nil)
        #expect(session.markedText.isEmpty)
    }

    @Test
    func resizingBackToInitialBoundariesDoesNotLearnFirstCandidates() throws {
        var session = try selecting()
        guard case .requestConversion(let smaller, _, _, _, _) = try #require(session.handle(.left(shift: true)).effect) else { return }
        _ = session.receiveConversion(id: smaller, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はし", candidates: ["橋"]),
            ConversionSegment(reading: "をかう", candidates: ["を買う"]),
        ])))
        guard case .requestConversion(let original, _, _, _, _) = try #require(session.handle(.right(shift: true)).effect) else { return }
        _ = session.receiveConversion(id: original, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はしを", candidates: ["橋を"]),
            ConversionSegment(reading: "かう", candidates: ["買う"]),
        ])))
        #expect(session.handle(.enter).update.learning.isEmpty)
    }

    @Test(arguments: [false, true])
    func resizedConversionComparesTheFinalSurfacesWithTheInitialSelection(selectInitial: Bool) throws {
        var session = try selecting()
        guard case .requestConversion(let smaller, _, _, _, _) = try #require(session.handle(.left(shift: true)).effect) else { return }
        _ = session.receiveConversion(id: smaller, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はし", candidates: ["橋"]),
            ConversionSegment(reading: "をかう", candidates: ["を買う"]),
        ])))
        guard case .requestConversion(let original, _, _, _, _) = try #require(session.handle(.right(shift: true)).effect) else { return }
        _ = session.receiveConversion(id: original, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はしを", candidates: ["箸を", "橋を"]),
            ConversionSegment(reading: "かう", candidates: ["買う"]),
        ])))
        if selectInitial { _ = session.selectCandidate(at: 1, generation: session.candidateGeneration) }
        let learning = session.handle(.enter).update.learning
        if selectInitial {
            #expect(learning.isEmpty)
        } else {
            let learned = try #require(learning.first)
            #expect(learned.segments.map(\.reading) == ["はしを", "かう"])
            #expect(learned.segments.map(\.surface) == ["箸を", "買う"])
            #expect(learned.segments.map(\.changed) == [false, false])
        }
    }

    @Test(arguments: [false, true])
    func commitsDisplayedSelectionWhileResizingOrAfterResizeFailure(fail: Bool) throws {
        var session = try selecting()
        _ = session.handle(.down)
        guard case .requestConversion(let id, _, _, _, _) = try #require(session.handle(.left(shift: true)).effect) else { return }
        if fail { _ = session.receiveConversion(id: id, result: .failure(.timeout)) }
        let update = session.handle(.enter).update
        #expect(update.commit == "箸を買う")
        let learning = try #require(update.learning.first)
        #expect(learning.segments.map(\.reading) == ["はしを", "かう"])
        #expect(learning.segments.map(\.surface) == ["箸を", "買う"])
        #expect(learning.segments.map(\.changed) == [true, false])
        #expect(session.receiveConversion(id: id, result: .failure(.timeout)) == nil)
    }

    @Test
    func resizingTailPreservesChangedPrefix() throws {
        var session = try selecting()
        _ = session.handle(.down)
        _ = session.handle(.right(shift: false))
        guard case .requestConversion(let id, _, _, _, _) = try #require(session.handle(.left(shift: true)).effect) else { return }
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はしを", candidates: ["橋を", "箸を"]),
            ConversionSegment(reading: "か", candidates: ["飼"]),
            ConversionSegment(reading: "う", candidates: ["う"]),
        ])))
        let learning = try #require(session.handle(.enter).update.learning.first)
        #expect(learning.segments.map(\.surface) == ["箸を", "飼", "う"])
        #expect(learning.segments.map(\.changed) == [true, false, false])
    }

    @Test(arguments: [Key.enter, .forget])
    func applicationCommitDiscardsLearningAndForgetting(key: Key) throws {
        let messages = LearningMessages()
        let composition = composition(messages: messages)
        let client = LearningClient()
        try selectWord(composition, client: client)
        _ = composition.handle(.down, client: client)
        client.markedTextState = .absent
        let result = composition.handle(key, client: client)
        #expect(messages.losses == 1)
        #expect(messages.learned.isEmpty)
        #expect(messages.forgotten.isEmpty)
        #expect(result.effect == nil)
        #expect(composition.markedText.isEmpty)
    }

    @Test
    func clickingCandidateLearnsOnlyAfterEnter() throws {
        let messages = LearningMessages()
        let composition = composition(messages: messages)
        let client = LearningClient()
        try selectWord(composition, client: client)
        #expect(composition.selectCandidate(at: 1, generation: composition.candidateGeneration, client: client) != nil)
        #expect(messages.learned.isEmpty)
        #expect(messages.forgotten.isEmpty)
        _ = composition.handle(.enter, client: client)
        #expect(messages.learned.count == 1)
        #expect(messages.learned[0].segments[0].surface == "箸")
        #expect(messages.learned[0].segments[0].changed == true)
    }

    @Test
    func clientCompositionSendsLearningAfterCommitAndForgetBeforeReconversion() throws {
        var learned: [LearnParams] = []
        var forgotten: [ForgetParams] = []
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { true }, isSecureInput: { false },
            onLearn: { learned.append($0) }, onForget: { forgotten.append($0) })
        let client = LearningClient()
        type("hasi", into: composition, client: client)
        let first = try #require(composition.handle(.space(shift: false), client: client).effect)
        guard case .requestConversion(let id, _, _, _, _) = first else { return }
        _ = composition.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "はし", candidates: ["橋", "箸"])])), client: client)
        _ = composition.handle(.down, client: client)
        #expect(learned.isEmpty)
        composition.commitComposition(client: client)
        #expect(learned.count == 1)
        #expect(client.committed == "箸")
        type("hasi", into: composition, client: client)
        guard case .requestConversion(let next, _, _, _, _) = try #require(composition.handle(.space(shift: false), client: client).effect) else { return }
        _ = composition.receiveConversion(id: next, result: .success(ConversionResult(segments: [ConversionSegment(reading: "はし", candidates: ["橋", "箸"])])), client: client)
        _ = composition.handle(.down, client: client)
        let result = composition.handle(.forget, client: client)
        #expect(forgotten.count == 1)
        #expect(forgotten[0].surface == "箸")
        #expect(result.effect != nil)
        #expect(learned.count == 1)
    }

    @Test
    func learningParametersAndPathHaveTheExpectedWireFormat() throws {
        for enabled in [false, true] {
            let data = try JSONEncoder().encode(ConversionParams(reading: "かな", limit: 10, segmentation: .automatic, context: "", learning: enabled))
            let params = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
            #expect((params["learning"] as? Bool ?? false) == enabled)
        }
        let data = try JSONEncoder().encode(ForgetParams(reading: "はしを", segmentReading: "はし", surface: "箸"))
        let params = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(params["segment_reading"] as? String == "はし")
        #expect(learningPath(homeDirectory: "/Users/test") == "/Users/test/Library/Application Support/Calliope/learning.tsv")
    }

    private func selecting(enabled: @escaping () -> Bool = { true }, secure: @escaping () -> Bool = { false }) throws -> InputSession {
        var session = InputSession(correctsTypos: { false }, learnsConversions: enabled, isSecureInput: secure)
        type("hasiwokau", into: &session)
        guard case .requestConversion(let id, _, _, _, _) = try #require(session.handle(.space(shift: false)).effect) else { throw LearningTestError.missingConversion }
        _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "はしを", candidates: ["橋を", "箸を"]),
            ConversionSegment(reading: "かう", candidates: ["買う", "🛒"], emoji: ["🛒"]),
        ])))
        return session
    }

    private func composition(messages: LearningMessages) -> ClientComposition {
        ClientComposition(correctsTypos: { false }, learnsConversions: { true }, isSecureInput: { false },
            onLearn: { messages.learned.append($0) }, onForget: { messages.forgotten.append($0) },
            onCompositionLost: { _, _ in messages.losses += 1 })
    }

    private func selectWord(_ composition: ClientComposition, client: LearningClient) throws {
        type("hasi", into: composition, client: client)
        guard case .requestConversion(let id, _, _, _, _) = try #require(composition.handle(.space(shift: false), client: client).effect) else { return }
        _ = composition.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "はし", candidates: ["橋", "箸"])])), client: client)
    }

    private func type(_ input: String, into session: inout InputSession) { input.forEach { _ = session.handle(.character($0)) } }
    private func type(_ input: String, into composition: ClientComposition, client: LearningClient) { input.forEach { _ = composition.handle(.character($0), client: client) } }
}

private enum LearningTestError: Error { case missingConversion }
private final class LearningClient: CompositionClient {
    var markedTextState: MarkedTextState = .absent
    var committed = ""
    func insertText(_ text: String) { committed += text; markedTextState = .absent }
    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?) {
        markedTextState = text.isEmpty ? .absent : .present(NSRange(location: 0, length: text.utf16.count))
    }
}

private final class LearningMessages {
    var learned: [LearnParams] = []
    var forgotten: [ForgetParams] = []
    var losses = 0
}
