import Foundation
import Testing
@testable import CalliopeCore

struct ContinuationSessionTests {
    @Test
    func typingKeepsTheChosenConversionUncommitted() throws {
        var session = try selecting()
        _ = session.handle(.down)
        let generation = session.candidateGeneration
        let result = session.handle(.character("k"))
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText == "加奈k")
        #expect(session.context.isEmpty)
        #expect(session.candidateSelection == nil)
        #expect(session.focusedSegmentRange == nil)
        #expect(session.selectCandidate(at: 0, generation: generation) == nil)
        type("a", into: &session)
        #expect(session.markedText == "加奈か")
    }

    @Test
    func conversionUsesOnlyTheNewReadingAndOffsetsFocusInUTF16() throws {
        let prefix = "👨‍👩‍👧‍👦か\u{3099}"
        var session = try selecting(candidates: [prefix])
        type("iesora", into: &session)
        let request = try request(session.handle(.space(shift: false)))
        #expect(request.reading == "いえそら")
        #expect(request.context == prefix)
        #expect(session.context.isEmpty)
        #expect(session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "いえ", candidates: ["家", "屋"]),
            ConversionSegment(reading: "そら", candidates: ["空", "宙"]),
        ]))) != nil)
        #expect(session.markedText == prefix + "家空")
        #expect(session.focusedSegmentRange == NSRange(location: prefix.utf16.count, length: 1))
        _ = session.handle(.right(shift: false))
        #expect(session.focusedSegmentRange == NSRange(location: prefix.utf16.count + 1, length: 1))
        #expect(session.candidateSelection?.candidates == ["空", "宙", "そら"])
        #expect(session.selectCandidate(at: 1, generation: session.candidateGeneration) != nil)
        #expect(session.markedText == prefix + "家宙")
        _ = session.handle(.transform(.katakana))
        #expect(session.markedText == prefix + "家ソラ")
        #expect(session.focusedSegmentRange == NSRange(location: prefix.utf16.count + 1, length: 2))
    }

    @Test
    func enterCommitsTheWholeCompositionOnceAndUpdatesContext() throws {
        var session = InputSession(correctsTypos: { false })
        type("mae", into: &session)
        _ = session.handle(.enter)
        type("kana", into: &session)
        try convert(&session, reading: "かな", candidates: ["仮名", "加奈"])
        _ = session.handle(.down)
        type("kan", into: &session)
        #expect(session.context == "まえ")
        let result = session.handle(.enter)
        #expect(result.handled)
        #expect(result.update.commit == "加奈かん")
        #expect(session.markedText.isEmpty)
        #expect(session.context == "まえ加奈かん")
        #expect(session.handle(.enter).update.commit == nil)
    }

    @Test(arguments: [Key.backspace, .escape])
    func removingTheNewReadingThenPoppingRestoresTheSelection(key: Key) throws {
        var session = try selecting()
        _ = session.handle(.down)
        let selection = session.candidateSelection
        let generation = session.candidateGeneration
        type("a", into: &session)
        #expect(session.handle(key).update.commit == nil)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == "加奈")
        #expect(session.candidateSelection == nil)
        #expect(session.handle(key).handled)
        #expect(session.stateKind == "selecting")
        #expect(session.candidateSelection == selection)
        #expect(session.candidateGeneration != generation)
        #expect(session.focusedSegmentRange == NSRange(location: 0, length: 2))
        _ = session.handle(.space(shift: false))
        #expect(session.markedText == "かな")
        #expect(session.candidateSelection?.index == 2)
    }

    @Test
    func poppingRestoresAllSegmentsFocusAndTypedKeys() throws {
        var session = InputSession(correctsTypos: { false })
        type("kanaiesora", into: &session)
        let first = try request(session.handle(.space(shift: false)))
        _ = session.receiveConversion(id: first.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "かな", candidates: ["仮名", "加奈"]),
            ConversionSegment(reading: "いえ", candidates: ["家", "屋"]),
            ConversionSegment(reading: "そら", candidates: ["空"]),
        ])))
        _ = session.handle(.down)
        _ = session.handle(.right(shift: false))
        _ = session.handle(.down)
        let selection = session.candidateSelection
        let range = session.focusedSegmentRange
        type("a", into: &session)
        _ = session.handle(.escape)
        _ = session.handle(.backspace)
        #expect(session.markedText == "加奈屋空")
        #expect(session.candidateSelection == selection)
        #expect(session.focusedSegmentRange == range)
        _ = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(session.markedText == "加奈ie空")
    }

    @Test
    func typingWhileConvertingStacksTheReadingAndIgnoresLateResponses() throws {
        var session = InputSession(correctsTypos: { false })
        type("kan", into: &session)
        let first = try request(session.handle(.space(shift: false)))
        type("a", into: &session)
        #expect(session.markedText == "かんあ")
        #expect(session.receiveConversion(id: first.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "かん", candidates: ["缶"]),
        ]))) == nil)
        let next = try request(session.handle(.space(shift: false)))
        #expect(next.reading == "あ")
        #expect(next.context == "かん")
        #expect(session.receiveConversion(id: first.id, result: .failure(.timeout)) == nil)
        _ = session.receiveConversion(id: next.id, result: .failure(.timeout))
        #expect(session.markedText == "かんあ")
        _ = session.handle(.escape)
        _ = session.handle(.backspace)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == "かん")
        type("a", into: &session)
        #expect(session.markedText == "かんあ")
    }

    @Test
    func typingWhileResizingStacksThePreviousSelection() throws {
        var session = try selecting()
        _ = session.handle(.down)
        let resize = try request(session.handle(.left(shift: true)))
        #expect(session.stateKind == "resizing")
        let result = session.handle(.character("a"))
        #expect(result.update.commit == nil)
        #expect(session.markedText == "加奈あ")
        #expect(session.receiveConversion(id: resize.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "か", candidates: ["蚊"]),
            ConversionSegment(reading: "な", candidates: ["名"]),
        ]))) == nil)
        _ = session.handle(.escape)
        _ = session.handle(.backspace)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "加奈")
        #expect(session.candidateSelection?.index == 1)
    }

    @Test
    func severalChunksCanBePoppedOneAtATime() throws {
        var session = try selecting()
        type("ie", into: &session)
        try convert(&session, reading: "いえ", candidates: ["家", "屋"])
        _ = session.handle(.down)
        type("sora", into: &session)
        _ = session.handle(.space(shift: false))
        type("a", into: &session)
        #expect(session.markedText == "仮名屋そらあ")
        _ = session.handle(.backspace)
        _ = session.handle(.backspace)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == "仮名屋そら")
        _ = session.handle(.escape)
        _ = session.handle(.backspace)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "仮名屋")
        #expect(session.candidateSelection?.index == 1)
        _ = session.handle(.backspace)
        _ = session.handle(.escape)
        _ = session.handle(.backspace)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "仮名")
        #expect(session.candidateSelection?.index == 0)
    }

    @Test(arguments: [Key.space(shift: false), .transform(.katakana)])
    func spaceAndTransformAreConsumedWhenOnlyStackedTextRemains(key: Key) throws {
        var session = try selecting()
        type("a", into: &session)
        _ = session.handle(.escape)
        let generation = session.candidateGeneration
        let result = session.handle(key)
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.markedText == "仮名")
        #expect(session.stateKind == "composing")
        #expect(session.candidateGeneration == generation)
    }

    @Test(arguments: [false, true], [Key.enter, .space(shift: true), .other])
    func endingKeysCommitAllChunksWithOrWithoutAnActiveReading(empty: Bool, key: Key) throws {
        var session = try selecting()
        type("kan", into: &session)
        if empty { _ = session.handle(.escape) }
        let expected = "仮名" + (empty ? "" : "かん") + (key == .space(shift: true) ? "　" : "")
        let result = session.handle(key)
        #expect(result.update.commit == expected)
        #expect(result.handled == (key == .enter || key == .space(shift: true)))
        #expect(session.markedText.isEmpty)
        #expect(session.handle(.backspace).update.commit == nil)
        #expect(!session.handle(.backspace).handled)
    }

    @Test(arguments: [false, true], [
        Key.left(shift: false), .right(shift: false), .left(shift: true), .right(shift: true), .up, .down, .forget,
    ])
    func stackedComposingNavigationAndForgetAreConsumedWithoutChanges(empty: Bool, key: Key) throws {
        var session = InputSession(correctsTypos: { false }, learnsConversions: { true })
        type("mae", into: &session)
        _ = session.handle(.enter)
        type("kana", into: &session)
        try convert(&session, reading: "かな", candidates: ["仮名", "加奈"])
        _ = session.handle(.down)
        type("ka", into: &session)
        if empty { _ = session.handle(.escape) }
        let before = session.markedText
        let generation = session.candidateGeneration
        let result = session.handle(key)
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(result.update.learning.isEmpty)
        #expect(result.update.forget == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == before)
        #expect(session.context == "まえ")
        #expect(session.candidateGeneration == generation)
        #expect(session.candidateSelection == nil)
        #expect(session.focusedSegmentRange == nil)
        let committed = session.handle(.enter).update
        #expect(committed.commit == before)
        #expect(committed.learning.count == 1)
        #expect(committed.learning.first?.segments.map(\.surface) == ["加奈"])
    }

    @Test(arguments: [false, true])
    func spaceKeepsStackedTextAndAlphabetUncommitted(shift: Bool) throws {
        var session = try selecting()
        type("Claude", into: &session)
        #expect(session.keepsAlphabet)
        let result = session.handle(.space(shift: shift))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText == "仮名Claude ")
        #expect(session.stateKind == "composing")
        #expect(session.context.isEmpty)
        #expect(session.handle(.enter).update.commit == "仮名Claude ")
    }

    @Test(arguments: ["composing", "empty", "converting", "selecting", "resizing"])
    func discardClearsBothTheStackAndTheActiveState(state: String) throws {
        var session = try selecting()
        type("ie", into: &session)
        if state == "empty" { _ = session.handle(.escape) }
        if ["converting", "selecting", "resizing"].contains(state) {
            let conversion = try request(session.handle(.space(shift: false)))
            if state != "converting" {
                _ = session.receiveConversion(id: conversion.id, result: .success(ConversionResult(segments: [
                    ConversionSegment(reading: "いえ", candidates: ["家"]),
                ])))
            }
            if state == "resizing" { _ = session.handle(.left(shift: true)) }
        }
        session.discardComposition()
        #expect(session.markedText.isEmpty)
        #expect(session.context.isEmpty)
        #expect(session.candidateSelection == nil)
        #expect(!session.handle(.backspace).handled)
        type("a", into: &session)
        #expect(session.handle(.enter).update.commit == "あ")
    }

    @Test
    func commitCompositionCommitsAndClearsAllChunks() throws {
        var session = try selecting()
        type("n", into: &session)
        #expect(session.commitComposition().commit == "仮名ん")
        #expect(session.context.isEmpty)
        #expect(session.markedText.isEmpty)
        #expect(session.commitComposition().commit == nil)
        #expect(!session.handle(.backspace).handled)
    }

    @Test
    func conversionAndResizeContextUseTheLastFortyWholeCharacters() throws {
        var session = InputSession(correctsTypos: { false })
        type("a", into: &session)
        let committed = String(repeating: "前", count: 39) + "😀"
        try convert(&session, reading: "あ", candidates: [committed])
        _ = session.handle(.enter)
        type("kana", into: &session)
        let prefix = String(repeating: "か\u{3099}👨‍👩‍👧‍👦", count: 21)
        try convert(&session, reading: "かな", candidates: [prefix])
        type("ie", into: &session)
        let request = try request(session.handle(.space(shift: false)))
        let expected = String((committed + prefix).suffix(40))
        #expect(request.reading == "いえ")
        #expect(request.context.unicodeScalars.elementsEqual(expected.unicodeScalars))
        #expect(session.context == committed)
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "いえ", candidates: ["家"]),
        ])))
        let resize = try self.request(session.handle(.left(shift: true)))
        #expect(resize.reading == "いえ")
        #expect(resize.context.unicodeScalars.elementsEqual(expected.unicodeScalars))
        #expect(session.context == committed)
    }

    @Test(arguments: [Key.escape, .backspace])
    func cancellationRestoresOnlyTheActiveReading(key: Key) throws {
        var session = try selecting()
        type("ie", into: &session)
        try convert(&session, reading: "いえ", candidates: ["家"])
        _ = session.handle(key)
        #expect(session.markedText == "仮名いえ")
        #expect(session.stateKind == "composing")
        #expect(session.candidateSelection == nil)
        _ = session.handle(.backspace)
        #expect(session.markedText == "仮名い")
    }

    @Test
    func correctionAppliesOnlyToTheActiveReadingAndRestoresItsSourceAfterPopping() throws {
        var session = try selecting(correctsTypos: true)
        type("onegiashimasu", into: &session)
        let request = try request(session.handle(.space(shift: false)))
        #expect(request.reading == "おねぎあします")
        #expect(request.alternatives?.swaps.contains("おねがいします") == true)
        _ = session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "おねがいします", candidates: ["お願いします"]),
        ], correctedReading: "おねがいします")))
        type("a", into: &session)
        _ = session.handle(.escape)
        _ = session.handle(.escape)
        #expect(session.markedText == "仮名お願いします")
        #expect(session.candidateSelection?.correctionDisplayText == "おねぎあします → おねがいします")
        _ = session.handle(.escape)
        #expect(session.markedText == "仮名おねぎあします")
        let retry = try self.request(session.handle(.space(shift: false)))
        #expect(retry.alternatives == nil)
        _ = session.receiveConversion(id: retry.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "おねぎあします", candidates: ["元の読み"]),
        ])))
        type("onegiashimasu", into: &session)
        #expect(try self.request(session.handle(.space(shift: false))).alternatives != nil)
    }

    private func selecting(candidates: [String] = ["仮名", "加奈"], correctsTypos: Bool = false) throws -> InputSession {
        var session = InputSession(correctsTypos: { correctsTypos })
        type("kana", into: &session)
        try convert(&session, reading: "かな", candidates: candidates)
        return session
    }

    private func convert(_ session: inout InputSession, reading: String, candidates: [String]) throws {
        let request = try request(session.handle(.space(shift: false)))
        #expect(request.reading == reading)
        #expect(session.receiveConversion(id: request.id, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: reading, candidates: candidates),
        ]))) != nil)
    }

    private func request(_ result: KeyResult) throws -> (
        id: Int, reading: String, context: String, alternatives: ConversionAlternatives?
    ) {
        guard case .requestConversion(let id, let reading, _, let context, let alternatives) = try #require(result.effect) else {
            throw ContinuationTestError.missingConversion
        }
        return (id, reading, context, alternatives)
    }

    private func type(_ input: String, into session: inout InputSession) {
        input.forEach { _ = session.handle(.character($0)) }
    }
}

private enum ContinuationTestError: Error { case missingConversion }
