import Foundation
import Testing
@testable import CalliopeCore

struct SegmentSessionTests {
    @Test
    func firstConversionFocusesFirstSegmentAndNormalizesEachCandidateList() throws {
        var session = InputSession()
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
        let update = session.selectCandidate(at: 1)
        #expect(update?.commit == nil)
        #expect(update?.refreshMarkedText == true)
        #expect(session.markedText == "仮名屋空")
        #expect(session.candidateSelection?.index == 1)
        #expect(session.selectCandidate(at: -1) == nil)
        #expect(session.selectCandidate(at: 3) == nil)
        #expect(session.handle(.enter).update.commit == "仮名屋空")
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
        _ = session.selectCandidate(at: 1)
        #expect(session.focusedSegmentRange == NSRange(location: 7, length: 3))
        _ = session.handle(.left(shift: false))
        _ = session.selectCandidate(at: 1)
        _ = session.handle(.right(shift: false))
        #expect(session.focusedSegmentRange == NSRange(location: 1, length: 3))
        _ = session.handle(.escape)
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
            var session = InputSession()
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
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.markedText == "仮名家空")
        #expect(session.focusedSegmentRange == range)
        #expect(session.candidateSelection != nil)
    }

    @Test(arguments: [false, true])
    func resizeReachingEndOmitsFinalBoundaryAndDisablesTailSegmentation(hasPrefix: Bool) throws {
        var segments = [ConversionSegment(reading: "いえ", candidates: ["家"]), ConversionSegment(reading: "そ", candidates: ["祖"])]
        if hasPrefix { segments.insert(ConversionSegment(reading: "かな", candidates: ["仮名"]), at: 0) }
        var session = try selecting(input: hasPrefix ? "kanaieso" : "ieso", segments: segments)
        if hasPrefix { _ = session.handle(.right(shift: false)) }
        let request = try request(session.handle(.right(shift: true)))
        #expect(request.segmentation == .exact(hasPrefix ? [2] : []))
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
            reading: request.reading, limit: 10, segmentation: request.segmentation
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
        #expect(session.selectCandidate(at: 0) == nil)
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
            #expect(result.update.commit == "加奈屋空")
            #expect(session.markedText == "k")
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
        var session = InputSession()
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

    private func request(_ result: KeyResult) throws -> (id: Int, reading: String, segmentation: Segmentation) {
        let effect = try #require(result.effect)
        switch effect {
        case .requestConversion(let id, let reading, let segmentation):
            return (id, reading, segmentation)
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
