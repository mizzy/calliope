import Testing
@testable import CalliopeCore

struct ConversionSessionTests {
    @Test(arguments: [("kana", "かな"), ("n", "ん"), ("kan", "かん"), ("ky", "ky"), ("kony", "こんy")])
    func spaceRequestsConversionAndKeepsFlushedReading(input: String, reading: String) throws {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let before = session.markedText
        let result = session.handle(.space(shift: false))
        let request = try conversionRequest(result)
        #expect(request.reading == reading)
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText == (before != reading))
        #expect(session.markedText == reading)
        #expect(session.candidateSelection == nil)
        expectResult(session.handle(.space(shift: false)), handled: true)
        #expect(session.markedText == reading)
    }

    @Test(arguments: [
        (["仮名", "加奈"], ["仮名", "加奈", "かな"]),
        (["かな", "仮名"], ["かな", "仮名"]),
        (["仮名", "かな", "加奈"], ["仮名", "かな", "加奈"]),
        (["", "仮名", "", "加奈", ""], ["仮名", "加奈", "かな"]),
        (["仮名", "仮名", "加奈", "仮名"], ["仮名", "加奈", "かな"]),
        (["かな", "かな", "仮名", "仮名"], ["かな", "仮名"]),
        (["", "かな", "かな", ""], ["かな"]),
        (["", "仮名", "仮名", "", "かな", "加奈", "加奈"], ["仮名", "かな", "加奈"]),
    ])
    func receivesUniqueNonEmptyCandidatesAndAddsKanaOnlyWhenMissing(candidates: [String], expected: [String]) throws {
        var (session, id) = try waiting()
        let result = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "かな", candidates: candidates)])))
        expectUpdate(result, refresh: true)
        let selection = try #require(session.candidateSelection)
        #expect(selection.candidates == expected)
        #expect(selection.index == 0)
        #expect(selection.selectedCandidate == expected[0])
        #expect(session.markedText == expected[0])
    }

    @Test
    func singleKanaCandidateCanBeSelectedWithoutChangingMarkedText() throws {
        var (session, id) = try waiting()
        expectUpdate(session.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "かな", candidates: ["かな"])]))), refresh: true)
        #expect(session.candidateSelection?.candidates == ["かな"])
        for key in [Key.space(shift: false), .up, .down] {
            expectResult(session.handle(key), handled: true)
            #expect(session.candidateSelection?.index == 0)
        }
        expectResult(session.handle(.enter), handled: true, commit: "かな", refresh: true)
        #expect(session.candidateSelection == nil)
    }

    @Test(arguments: [Key.space(shift: false), .down])
    func movesForwardAndWraps(key: Key) throws {
        var (session, _) = try selecting()
        for (index, text) in [(1, "加奈"), (2, "かな"), (0, "仮名")] {
            expectResult(session.handle(key), handled: true, refresh: true)
            #expect(session.candidateSelection?.index == index)
            #expect(session.markedText == text)
        }
    }

    @Test
    func movesBackwardAndWraps() throws {
        var (session, _) = try selecting()
        for (index, text) in [(2, "かな"), (1, "加奈"), (0, "仮名")] {
            expectResult(session.handle(.up), handled: true, refresh: true)
            #expect(session.candidateSelection?.index == index)
            #expect(session.markedText == text)
        }
    }

    @Test(arguments: [false, true])
    func enterCommitsDisplayedText(isSelecting: Bool) throws {
        var (session, id) = try prepared(isSelecting: isSelecting)
        if isSelecting { _ = session.handle(.down) }
        expectResult(session.handle(.enter), handled: true, commit: isSelecting ? "加奈" : "かな",
                     refresh: true)
        #expect(session.markedText.isEmpty)
        #expect(session.candidateSelection == nil)
        expectIgnored(session.receiveConversion(id: id, result: response))
        expectResult(session.handle(.enter), handled: false)
    }

    @Test(arguments: [false, true], [Key.escape, .backspace])
    func cancellationRestoresEditableReading(isSelecting: Bool, key: Key) throws {
        var (session, id) = try prepared(isSelecting: isSelecting)
        expectResult(session.handle(key), handled: true, refresh: isSelecting)
        #expect(session.markedText == "かな")
        #expect(session.candidateSelection == nil)
        expectIgnored(session.receiveConversion(id: id, result: response))
        expectResult(session.handle(.backspace), handled: true, refresh: true)
        #expect(session.markedText == "か")
        type("na", into: &session)
        #expect(session.markedText == "かな")
        expectResult(session.handle(.enter), handled: true, commit: "かな", refresh: true)
    }

    @Test(arguments: [false, true])
    func cancellationDoesNotRestorePendingRomaji(isSelecting: Bool) throws {
        var (session, id) = try waiting(input: "kan")
        if isSelecting {
            _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "かん", candidates: ["缶"])])))
        }
        _ = session.handle(.escape)
        type("a", into: &session)
        #expect(session.markedText == "かんあ")
        #expect(session.handle(.enter).update.commit == "かんあ")
    }

    @Test(arguments: [false, true], [Character("k"), "a", ".", "1"])
    func printableKeepsDisplayedTextAndStartsTheNextReading(isSelecting: Bool, character: Character) throws {
        var (session, id) = try prepared(isSelecting: isSelecting)
        let result = session.handle(.character(character))
        expectResult(result, handled: true, refresh: true)
        let expected: [Character: String] = ["k": "k", "a": "あ", ".": "。", "1": "1"]
        let prefix = isSelecting ? "仮名" : "かな"
        #expect(session.markedText == prefix + expected[character]!)
        #expect(session.candidateSelection == nil)
        expectIgnored(session.receiveConversion(id: id, result: response))
        if character == "k" {
            type("a", into: &session)
            #expect(session.markedText == prefix + "か")
        }
    }

    @Test(arguments: [false, true])
    func printableAppendsEvenWhenTextMatchesPreviousDisplay(isSelecting: Bool) throws {
        var (session, id) = try waiting(input: "a")
        if isSelecting {
            _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "あ", candidates: ["あ"])])))
        }
        expectResult(session.handle(.character("a")), handled: true, refresh: true)
        #expect(session.markedText == "ああ")
    }

    @Test(arguments: [false, true])
    func shiftSpaceCommitsDisplayAndFullWidthSpace(isSelecting: Bool) throws {
        var (session, id) = try prepared(isSelecting: isSelecting)
        expectResult(session.handle(.space(shift: true)), handled: true,
                     commit: (isSelecting ? "仮名" : "かな") + "\u{3000}", refresh: true)
        #expect(session.markedText.isEmpty)
        #expect(session.candidateSelection == nil)
        expectIgnored(session.receiveConversion(id: id, result: response))
    }

    @Test(arguments: [Key.up, .down, .left(shift: false), .right(shift: false), .left(shift: true), .right(shift: true), .other])
    func composingArrowsAndOtherCommitAndPassThrough(key: Key) {
        var session = InputSession(correctsTypos: { false })
        type("kan", into: &session)
        expectResult(session.handle(key), handled: false, commit: "かん", refresh: true)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [Key.up, .down, .space(shift: false), .left(shift: false), .right(shift: false), .left(shift: true), .right(shift: true)])
    func convertingNavigationIsConsumedWithoutEndingRequest(key: Key) throws {
        var (session, id) = try waiting()
        expectResult(session.handle(key), handled: true)
        #expect(session.markedText == "かな")
        #expect(session.candidateSelection == nil)
        expectUpdate(session.receiveConversion(id: id, result: response), refresh: true)
        #expect(session.markedText == "仮名")
    }

    @Test
    func convertingOtherCommitsAndPassesThrough() throws {
        var (session, id) = try waiting()
        expectResult(session.handle(.other), handled: false, commit: "かな", refresh: true)
        #expect(session.markedText.isEmpty)
        expectIgnored(session.receiveConversion(id: id, result: response))
    }

    @Test
    func selectingOtherCommitsAndPassesThrough() throws {
        var (session, _) = try selecting()
        expectResult(session.handle(.other), handled: false, commit: "仮名", refresh: true)
        #expect(session.markedText.isEmpty)
        #expect(session.candidateSelection == nil)
    }

    @Test(arguments: [
        ServerError.remote(code: -32000, message: "Dictionary is not loaded"),
        .timeout, .disconnected, .invalidResponse, .invalidRequest,
    ])
    func failureRestoresReadingThatCanStillBeCommitted(error: ServerError) throws {
        var (session, id) = try waiting(input: "kan")
        expectUpdate(session.receiveConversion(id: id, result: .failure(error)))
        #expect(session.markedText == "かん")
        #expect(session.candidateSelection == nil)
        expectIgnored(session.receiveConversion(id: id, result: response))
        expectResult(session.handle(.enter), handled: true, commit: "かん", refresh: true)
    }

    @Test(arguments: [[String](), [""], ["", ""]])
    func noUsableCandidatesRestoreReadingAndAllowRetry(candidates: [String]) throws {
        var (session, id) = try waiting()
        expectUpdate(session.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "かな", candidates: candidates)]))))
        #expect(session.markedText == "かな")
        #expect(session.candidateSelection == nil)
        let retry = try conversionRequest(session.handle(.space(shift: false)))
        #expect(retry.id != id)
        #expect(retry.reading == "かな")
        _ = session.handle(.escape)
        expectResult(session.handle(.enter), handled: true, commit: "かな", refresh: true)
    }

    @Test
    func mismatchedIDDoesNotEndCurrentRequest() throws {
        var (session, id) = try waiting()
        expectIgnored(session.receiveConversion(id: id + 1, result: response))
        expectIgnored(session.receiveConversion(id: id + 1, result: .failure(.timeout)))
        #expect(session.markedText == "かな")
        expectUpdate(session.receiveConversion(id: id, result: response), refresh: true)
        #expect(session.markedText == "仮名")
    }

    @Test(arguments: [Key.escape, .backspace, .enter, .character("k"), .space(shift: true), .other])
    func oldResultCannotReplaceNewerRequest(key: Key) throws {
        var (session, oldID) = try waiting()
        _ = session.handle(key)
        if session.markedText.isEmpty { type("kana", into: &session) }
        let request = try conversionRequest(session.handle(.space(shift: false)))
        #expect(request.id != oldID)
        expectIgnored(session.receiveConversion(id: oldID, result: response))
        expectIgnored(session.receiveConversion(id: oldID, result: .failure(.disconnected)))
        let prefix = key == .character("k") ? "かな" : ""
        #expect(session.markedText == prefix + request.reading)
        #expect(session.candidateSelection == nil)
        let newResponse = ConversionResult(segments: [ConversionSegment(reading: request.reading, candidates: ["仮名", "加奈"])])
        expectUpdate(session.receiveConversion(id: request.id, result: .success(newResponse)), refresh: true)
        #expect(session.markedText == prefix + "仮名")
    }

    @Test
    func duplicateResultCannotReplaceSelection() throws {
        var (session, id) = try selecting()
        _ = session.handle(.down)
        expectIgnored(session.receiveConversion(id: id, result: .success(ConversionResult(segments: [ConversionSegment(reading: "かな", candidates: ["別候補"])]))))
        expectIgnored(session.receiveConversion(id: id, result: .failure(.timeout)))
        #expect(session.markedText == "加奈")
        #expect(session.candidateSelection?.index == 1)
    }

    @Test(arguments: [false, true])
    func commitCompositionCommitsDisplayAndInvalidatesRequest(isSelecting: Bool) throws {
        var (session, id) = try prepared(isSelecting: isSelecting)
        if isSelecting { _ = session.handle(.down) }
        expectUpdate(session.commitComposition(), commit: isSelecting ? "加奈" : "かな",
                     refresh: true)
        #expect(session.markedText.isEmpty)
        #expect(session.candidateSelection == nil)
        expectIgnored(session.receiveConversion(id: id, result: response))
        expectUpdate(session.commitComposition())
    }

    @Test(arguments: [(0, "仮名"), (1, "加奈"), (2, "かな")])
    func mouseSelectionChangesCandidateWithoutCommitting(index: Int, expected: String) throws {
        var (session, id) = try selecting()
        expectUpdate(session.selectCandidate(at: index, generation: session.candidateGeneration), refresh: index != 0)
        #expect(session.markedText == expected)
        #expect(session.candidateSelection?.index == index)
        expectIgnored(session.receiveConversion(id: id, result: response))
        expectResult(session.handle(.enter), handled: true, commit: expected, refresh: true)
    }

    @Test
    func mouseCanSelectKanaFallback() throws {
        var (session, _) = try selecting()
        expectUpdate(session.selectCandidate(at: 2, generation: session.candidateGeneration), refresh: true)
        #expect(session.markedText == "かな")
        #expect(session.candidateSelection?.index == 2)
    }

    @Test(arguments: [Key.escape, .backspace])
    func cancellingKanaCandidateRemovesFocusedUnderline(key: Key) throws {
        var (session, _) = try selecting()
        _ = session.handle(.up)
        expectResult(session.handle(key), handled: true, refresh: true)
        #expect(session.markedText == "かな")
        #expect(session.candidateSelection == nil)
        _ = try conversionRequest(session.handle(.space(shift: false)))
    }

    @Test
    func retryInstallsCandidateListEvenWhenCandidatesMatchLastConversion() throws {
        var (session, _) = try selecting()
        expectResult(session.handle(.escape), handled: true, refresh: true)
        let request = try conversionRequest(session.handle(.space(shift: false)))
        expectUpdate(session.receiveConversion(id: request.id, result: response), refresh: true)
        #expect(session.candidateSelection?.candidates == ["仮名", "加奈", "かな"])
    }

    @Test(arguments: [-1, 3, Int.max])
    func unknownMouseSelectionIsIgnored(index: Int) throws {
        var (session, _) = try selecting()
        expectIgnored(session.selectCandidate(at: index, generation: session.candidateGeneration))
        #expect(session.markedText == "仮名")
        #expect(session.candidateSelection?.index == 0)
        _ = session.handle(.escape)
        expectIgnored(session.selectCandidate(at: 0, generation: session.candidateGeneration))
        #expect(session.markedText == "かな")
        _ = session.handle(.space(shift: false))
        expectIgnored(session.selectCandidate(at: 0, generation: session.candidateGeneration))
    }

    @Test
    func stateKindFollowsSessionTransitionsWithoutExposingInput() throws {
        var session = InputSession(correctsTypos: { false })
        #expect(session.stateKind == "composing")
        type("kana", into: &session)
        #expect(session.stateKind == "composing")
        let request = try conversionRequest(session.handle(.space(shift: false)))
        #expect(session.stateKind == "converting")
        _ = session.receiveConversion(id: request.id, result: response)
        #expect(session.stateKind == "selecting")
        _ = session.handle(.space(shift: false))
        #expect(session.stateKind == "selecting")
        _ = session.selectCandidate(at: 1, generation: session.candidateGeneration)
        #expect(session.stateKind == "selecting")
        _ = session.handle(.enter)
        #expect(session.stateKind == "composing")
        type("kana", into: &session)
        let retry = try conversionRequest(session.handle(.space(shift: false)))
        #expect(session.stateKind == "converting")
        _ = session.receiveConversion(id: retry.id, result: .failure(.timeout))
        #expect(session.stateKind == "composing")
    }

    private var response: Result<ConversionResult, ServerError> {
        .success(ConversionResult(segments: [ConversionSegment(reading: "かな", candidates: ["仮名", "加奈"])]))
    }

    private func waiting(input: String = "kana") throws -> (InputSession, Int) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let request = try conversionRequest(session.handle(.space(shift: false)))
        return (session, request.id)
    }

    private func selecting() throws -> (InputSession, Int) {
        var (session, id) = try waiting()
        _ = session.receiveConversion(id: id, result: response)
        return (session, id)
    }

    private func prepared(isSelecting: Bool) throws -> (InputSession, Int) {
        try isSelecting ? selecting() : waiting()
    }

    private func conversionRequest(_ result: KeyResult) throws -> (id: Int, reading: String) {
        let effect = try #require(result.effect)
        switch effect {
        case .requestConversion(let id, let reading, _, _, _): return (id, reading)
        }
    }

    private func expectIgnored(_ update: InputUpdate?) {
        #expect(update == nil)
    }

    private func expectUpdate(_ update: InputUpdate?, commit: String? = nil, refresh: Bool = false) {
        guard let update else {
            Issue.record("入力欄の更新が必要")
            return
        }
        #expect(update.commit == commit)
        #expect(update.refreshMarkedText == refresh)
    }

    private func expectResult(_ result: KeyResult, handled: Bool, commit: String? = nil, refresh: Bool = false) {
        #expect(result.handled == handled)
        #expect(result.update.commit == commit)
        #expect(result.update.refreshMarkedText == refresh)
        #expect(result.effect == nil)
    }

    private func type(_ input: String, into session: inout InputSession) {
        input.forEach { _ = session.handle(.character($0)) }
    }
}
