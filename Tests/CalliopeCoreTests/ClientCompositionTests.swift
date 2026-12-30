import Foundation
import Testing
@testable import CalliopeCore

struct ClientCompositionTests {
    @Test(arguments: ["composing", "converting", "selecting", "resizing"], [
        NSRange(location: NSNotFound, length: 0), NSRange(location: 0, length: 0),
    ])
    func typingAfterClientCommitsDoesNotDuplicateComposition(state: String, emptyRange: NSRange) throws {
        var losses: [String] = []
        let composition = ClientComposition { losses.append("\($0):\($1)") }
        let client = FakeCompositionClient()
        client.emptyRange = emptyRange
        _ = try prepare(state, composition: composition, client: client)
        client.commitMarkedText()
        client.calls = []

        let result = composition.handle(.character("s"), client: client)
        #expect(result.update.commit == nil)
        #expect(composition.markedText == "s")
        #expect(client.calls == [.markedRange, .setMarked("s", nil), .markedRange])
        type("ani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)

        #expect(client.text == "まさに")
        #expect(composition.markedText.isEmpty)
        #expect(composition.candidateSelection == nil)
        #expect(losses == ["\(state):key"])
    }

    @Test(arguments: ["converting", "resizing"], [false, true])
    func conversionAfterClientCommitsIsDiscarded(state: String, failure: Bool) throws {
        var losses: [String] = []
        let composition = ClientComposition { losses.append("\($0):\($1)") }
        let client = FakeCompositionClient()
        let id = try #require(try prepare(state, composition: composition, client: client))
        let generation = composition.candidateGeneration
        client.commitMarkedText()
        client.calls = []
        let response: Result<ConversionResult, ServerError> = failure ? .failure(.timeout) : conversion(
            reading: state == "resizing" ? "まさに" : "ま"
        )

        #expect(composition.receiveConversion(id: id, result: response, client: client) == nil)
        #expect(composition.markedText.isEmpty)
        #expect(composition.candidateSelection == nil)
        #expect(composition.candidateGeneration != generation)
        #expect(client.text == "ま")
        #expect(client.calls == [.markedRange])
        #expect(losses == ["\(state):conversion"])

        client.calls = []
        #expect(composition.receiveConversion(id: id, result: response, client: client) == nil)
        #expect(composition.selectCandidate(at: 1, generation: generation, client: client) == nil)
        #expect(client.calls.isEmpty)
        #expect(client.text == "ま")
    }

    @Test(arguments: ["selecting", "resizing"])
    func candidateClickAfterClientCommitsIsDiscarded(state: String) throws {
        var losses: [String] = []
        let composition = ClientComposition { losses.append("\($0):\($1)") }
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        let generation = composition.candidateGeneration
        client.commitMarkedText()
        client.calls = []

        #expect(composition.selectCandidate(at: 1, generation: generation, client: client) == nil)
        #expect(composition.markedText.isEmpty)
        #expect(composition.candidateSelection == nil)
        #expect(client.text == "ま")
        #expect(client.calls == [.markedRange])
        #expect(losses == ["\(state):candidate"])

        client.calls = []
        #expect(composition.selectCandidate(at: 1, generation: generation, client: client) == nil)
        #expect(client.calls.isEmpty)
    }

    @Test
    func staleCallbacksCannotChangeNewComposition() throws {
        let composition = ClientComposition()
        let client = FakeCompositionClient()
        let oldID = try #require(try prepare("selecting", composition: composition, client: client))
        let oldGeneration = composition.candidateGeneration
        client.commitMarkedText()
        type("sani", into: composition, client: client)
        let newID = try requestID(composition.handle(.space(shift: false), client: client))
        #expect(newID != oldID)
        client.calls = []

        #expect(composition.receiveConversion(id: oldID, result: conversion(), client: client) == nil)
        #expect(composition.markedText == "さに")
        #expect(client.calls == [.markedRange])
        #expect(composition.receiveConversion(id: newID, result: conversion(reading: "さに"), client: client) != nil)
        let selection = composition.candidateSelection
        client.calls = []

        #expect(composition.selectCandidate(at: 1, generation: oldGeneration, client: client) == nil)
        #expect(composition.candidateSelection == selection)
        #expect(client.calls == [.markedRange])
    }

    @Test
    func clientsWithoutMarkedRangesCanTypeNormally() {
        var losses = 0
        let composition = ClientComposition { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        client.reportsMarkedRange = false

        type("masani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)

        #expect(client.text == "まさに")
        #expect(losses == 0)
        #expect(client.calls.filter { $0 == .markedRange }.count == 6)
    }

    @Test
    func emptyCompositionDoesNotQueryClient() {
        var losses = 0
        let composition = ClientComposition { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        for key in [Key.enter, .backspace, .escape, .space(shift: false), .other] {
            #expect(!composition.handle(key, client: client).handled)
        }
        #expect(composition.receiveConversion(id: 1, result: conversion(), client: client) == nil)
        #expect(composition.selectCandidate(at: 0, generation: composition.candidateGeneration, client: client) == nil)
        composition.commitComposition(client: client)

        #expect(client.calls.isEmpty)
        #expect(losses == 0)
    }

    @Test(arguments: [Key.backspace, .escape, .enter])
    func clearingCompositionDoesNotCauseFalseLoss(key: Key) {
        var losses = 0
        let composition = ClientComposition { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        type("ma", into: composition, client: client)
        client.calls = []

        _ = composition.handle(key, client: client)
        let expected: [FakeCompositionClient.Call] = key == .enter
            ? [.markedRange, .insert("ま"), .setMarked("", nil)]
            : [.markedRange, .setMarked("", nil)]
        #expect(client.calls == expected)
        client.calls = []
        _ = composition.handle(.enter, client: client)
        #expect(client.calls.isEmpty)

        client.reportsMarkedRange = false
        type("sani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        #expect(client.text == (key == .enter ? "まさに" : "さに"))
        #expect(losses == 0)
    }

    @Test
    func trustIsEstablishedWhenClientStartsReportingRanges() {
        let composition = ClientComposition()
        let client = FakeCompositionClient()
        client.reportsMarkedRange = false
        type("m", into: composition, client: client)
        client.reportsMarkedRange = true
        type("a", into: composition, client: client)
        client.commitMarkedText()
        type("sani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)

        #expect(client.text == "まさに")
    }

    @Test
    func trustIsReevaluatedAfterEachMarkedTextUpdate() {
        var losses = 0
        let composition = ClientComposition { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        type("ma", into: composition, client: client)
        client.markedAnswers = [true, false]
        client.reportsMarkedRange = false
        type("s", into: composition, client: client)
        client.calls = []
        type("a", into: composition, client: client)

        #expect(client.text == "まさ")
        #expect(client.calls == [.setMarked("まさ", nil), .markedRange])
        #expect(losses == 0)
    }

    @Test(arguments: ["converting", "selecting", "resizing"])
    func validCompositionKeepsInsertBeforeSetMarkedText(state: String) throws {
        let composition = ClientComposition()
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        client.calls = []

        _ = composition.handle(.character("s"), client: client)

        #expect(client.calls == [.markedRange, .insert("ま"), .setMarked("s", nil), .markedRange])
        #expect(client.text == "まs")
    }

    @Test
    func validResponseAndCandidateClickKeepMarkedTextUpdates() throws {
        let composition = ClientComposition()
        let client = FakeCompositionClient()
        let id = try #require(try prepare("converting", composition: composition, client: client))
        client.calls = []

        #expect(composition.receiveConversion(id: id, result: conversion(), client: client) != nil)
        let range = NSRange(location: 0, length: 1)
        #expect(client.calls == [.markedRange, .setMarked("ま", range), .markedRange])
        client.calls = []
        #expect(composition.selectCandidate(at: 1, generation: composition.candidateGeneration, client: client) != nil)
        #expect(client.calls == [.markedRange, .setMarked("間", range), .markedRange])
    }

    @Test(arguments: ["composing", "converting", "selecting", "resizing"])
    func focusChangeCommitsEvenWhenMarkedRangeIsGone(state: String) throws {
        var losses = 0
        let composition = ClientComposition { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        client.markedText = ""
        client.calls = []

        composition.commitComposition(client: client)

        #expect(client.calls == [.insert("ま"), .setMarked("", nil)])
        #expect(client.text == "ま")
        #expect(composition.markedText.isEmpty)
        #expect(losses == 0)
    }

    @Test
    func focusChangeWithoutClientStillClearsComposition() {
        let composition = ClientComposition()
        let client = FakeCompositionClient()
        type("n", into: composition, client: client)
        composition.commitComposition(client: nil)
        #expect(composition.markedText.isEmpty)
        #expect(!composition.handle(.enter, client: client).handled)
    }

    private func prepare(_ state: String, composition: ClientComposition, client: FakeCompositionClient) throws -> Int? {
        type(state == "resizing" ? "masani" : "ma", into: composition, client: client)
        if state == "composing" { return nil }
        let id = try requestID(composition.handle(.space(shift: false), client: client))
        if state == "converting" { return id }
        let reading = state == "resizing" ? "まさに" : "ま"
        #expect(composition.receiveConversion(id: id, result: conversion(reading: reading), client: client) != nil)
        if state == "selecting" { return id }
        let resizeID = try requestID(composition.handle(.left(shift: true), client: client))
        #expect(composition.stateKind == "resizing")
        return resizeID
    }

    private func conversion(reading: String = "ま") -> Result<ConversionResult, ServerError> {
        .success(ConversionResult(segments: [ConversionSegment(reading: reading, candidates: ["ま", "間"])]))
    }

    private func requestID(_ result: KeyResult) throws -> Int {
        let effect = try #require(result.effect)
        guard case .requestConversion(let id, _, _) = effect else {
            throw ServerError.invalidRequest
        }
        return id
    }

    private func type(_ input: String, into composition: ClientComposition, client: FakeCompositionClient) {
        for character in input { _ = composition.handle(.character(character), client: client) }
    }
}

private final class FakeCompositionClient: CompositionClient {
    enum Call: Equatable {
        case markedRange
        case insert(String)
        case setMarked(String, NSRange?)
    }

    var committedText = ""
    var markedText = ""
    var reportsMarkedRange = true
    var emptyRange = NSRange(location: NSNotFound, length: 0)
    var markedAnswers: [Bool] = []
    var calls: [Call] = []

    var text: String { committedText + markedText }

    var hasMarkedText: Bool {
        calls.append(.markedRange)
        if !markedAnswers.isEmpty { return markedAnswers.removeFirst() }
        let range = reportsMarkedRange && !markedText.isEmpty
            ? NSRange(location: committedText.utf16.count, length: markedText.utf16.count)
            : emptyRange
        return range.location != NSNotFound && range.length > 0
    }

    func insertText(_ text: String) {
        calls.append(.insert(text))
        committedText += text
        markedText = ""
    }

    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?) {
        calls.append(.setMarked(text, focusedSegmentRange))
        markedText = text
    }

    func commitMarkedText() {
        committedText += markedText
        markedText = ""
    }
}
