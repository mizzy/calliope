import Foundation
import Testing
@testable import CalliopeCore

struct SegmentSessionTests {
    @Test
    func transformPrependsFiveRowsOnlyToFocusedSegmentAndKeepsOriginalCandidates() throws {
        var session = try selecting(input: "kyouha", segments: [
            ConversionSegment(reading: "きょう", candidates: ["今日", "きょう"]),
            ConversionSegment(reading: "は", candidates: ["葉", "ハ"]),
        ])
        _ = session.handle(.down)
        let prefix = session.candidateSelection
        #expect(prefix?.transformRowCount == 0)
        _ = session.handle(.right(shift: false))
        let originalCandidates = try #require(session.candidateSelection?.candidates)
        let result = session.handle(.transform(.katakana))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(session.markedText == "きょうハ")
        #expect(session.candidateSelection?.candidates == ["は", "ハ", "ﾊ", "ｈａ", "ha"] + originalCandidates)
        #expect(session.candidateSelection?.transformRowCount == 5)
        #expect(session.candidateSelection?.index == 1)
        #expect(session.focusedSegmentRange == NSRange(location: 3, length: 1))
        _ = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(session.markedText == "きょうha")
        #expect(session.candidateSelection?.index == 4)
        #expect(session.focusedSegmentRange == NSRange(location: 3, length: 2))
        _ = session.handle(.space(shift: false))
        #expect(session.candidateSelection?.index == 5)
        #expect(session.markedText == "きょう葉")
        let update = session.selectCandidate(at: 2, generation: session.candidateGeneration)
        #expect(update != nil)
        #expect(update?.commit == nil)
        #expect(session.markedText == "きょうﾊ")
        _ = session.handle(.left(shift: false))
        #expect(session.candidateSelection == prefix)
        #expect(session.candidateSelection?.transformRowCount == 0)
        #expect(session.handle(.enter).update.commit == "きょうﾊ")
    }

    @Test(arguments: [ScriptTransform.halfWidthAlphanumeric, .fullWidthAlphanumeric])
    func firstTransformUsesTypedCaseEvenWhenOriginalCandidateMatches(transform: ScriptTransform) throws {
        let expected = transform == .halfWidthAlphanumeric ? "kyouha" : "ｋｙｏｕｈａ"
        var session = try selecting(input: "kyouha", segments: [ConversionSegment(reading: "きょうは", candidates: [expected])])
        let originalCandidates = try #require(session.candidateSelection?.candidates)
        _ = session.handle(.transform(transform))
        #expect(session.markedText == expected)
        #expect(session.candidateSelection?.index == ScriptTransform.allCases.firstIndex(of: transform))
        #expect(session.candidateSelection?.candidates.count == 5 + originalCandidates.count)
        _ = session.selectCandidate(at: 5, generation: session.candidateGeneration)
        _ = session.handle(.transform(transform))
        #expect(session.markedText == expected)
        #expect(session.candidateSelection?.index == ScriptTransform.allCases.firstIndex(of: transform))
    }

    @Test
    func alphanumericTransformCyclesSameRowAndPreservesOriginalCandidates() throws {
        var session = try selecting(input: "kyouha", segments: [
            ConversionSegment(reading: "きょうは", candidates: ["今日は", "今日派"]),
        ])
        let originalCandidates = try #require(session.candidateSelection?.candidates)
        for expected in ["kyouha", "KYOUHA", "Kyouha"] {
            let result = session.handle(.transform(.halfWidthAlphanumeric))
            #expect(result.handled)
            #expect(result.effect == nil)
            #expect(session.markedText == expected)
            #expect(session.candidateSelection?.index == 4)
            #expect(session.candidateSelection?.transformRowCount == 5)
            #expect(session.candidateSelection?.candidates == ["きょうは", "キョウハ", "ｷｮｳﾊ", "ｋｙｏｕｈａ", expected] + originalCandidates)
        }
    }

    @Test
    func transformedConvertedSegmentStillRequestsResize() throws {
        var session = try selecting(input: "kyouha", segments: [
            ConversionSegment(reading: "きょうは", candidates: ["今日は"]),
        ])
        _ = session.handle(.transform(.katakana))
        let selection = try #require(session.candidateSelection)
        #expect(selection.candidates.count > selection.transformRowCount)
        let result = session.handle(.left(shift: true))
        let request = try request(result)
        #expect(request.reading == "きょうは")
        #expect(request.segmentation == .resegmentTail([3]))
        #expect(result.handled)
        #expect(session.stateKind == "resizing")
        #expect(session.markedText == "キョウハ")
        #expect(session.candidateSelection == selection)
    }

    @Test
    func resizeDropsFocusedTransformRowsAndPreservesTransformedPrefix() throws {
        var session = try selecting()
        _ = session.handle(.transform(.katakana))
        let prefix = session.candidateSelection
        #expect(prefix?.transformRowCount == 5)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.transform(.katakana))
        let request = try request(session.handle(.right(shift: true)))
        _ = session.receiveConversion(id: request.id, result: .success(resizedResult))
        #expect(session.markedText == "カナ家そ羅")
        #expect(session.candidateSelection?.candidates == ["家そ", "いえそ"])
        #expect(session.candidateSelection?.transformRowCount == 0)
        #expect(session.candidateSelection?.index == 0)
        _ = session.handle(.left(shift: false))
        #expect(session.candidateSelection == prefix)
    }

    @Test
    func transformUsesReverseRomajiWhenSegmentSplitsChunk() throws {
        var session = try selecting(input: "kyou", segments: [
            ConversionSegment(reading: "き", candidates: ["木"]),
            ConversionSegment(reading: "ょう", candidates: ["ょう"]),
        ])
        _ = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(session.markedText == "kiょう")
        _ = session.handle(.right(shift: false))
        _ = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(session.markedText == "kixyou")
        #expect(session.focusedSegmentRange == NSRange(location: 2, length: 4))
    }

    @Test(arguments: [false, true])
    func transformWhileWaitingDoesNotChangeRequestOrSelection(isResizing: Bool) throws {
        var session: InputSession
        let id: Int
        if isResizing {
            (session, id) = try resizing()
        } else {
            session = InputSession(correctsTypos: { false })
            type("kyouha", into: &session)
            id = try request(session.handle(.space(shift: false))).id
        }
        let before = session.markedText
        let selection = session.candidateSelection
        let generation = session.candidateGeneration
        let range = session.focusedSegmentRange
        expectNoChange(session.handle(.transform(.katakana)))
        #expect(session.stateKind == (isResizing ? "resizing" : "converting"))
        #expect(session.markedText == before)
        #expect(session.candidateSelection == selection)
        #expect(session.candidateGeneration == generation)
        #expect(session.focusedSegmentRange == range)
        #expect(session.receiveConversion(id: id, result: .failure(.timeout)) != nil)
    }

    @Test
    func firstConversionFocusesFirstSegmentAndNormalizesEachCandidateList() throws {
        var session = InputSession(correctsTypos: { false })
        type("kanaiesora", into: &session)
        let request = try request(session.handle(.space(shift: false)))
        #expect(request.reading == "かないえそら")
        #expect(request.segmentation == .automatic)
        #expect(session.focusedSegmentRange == nil)
        let update = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "かな", candidates: ["", "仮名", "仮名", "加奈"]),
            ConversionSegment(reading: "いえ", candidates: ["家", "", "家", "いえ"]),
            ConversionSegment(reading: "そら", candidates: ["空", "空"]),
        ])))
        #expect(update?.commit == nil)
        #expect(update?.refreshMarkedText == true)
        #expect(session.markedText == "仮名家空")
        #expect(session.candidateSelection?.candidates == ["仮名", "加奈", "かな"])
        #expect(session.focusedSegmentRange == NSRange(location: 0, length: 2))
        _ = session.handle(.right(shift: false))
        #expect(session.candidateSelection?.candidates == ["家", "いえ"])
        _ = session.handle(.right(shift: false))
        #expect(session.candidateSelection?.candidates == ["空", "そら"])
    }

    @Test
    func focusMovesWithoutWrappingAndCandidatesCycleIndependently() throws {
        var session = try selecting()
        expectNoChange(session.handle(.left(shift: false)))
        _ = session.handle(.down)
        #expect(session.markedText == "加奈家空")
        let moved = session.handle(.right(shift: false))
        #expect(moved.handled)
        #expect(moved.update.refreshMarkedText)
        #expect(moved.effect == nil)
        #expect(session.candidateSelection?.index == 0)
        for (key, expected) in [(Key.up, "加奈いえ空"), (.space(shift: false), "加奈家空"), (.down, "加奈屋空")] {
            _ = session.handle(key)
            #expect(session.markedText == expected)
        }
        _ = session.handle(.left(shift: false))
        #expect(session.candidateSelection?.index == 1)
        _ = session.handle(.right(shift: false))
        #expect(session.candidateSelection?.index == 1)
        _ = session.handle(.right(shift: false))
        expectNoChange(session.handle(.right(shift: false)))
        #expect(session.handle(.enter).update.commit == "加奈屋空")
    }

    @Test
    func mouseChangesOnlyFocusedCandidateAndKeepsSelectionOpen() throws {
        var session = try selecting()
        _ = session.handle(.right(shift: false))
        let update = session.selectCandidate(at: 1, generation: session.candidateGeneration)
        #expect(update?.commit == nil)
        #expect(update?.refreshMarkedText == true)
        #expect(session.markedText == "仮名屋空")
        #expect(session.candidateSelection?.index == 1)
        #expect(session.selectCandidate(at: -1, generation: session.candidateGeneration) == nil)
        #expect(session.selectCandidate(at: 3, generation: session.candidateGeneration) == nil)
        #expect(session.handle(.enter).update.commit == "仮名屋空")
    }

    @Test(arguments: [false, true])
    func delayedClickCannotSelectAdjacentSegmentWithIdenticalCandidates(returnsToOriginal: Bool) throws {
        let segment = ConversionSegment(reading: "あ", candidates: ["亜", "阿"])
        var session = try selecting(input: "aa", segments: [segment, segment])
        let selection = session.candidateSelection
        let generation = session.candidateGeneration
        let clickedIndex = 1
        _ = session.handle(.right(shift: false))
        if returnsToOriginal { _ = session.handle(.left(shift: false)) }
        #expect(session.candidateSelection == selection)
        #expect(session.selectCandidate(at: clickedIndex, generation: generation) == nil)
        #expect(session.markedText == "亜亜")
        let update = session.selectCandidate(at: clickedIndex, generation: session.candidateGeneration)
        #expect(update != nil)
        #expect(update?.commit == nil)
        #expect(session.markedText == (returnsToOriginal ? "阿亜" : "亜阿"))
    }

    @Test
    func delayedClickIsRejectedAfterCandidateCycleReturnsToSameSelection() throws {
        var session = try selecting()
        let selection = try #require(session.candidateSelection)
        let generation = session.candidateGeneration
        for _ in selection.candidates { _ = session.handle(.down) }
        #expect(session.candidateSelection == selection)
        #expect(session.selectCandidate(at: 1, generation: generation) == nil)
        #expect(session.markedText == "仮名家空")
        #expect(session.selectCandidate(at: 1, generation: session.candidateGeneration) != nil)
        #expect(session.markedText == "加奈家空")
    }

    @Test(arguments: [Key.left(shift: true), .right(shift: true)])
    func delayedClicksAreRejectedDuringAndAfterResize(key: Key) throws {
        let candidates = ["亜", "阿", "あ", "ああ", "あああ"]
        var session = try selecting(input: "aaa", segments: [
            ConversionSegment(reading: "ああ", candidates: candidates),
            ConversionSegment(reading: "あ", candidates: candidates),
        ])
        let selection = session.candidateSelection
        let generation = session.candidateGeneration
        let request = try request(session.handle(key))
        let pendingGeneration = session.candidateGeneration
        #expect(pendingGeneration != generation)
        #expect(session.selectCandidate(at: 1, generation: generation) == nil)
        #expect(session.selectCandidate(at: 1, generation: pendingGeneration) == nil)
        let readings = key == .left(shift: true) ? ["あ", "ああ"] : ["あああ"]
        let conversion = ConversionResult(segments: readings.map { ConversionSegment(reading: $0, candidates: candidates) })
        #expect(session.receiveConversion(id: request.id, result: .success(conversion)) != nil)
        #expect(session.candidateSelection == selection)
        #expect(session.candidateGeneration != pendingGeneration)
        #expect(session.selectCandidate(at: 1, generation: generation) == nil)
        #expect(session.selectCandidate(at: 1, generation: pendingGeneration) == nil)
        #expect(session.selectCandidate(at: 1, generation: session.candidateGeneration) != nil)
        #expect(session.markedText == (key == .left(shift: true) ? "阿亜" : "阿"))
    }

    @Test(arguments: [false, true])
    func delayedClicksStayInvalidAfterResizeFailureRestoresIdenticalSelection(malformedResponse: Bool) throws {
        var session = try selecting()
        let selection = session.candidateSelection
        let generation = session.candidateGeneration
        let request = try request(session.handle(.left(shift: true)))
        let pendingGeneration = session.candidateGeneration
        let response: Result<ConversionResult, ServerError> = malformedResponse
            ? .success(ConversionResult(segments: [])) : .failure(.timeout)
        #expect(session.receiveConversion(id: request.id, result: response) != nil)
        #expect(session.candidateSelection == selection)
        #expect(session.markedText == "仮名家空")
        #expect(session.selectCandidate(at: 1, generation: generation) == nil)
        #expect(session.selectCandidate(at: 1, generation: pendingGeneration) == nil)
        #expect(session.selectCandidate(at: 1, generation: session.candidateGeneration) != nil)
    }

    @Test
    func delayedClickCannotSelectIdenticalConversionAfterCancellation() throws {
        let segment = ConversionSegment(reading: "あ", candidates: ["亜", "阿"])
        var session = try selecting(input: "aa", segments: [segment, segment])
        let generation = session.candidateGeneration
        _ = session.handle(.escape)
        let request = try request(session.handle(.space(shift: false)))
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [segment, segment])))
        #expect(session.selectCandidate(at: 1, generation: generation) == nil)
        #expect(session.markedText == "亜亜")
        #expect(session.selectCandidate(at: 1, generation: session.candidateGeneration) != nil)
    }

    @Test
    func candidateGenerationCannotBeUsedForAnotherSession() throws {
        var first = try selecting()
        var second = try selecting()
        let generation = first.candidateGeneration
        #expect(second.selectCandidate(at: 1, generation: generation) == nil)
        #expect(second.markedText == "仮名家空")
        #expect(first.selectCandidate(at: 1, generation: generation) != nil)
    }

    @Test(arguments: [Key.left(shift: false), .left(shift: true)])
    func unchangedSegmentKeepsPendingClickValid(key: Key) throws {
        let segment = ConversionSegment(reading: "あ", candidates: ["亜", "阿"])
        var session = try selecting(input: "aa", segments: [segment, segment])
        let generation = session.candidateGeneration
        expectNoChange(session.handle(key))
        #expect(session.selectCandidate(at: 1, generation: generation) != nil)
        #expect(session.markedText == "阿亜")
    }

    @Test
    func focusRangeUsesDisplayedUTF16LengthsAndRefreshesIdenticalTextOnFocusMove() throws {
        var session = try selecting(segments: [
            ConversionSegment(reading: "かな", candidates: ["𠮷👩‍💻", "A"]),
            ConversionSegment(reading: "いえ", candidates: ["😀", "長い家"]),
            ConversionSegment(reading: "そら", candidates: ["😀"]),
        ])
        #expect(session.focusedSegmentRange == NSRange(location: 0, length: 7))
        #expect(session.handle(.right(shift: false)).update.refreshMarkedText)
        #expect(session.focusedSegmentRange == NSRange(location: 7, length: 2))
        #expect(session.handle(.right(shift: false)).update.refreshMarkedText)
        #expect(session.focusedSegmentRange == NSRange(location: 9, length: 2))
        _ = session.handle(.left(shift: false))
        _ = session.selectCandidate(at: 1, generation: session.candidateGeneration)
        #expect(session.focusedSegmentRange == NSRange(location: 7, length: 3))
        _ = session.handle(.left(shift: false))
        _ = session.selectCandidate(at: 1, generation: session.candidateGeneration)
        _ = session.handle(.right(shift: false))
        #expect(session.focusedSegmentRange == NSRange(location: 1, length: 3))
        _ = session.handle(.escape)
        #expect(session.focusedSegmentRange == nil)
    }

    @Test
    func emojiCandidatesUseUTF16RangesAndSurviveTransformAndCommit() throws {
        let zwjEmoji = "👁️‍🗨️"
        var session = try selecting(input: "sushiwo", segments: [
            ConversionSegment(reading: "すし", candidates: ["寿司", "すし", "🍣", zwjEmoji]),
            ConversionSegment(reading: "を", candidates: ["を"]),
        ])

        // 単独の絵文字も文節の範囲と移動先をUTF-16単位で数える。
        #expect(session.selectCandidate(at: 2, generation: session.candidateGeneration) != nil)
        #expect(session.focusedSegmentRange == NSRange(location: 0, length: 2))
        #expect(session.markedText == "🍣を")
        _ = session.handle(.right(shift: false))
        #expect(session.focusedSegmentRange?.location == 2)

        // ZWJとFE0Fを含む絵文字でも表示文字列のUTF-16長を使う。
        _ = session.handle(.left(shift: false))
        #expect(session.selectCandidate(at: 3, generation: session.candidateGeneration) != nil)
        #expect(session.focusedSegmentRange == NSRange(location: 0, length: zwjEmoji.utf16.count))
        #expect(session.markedText == zwjEmoji + "を")
        _ = session.handle(.right(shift: false))
        #expect(session.focusedSegmentRange?.location == zwjEmoji.utf16.count)

        // 文字種変換の5行の後ろに絵文字候補を残し、選び直して確定できる。
        _ = session.handle(.left(shift: false))
        _ = session.handle(.transform(.katakana))
        #expect(session.candidateSelection?.transformRowCount == 5)
        #expect(session.markedText == "スシを")
        let candidates = try #require(session.candidateSelection?.candidates)
        #expect(candidates.dropFirst(5).contains("🍣"))
        #expect(candidates.dropFirst(5).contains(zwjEmoji))
        let emojiIndex = try #require(candidates.dropFirst(5).firstIndex(of: "🍣"))
        #expect(session.selectCandidate(at: emojiIndex, generation: session.candidateGeneration) != nil)
        #expect(session.handle(.enter).update.commit == "🍣を")
    }

    @Test(arguments: [Key.escape, .backspace])
    func selectingCancellationRestoresEntireEditableReading(key: Key) throws {
        var session = try selecting()
        _ = session.handle(.down)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "加奈屋空")

        let result = session.handle(key)
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == "かないえそら")
        #expect(session.candidateSelection == nil)
        #expect(session.focusedSegmentRange == nil)

        _ = session.handle(.backspace)
        #expect(session.markedText == "かないえそ")
    }

    @Test(arguments: [Key.character("k"), .space(shift: true), .other])
    func selectingContinuesOrCommitsAllDisplayedSegments(key: Key) throws {
        var session = try selecting()
        _ = session.handle(.down)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "加奈屋空")

        let result = session.handle(key)
        #expect(result.handled == (key != .other))
        #expect(result.effect == nil)
        let expectedCommit: String? = key == .character("k") ? nil
            : (key == .space(shift: true) ? "加奈屋空\u{3000}" : "加奈屋空")
        #expect(result.update.commit == expectedCommit)
        #expect(result.update.refreshMarkedText)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == (key == .character("k") ? "加奈屋空k" : ""))
        #expect(session.candidateSelection == nil)
        #expect(session.focusedSegmentRange == nil)
    }

    @Test
    func malformedInitialSegmentsRestoreReadingAndAllowRetry() throws {
        for segments: [ConversionSegment] in [
            [],
            [ConversionSegment(reading: "", candidates: ["空"])],
            [ConversionSegment(reading: "か", candidates: ["蚊"])],
            [ConversionSegment(reading: "かな", candidates: ["仮名"]), ConversionSegment(reading: "", candidates: ["空"])],
            [ConversionSegment(reading: "かな", candidates: ["", ""])],
        ] {
            var session = InputSession(correctsTypos: { false })
            type("kana", into: &session)
            let first = try request(session.handle(.space(shift: false)))
            #expect(session.receiveConversion(id: first.id, result: .success(ConversionResult(segments: segments))) != nil)
            #expect(session.stateKind == "composing")
            #expect(session.markedText == "かな")
            #expect(session.candidateSelection == nil)
            #expect(session.focusedSegmentRange == nil)
            #expect(try request(session.handle(.space(shift: false))).id != first.id)
        }
    }

    @Test(arguments: [
        (0, Key.right(shift: true), [3]), (0, .left(shift: true), [1]),
        (1, .right(shift: true), [2, 5]), (1, .left(shift: true), [2, 3]),
        (2, .left(shift: true), [2, 4, 5]),
    ])
    func resizeRequestsExactPrefixAndFocusWithAutomaticTail(focus: Int, key: Key, boundaries: [Int]) throws {
        var session = try selecting()
        for _ in 0..<focus { _ = session.handle(.right(shift: false)) }
        let range = session.focusedSegmentRange
        let result = session.handle(key)
        let request = try request(result)
        #expect(request.reading == "かないえそら")
        #expect(request.segmentation == .resegmentTail(boundaries))
        #expect(session.stateKind == "resizing")
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.markedText == "仮名家空")
        #expect(session.focusedSegmentRange == range)
        #expect(session.candidateSelection != nil)
    }

    @Test(arguments: [
        (Key.left(shift: true), Segmentation.resegmentTail([2, 3]), ["かな", "い", "😀そ"]),
        (.right(shift: true), .exact([2]), ["かな", "い😀そ"]),
    ])
    func resizeResponseMustMatchRequestedFocusedLength(key: Key, segmentation: Segmentation, readings: [String]) throws {
        for matchesRequest in [true, false] {
            var session = try selecting(input: "kanai😀so", segments: [
                ConversionSegment(reading: "かな", candidates: ["仮名"]),
                ConversionSegment(reading: "い😀", candidates: ["家"]),
                ConversionSegment(reading: "そ", candidates: ["祖"]),
            ])
            _ = session.handle(.right(shift: false))
            let request = try request(session.handle(key))
            #expect(request.segmentation == segmentation)
            let responseReadings = matchesRequest ? readings : ["かな", "い😀", "そ"]
            let response = ConversionResult(segments: responseReadings.map {
                ConversionSegment(reading: $0, candidates: ["新" + $0])
            })
            #expect(session.receiveConversion(id: request.id, result: .success(response)) != nil)
            #expect(session.stateKind == "selecting")
            if matchesRequest {
                #expect(session.markedText == "仮名" + readings.dropFirst().map { "新" + $0 }.joined())
                #expect(session.candidateSelection?.candidates == ["新" + readings[1], readings[1]])
            } else {
                #expect(session.markedText == "仮名家祖")
                #expect(session.candidateSelection?.candidates == ["家", "い😀"])
            }
        }
    }

    @Test(arguments: [false, true])
    func resizeReachingEndOmitsFinalBoundaryAndDisablesTailSegmentation(hasPrefix: Bool) throws {
        var segments = [ConversionSegment(reading: "いえ", candidates: ["家"]), ConversionSegment(reading: "そ", candidates: ["祖"])]
        if hasPrefix { segments.insert(ConversionSegment(reading: "かな", candidates: ["仮名"]), at: 0) }
        var session = try selecting(input: hasPrefix ? "kanaieso" : "ieso", segments: segments)
        if hasPrefix { _ = session.handle(.right(shift: false)) }
        let request = try request(session.handle(.right(shift: true)))
        #expect(request.segmentation == .exact(hasPrefix ? [2] : []))
        #expect(session.stateKind == "resizing")
        let response = (hasPrefix ? [ConversionSegment(reading: "かな", candidates: ["別候補"])] : [])
            + [ConversionSegment(reading: "いえそ", candidates: ["家祖"])]
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: response)))
        #expect(session.markedText == (hasPrefix ? "仮名家祖" : "家祖"))
        #expect(session.candidateSelection?.candidates == ["家祖", "いえそ"])
        expectNoChange(session.handle(.right(shift: false)))
        expectNoChange(session.handle(.right(shift: true)))
    }

    @Test
    func growingToSingleSegmentEncodesEmptyExactBoundaries() throws {
        var session = try selecting(input: "ai", segments: [
            ConversionSegment(reading: "あ", candidates: ["亜"]),
            ConversionSegment(reading: "い", candidates: ["伊"]),
        ])
        let request = try request(session.handle(.right(shift: true)))
        #expect(request.segmentation == .exact([]))
        let data = try JSONEncoder().encode(ConversionParams(
            reading: request.reading, limit: 10, segmentation: request.segmentation, context: request.context
        ))
        let params = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(params["reading"] as? String == "あい")
        #expect(params["boundaries"] as? [Int] == [])
        #expect(params["resegment_tail"] as? Bool == false)
        #expect(session.markedText == "亜伊")
    }

    @Test
    func impossibleResizesDoNotIssueRequests() throws {
        var session = try selecting(input: "ai", segments: [
            ConversionSegment(reading: "あ", candidates: ["亜"]), ConversionSegment(reading: "い", candidates: ["伊"]),
        ])
        expectNoChange(session.handle(.left(shift: true)))
        _ = session.handle(.right(shift: false))
        expectNoChange(session.handle(.left(shift: true)))
        expectNoChange(session.handle(.right(shift: true)))
        #expect(session.markedText == "亜伊")
    }

    @Test
    func singleSegmentCanShrinkAndBoundariesCountUnicodeScalars() throws {
        var session = try selecting(input: "a😀i", segments: [ConversionSegment(reading: "あ😀い", candidates: ["全体"])])
        let request = try request(session.handle(.left(shift: true)))
        #expect(request.segmentation == .resegmentTail([2]))
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "あ😀", candidates: ["亜😀"]), ConversionSegment(reading: "い", candidates: ["伊"]),
        ])))
        #expect(session.markedText == "亜😀伊")
        #expect(session.focusedSegmentRange == NSRange(location: 0, length: 3))
    }

    @Test
    func resizePreservesChosenPrefixAndReplacesFocusAndTail() throws {
        var session = try selecting()
        _ = session.handle(.down)
        let prefix = session.candidateSelection
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        let request = try request(session.handle(.right(shift: true)))
        #expect(session.markedText == "加奈屋空")
        #expect(session.receiveConversion(id: request.id + 1, result: .failure(.timeout)) == nil)
        let update = session.receiveConversion(id: request.id, result: .success(resizedResult))
        #expect(update?.refreshMarkedText == true)
        #expect(session.markedText == "加奈家そ羅")
        #expect(session.candidateSelection?.candidates == ["家そ", "いえそ"])
        #expect(session.candidateSelection?.index == 0)
        #expect(session.focusedSegmentRange == NSRange(location: 2, length: 2))
        _ = session.handle(.left(shift: false))
        #expect(session.candidateSelection == prefix)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.right(shift: false))
        #expect(session.candidateSelection?.candidates == ["羅", "ら"])
        #expect(session.handle(.enter).update.commit == "加奈家そ羅")
        #expect(session.receiveConversion(id: request.id, result: .success(resizedResult)) == nil)
    }

    @Test(arguments: [Key.space(shift: false), .up, .down, .left(shift: false), .right(shift: false), .left(shift: true), .right(shift: true)])
    func pendingResizeIgnoresNavigationAndMouseWhileKeepingDisplay(key: Key) throws {
        var (session, id) = try resizing()
        let candidates = session.candidateSelection
        let range = session.focusedSegmentRange
        expectNoChange(session.handle(key))
        #expect(session.markedText == "加奈屋空")
        #expect(session.candidateSelection == candidates)
        #expect(session.focusedSegmentRange == range)
        #expect(session.selectCandidate(at: 0, generation: session.candidateGeneration) == nil)
        _ = session.receiveConversion(id: id, result: .success(resizedResult))
        #expect(session.markedText == "加奈家そ羅")
    }

    @Test(arguments: [Key.enter, .escape, .backspace, .character("k"), .space(shift: true), .other])
    func pendingResizeUsesDisplayedTextOrRestoresReadingAndIgnoresLateResponse(key: Key) throws {
        var (session, id) = try resizing()
        let result = session.handle(key)
        switch key {
        case .escape, .backspace:
            #expect(result.update.commit == nil)
            #expect(session.markedText == "かないえそら")
        case .character:
            #expect(result.update.commit == nil)
            #expect(session.markedText == "加奈屋空k")
        case .space:
            #expect(result.update.commit == "加奈屋空\u{3000}")
            #expect(session.markedText.isEmpty)
        default:
            #expect(result.update.commit == "加奈屋空")
            #expect(session.markedText.isEmpty)
        }
        #expect(result.handled == (key != .other))
        #expect(session.focusedSegmentRange == nil)
        #expect(session.receiveConversion(id: id, result: .success(resizedResult)) == nil)
        #expect(session.receiveConversion(id: id, result: .failure(.timeout)) == nil)
    }

    @Test(arguments: [ServerError.timeout, .disconnected, .invalidResponse, .remote(code: -32000, message: "failed")])
    func resizeFailureRestoresCompletePreviousSelection(error: ServerError) throws {
        var (session, id) = try resizing()
        let candidates = session.candidateSelection
        let range = session.focusedSegmentRange
        let update = session.receiveConversion(id: id, result: .failure(error))
        #expect(update?.commit == nil)
        #expect(update?.refreshMarkedText == false)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "加奈屋空")
        #expect(session.candidateSelection == candidates)
        #expect(session.focusedSegmentRange == range)
        _ = session.handle(.left(shift: false))
        #expect(session.candidateSelection?.index == 1)
        #expect(try request(session.handle(.right(shift: true))).id != id)
    }

    @Test
    func malformedResizeResponsesRestoreSelectionIncludingMismatchedPrefixOrFocusLength() throws {
        for segments: [ConversionSegment] in [
            [],
            [ConversionSegment(reading: "別の読み", candidates: ["違う"])],
            [ConversionSegment(reading: "かないえそら", candidates: ["全文"])],
            [ConversionSegment(reading: "か", candidates: ["蚊"]), ConversionSegment(reading: "ないえ", candidates: ["内絵"]), ConversionSegment(reading: "そら", candidates: ["空"])],
            [ConversionSegment(reading: "かな", candidates: ["別候補"]), ConversionSegment(reading: "いえ", candidates: ["家"]), ConversionSegment(reading: "そら", candidates: ["空"])],
            [ConversionSegment(reading: "かな", candidates: ["別候補"]), ConversionSegment(reading: "いえそ", candidates: [""]), ConversionSegment(reading: "ら", candidates: ["羅"])],
        ] {
            var (session, id) = try resizing()
            let candidates = session.candidateSelection
            _ = session.receiveConversion(id: id, result: .success(ConversionResult(segments: segments)))
            #expect(session.stateKind == "selecting")
            #expect(session.markedText == "加奈屋空")
            #expect(session.candidateSelection == candidates)
            #expect(session.focusedSegmentRange == NSRange(location: 2, length: 1))
        }
    }

    private var resizedResult: ConversionResult {
        ConversionResult(segments: [
            ConversionSegment(reading: "かな", candidates: ["別候補"]),
            ConversionSegment(reading: "いえそ", candidates: ["家そ", "", "家そ"]),
            ConversionSegment(reading: "ら", candidates: ["羅"]),
        ])
    }

    private func selecting(input: String = "kanaiesora", segments: [ConversionSegment]? = nil) throws -> InputSession {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let request = try request(session.handle(.space(shift: false)))
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: segments ?? [
            ConversionSegment(reading: "かな", candidates: ["仮名", "加奈"]),
            ConversionSegment(reading: "いえ", candidates: ["家", "屋"]),
            ConversionSegment(reading: "そら", candidates: ["空"]),
        ])))
        try #require(session.candidateSelection != nil)
        return session
    }

    private func resizing() throws -> (InputSession, Int) {
        var session = try selecting()
        _ = session.handle(.down)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        let request = try request(session.handle(.right(shift: true)))
        return (session, request.id)
    }

    private func request(_ result: KeyResult) throws -> (id: Int, reading: String, segmentation: Segmentation, context: String) {
        let effect = try #require(result.effect)
        switch effect {
        case .requestConversion(let id, let reading, let segmentation, let context, _):
            return (id, reading, segmentation, context)
        }
    }

    private func expectNoChange(_ result: KeyResult) {
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
    }

    private func type(_ input: String, into session: inout InputSession) {
        input.forEach { _ = session.handle(.character($0)) }
    }
}
