import Foundation
import Testing
@testable import CalliopeCore

struct ClientCompositionTests {
    @Test
    func preferenceClosureIsPassedThroughAndReadAtConversion() throws {
        var enabled = false
        var reads = 0
        let composition = ClientComposition(correctsTypos: { reads += 1; return enabled }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("onegiashimasu", into: composition, client: client)
        #expect(reads == 0)
        let first = try #require(composition.handle(.space(shift: false), client: client).effect)
        guard case .requestConversion(_, _, _, _, let firstAlternatives) = first else { return }
        #expect(firstAlternatives == nil)
        #expect(reads == 1)
        _ = composition.handle(.escape, client: client)
        enabled = true
        let second = try #require(composition.handle(.space(shift: false), client: client).effect)
        guard case .requestConversion(_, _, _, _, let secondAlternatives) = second else { return }
        #expect(secondAlternatives != nil)
        #expect(reads == 2)
    }

    @Test(arguments: [false, true])
    func focusCommitWithoutCompositionClearsContext(hasClient: Bool) throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("mae", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        #expect(composition.markedText.isEmpty)
        composition.commitComposition(client: hasClient ? client : nil)
        type("ma", into: composition, client: client)
        #expect(try requestContext(composition.handle(.space(shift: false), client: client)).isEmpty)
    }

    @Test(arguments: [Key.escape, .backspace], [false, true])
    func cancelledConversionKeepsCommittedContext(key: Key, selecting: Bool) throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("mae", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        type("masani", into: composition, client: client)
        let id = try requestID(composition.handle(.space(shift: false), client: client))
        if selecting {
            #expect(composition.receiveConversion(id: id, result: conversion(reading: "まさに"), client: client) != nil)
        }
        #expect(composition.handle(key, client: client).handled)
        #expect(composition.stateKind == "composing")
        #expect(try requestContext(composition.handle(.space(shift: false), client: client)) == "まえ")
    }

    @Test(arguments: [ServerError.timeout, .disconnected, .invalidResponse])
    func failedConversionKeepsCommittedContext(error: ServerError) throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("mae", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        type("ma", into: composition, client: client)
        let id = try requestID(composition.handle(.space(shift: false), client: client))
        #expect(composition.receiveConversion(id: id, result: .failure(error), client: client) != nil)
        #expect(composition.stateKind == "composing")
        #expect(try requestContext(composition.handle(.space(shift: false), client: client)) == "まえ")
    }

    @Test
    func candidateClickKeepsCommittedContext() throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("mae", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        type("masani", into: composition, client: client)
        let id = try requestID(composition.handle(.space(shift: false), client: client))
        #expect(composition.receiveConversion(id: id, result: conversion(reading: "まさに"), client: client) != nil)
        #expect(composition.selectCandidate(at: 1, generation: composition.candidateGeneration, client: client) != nil)
        #expect(composition.markedText == "間")
        #expect(try requestContext(composition.handle(.left(shift: true), client: client)) == "まえ")
    }

    @Test
    func contextsBelongToIndividualClients() throws {
        let first = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let second = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let firstClient = FakeCompositionClient()
        let secondClient = FakeCompositionClient()
        type("mae", into: first, client: firstClient)
        _ = first.handle(.enter, client: firstClient)
        type("ato", into: second, client: secondClient)
        _ = second.handle(.enter, client: secondClient)
        for (composition, client, expected) in [(first, firstClient, "まえ"), (second, secondClient, "あと")] {
            type("ma", into: composition, client: client)
            let effect = try #require(composition.handle(.space(shift: false), client: client).effect)
            guard case .requestConversion(_, _, _, let context, _) = effect else { return }
            #expect(context == expected)
        }
    }

    @Test(arguments: [Key.enter, .space(shift: false), .other, .character("s")])
    func lostCompositionClearsContextEvenWhenSessionHandleIsSkipped(key: Key) throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("mae", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        type("ma", into: composition, client: client)
        client.commitMarkedText()
        _ = composition.handle(key, client: client)
        type("a", into: composition, client: client)
        let effect = try #require(composition.handle(.space(shift: false), client: client).effect)
        guard case .requestConversion(_, _, _, let context, _) = effect else { return }
        #expect(context.isEmpty)
    }

    @Test
    func lostAlphabetSpaceAndFocusCommitClearContext() throws {
        for focus in [false, true] {
            let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
            let client = FakeCompositionClient()
            type("mae", into: composition, client: client)
            _ = composition.handle(.enter, client: client)
            type("Claude", into: composition, client: client)
            if focus {
                composition.commitComposition(client: client)
            } else {
                client.commitMarkedText()
                #expect(!composition.handle(.space(shift: false), client: client).handled)
            }
            type("a", into: composition, client: client)
            let effect = try #require(composition.handle(.space(shift: false), client: client).effect)
            guard case .requestConversion(_, _, _, let context, _) = effect else { return }
            #expect(context.isEmpty)
        }
    }

    @Test(arguments: ["composing", "converting", "selecting", "resizing"], [
        NSRange(location: NSNotFound, length: 0), NSRange(location: 0, length: 0),
    ])
    func typingAfterClientCommitsDoesNotDuplicateComposition(state: String, emptyRange: NSRange) throws {
        var losses: [String] = []
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { losses.append("\($0):\($1)") }
        let client = FakeCompositionClient()
        client.emptyRange = emptyRange
        _ = try prepare(state, composition: composition, client: client)
        client.commitMarkedText()
        if emptyRange.location != NSNotFound { client.selectionOverride = NSRange(location: emptyRange.location, length: 0) }
        client.calls = []

        let result = composition.handle(.character("s"), client: client)
        #expect(result.update.commit == nil)
        #expect(composition.markedText == "s")
        let queries: [FakeCompositionClient.Call] = emptyRange.location == NSNotFound
            ? [.markedRange] : [.markedRange, .selectedRange]
        #expect(client.calls == queries + [.setMarked("s", nil), .markedRange])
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { losses.append("\($0):\($1)") }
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { losses.append("\($0):\($1)") }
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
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
        #expect(client.calls.isEmpty)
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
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

    @Test(arguments: [MarkedTextState.absent, .unknown])
    func trustIsReevaluatedAfterEachMarkedTextUpdate(answer: MarkedTextState) {
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        type("ma", into: composition, client: client)
        client.markedAnswers = [.present(NSRange(location: 0, length: 1)), answer]
        client.reportsMarkedRange = false
        type("s", into: composition, client: client)
        client.calls = []
        type("a", into: composition, client: client)

        #expect(client.text == "まさ")
        #expect(client.calls == [.setMarked("まさ", nil), .markedRange])
        #expect(losses == 0)
    }

    @Test(arguments: ["converting", "selecting", "resizing"])
    func validCompositionAppendsMarkedTextWithoutInserting(state: String) throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        client.calls = []

        _ = composition.handle(.character("s"), client: client)

        #expect(client.calls == [.markedRange, .setMarked("まs", nil), .markedRange])
        #expect(client.text == "まs")
    }

    @Test
    func validResponseAndCandidateClickKeepMarkedTextUpdates() throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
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
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("n", into: composition, client: client)
        composition.commitComposition(client: nil)
        #expect(composition.markedText.isEmpty)
        #expect(!composition.handle(.enter, client: client).handled)
    }

    @Test
    func recreatedContentReportsMovedRangeOnce() {
        var offsets: [Int] = []
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) }) { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        type("ma", into: composition, client: client)
        client.commitMarkedText()
        client.rangeOverride = NSRange(location: 0, length: 1)
        client.onSetMarkedText = { client.rangeOverride = nil }
        client.calls = []

        _ = composition.handle(.character("s"), client: client)
        #expect(client.text == "ままs")
        #expect(offsets.isEmpty)
        _ = composition.handle(.character("a"), client: client)
        #expect(offsets == [1])
        type("ni", into: composition, client: client)
        _ = composition.handle(.enter, client: client)

        #expect(client.text == "ままさに")
        #expect(offsets == [1])
        #expect(losses == 0)
        #expect(!client.calls.contains(.selectedRange))
    }

    @Test(arguments: ["composing", "converting", "selecting", "resizing"])
    func delayedEmptyRangeKeepsComposition(state: String) throws {
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        client.rangeOverride = NSRange(location: 0, length: 0)
        client.calls = []

        type("sani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)

        #expect(client.text == "まさに")
        #expect(losses == 0)
        #expect(Array(client.calls.prefix(2)) == [.markedRange, .selectedRange])
    }

    @Test(arguments: [false, true])
    func lostAlphabetSpacesPassThrough(shift: Bool) {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        type("Claude", into: composition, client: client)
        client.commitMarkedText()
        client.calls = []

        let result = composition.handle(.space(shift: shift), client: client)

        #expect(!result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(composition.markedText.isEmpty)
        #expect(client.calls == [.markedRange])
        if !result.handled { client.insertText(" ") }
        #expect(client.text == "Claude ")
        type("Code", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        #expect(client.text == "Claude Code")
    }

    @Test(arguments: ["composing", "converting", "selecting", "resizing"])
    func failedMarkedRangeQueryKeepsComposition(state: String) throws {
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        client.rangeOverride = NSRange(location: NSNotFound, length: NSNotFound)

        type("sani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)

        #expect(client.text == "まさに")
        #expect(losses == 0)
    }

    @Test(arguments: ["composing", "converting", "selecting", "resizing"])
    func staleResponseFromAnotherClientDoesNotQueryEitherClient(state: String) throws {
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
        let oldClient = FakeCompositionClient()
        let oldID = try #require(try prepare("converting", composition: composition, client: oldClient))
        composition.commitComposition(client: oldClient)
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        let markedText = composition.markedText
        let generation = composition.candidateGeneration
        oldClient.calls = []
        client.calls = []

        #expect(composition.receiveConversion(id: oldID, result: conversion(), client: oldClient) == nil)

        #expect(oldClient.calls.isEmpty)
        #expect(client.calls.isEmpty)
        #expect(composition.stateKind == state)
        #expect(composition.markedText == markedText)
        #expect(composition.candidateGeneration == generation)
        #expect(losses == 0)
    }

    @Test(arguments: ["composing", "converting", "selecting", "resizing"], [
        Key.character("s"), .space(shift: true), .enter, .escape, .backspace,
        .down, .up, .left(shift: false), .left(shift: true),
        .right(shift: false), .right(shift: true), .space(shift: false), .other,
    ] + ScriptTransform.allCases.map(Key.transform))
    func lostCompositionPreservesKeyHandling(state: String, key: Key) throws {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let client = FakeCompositionClient()
        _ = try prepare(state, composition: composition, client: client)
        client.commitMarkedText()
        client.calls = []

        let result = composition.handle(key, client: client)

        #expect(result.effect == nil)
        switch key {
        case .character:
            #expect(result.handled)
            #expect(composition.markedText == "s")
            #expect(client.text == "まs")
            #expect(client.calls == [.markedRange, .setMarked("s", nil), .markedRange])
        case .space(shift: true):
            #expect(result.handled)
            #expect(composition.markedText.isEmpty)
            #expect(client.text == "ま\u{3000}")
            #expect(client.calls == [.markedRange, .insert("\u{3000}")])
        default:
            let handled: Bool
            switch key {
            case .other: handled = false
            case .down, .up, .left, .right: handled = state != "composing"
            default: handled = true
            }
            #expect(result.handled == handled)
            #expect(result.update.commit == nil)
            #expect(!result.update.refreshMarkedText)
            #expect(composition.markedText.isEmpty)
            #expect(client.text == "ま")
            #expect(client.calls == [.markedRange])
        }
    }

    @Test(arguments: ["key", "conversion", "candidate"])
    func interruptedRangeQueryCannotDiscardNewComposition(entry: String) throws {
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
        let oldClient = FakeCompositionClient()
        let state = entry == "key" ? "composing" : entry == "conversion" ? "converting" : "selecting"
        let id = try prepare(state, composition: composition, client: oldClient)
        let generation = composition.candidateGeneration
        oldClient.commitMarkedText()
        let client = FakeCompositionClient()
        oldClient.onMarkedRangeQuery = {
            composition.commitComposition(client: nil)
            type("a", into: composition, client: client)
        }
        oldClient.calls = []

        switch entry {
        case "key":
            #expect(composition.handle(.space(shift: false), client: oldClient).handled)
        case "conversion":
            #expect(composition.receiveConversion(id: try #require(id), result: conversion(), client: oldClient) == nil)
        default:
            #expect(composition.selectCandidate(at: 1, generation: generation, client: oldClient) == nil)
        }

        #expect(composition.markedText == "あ")
        #expect(client.text == "あ")
        #expect(oldClient.calls == [.markedRange])
        #expect(losses == 0)
    }

    @Test(arguments: [
        (NSRange(location: NSNotFound, length: NSNotFound), 0, MarkedTextState.unknown),
        (NSRange(location: 0, length: NSNotFound), 0, .unknown),
        (NSRange(location: NSNotFound, length: 0), 0, .absent),
        (NSRange(location: NSNotFound, length: 1), 5, .absent),
        (NSRange(location: 0, length: 0), 0, .absent),
        (NSRange(location: 0, length: 0), 1, .unknown),
        (NSRange(location: 3, length: 0), 3, .absent),
        (NSRange(location: 3, length: 0), 2, .unknown),
        (NSRange(location: 3, length: 0), NSNotFound, .unknown),
        (NSRange(location: 3, length: 2), 3, .present(NSRange(location: 3, length: 2))),
    ])
    func markedRangesDistinguishUnknownFromAbsent(range: NSRange, selectedLocation: Int, expected: MarkedTextState) {
        let client = FakeCompositionClient()
        client.rangeOverride = range
        client.selectionOverride = NSRange(location: selectedLocation, length: 0)
        #expect(client.markedTextState == expected)
        let queries: [FakeCompositionClient.Call] = range.length == 0 && range.location != NSNotFound
            ? [.markedRange, .selectedRange] : [.markedRange]
        #expect(client.calls == queries)
    }

    @Test(arguments: ["conversion", "candidate"], [
        NSRange(location: NSNotFound, length: NSNotFound), NSRange(location: 0, length: 0),
    ])
    func unknownMarkedRangeDoesNotDiscardResponseOrClick(entry: String, range: NSRange) throws {
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }) { _, _ in losses += 1 }
        let client = FakeCompositionClient()
        let state = entry == "conversion" ? "converting" : "selecting"
        let id = try #require(try prepare(state, composition: composition, client: client))
        client.rangeOverride = range

        if entry == "conversion" {
            #expect(composition.receiveConversion(id: id, result: conversion(), client: client) != nil)
            #expect(client.text == "ま")
        } else {
            #expect(composition.selectCandidate(at: 1, generation: composition.candidateGeneration, client: client) != nil)
            #expect(client.text == "間")
        }
        #expect(losses == 0)
    }

    @Test
    func manyStackedChunksKeepTheMarkedRangeAndCommitExactlyOnce() throws {
        var offsets: [Int] = []
        var losses: [String] = []
        let composition = ClientComposition(
            correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false },
            onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) },
            onCompositionLost: { losses.append("\($0):\($1)") }
        )
        let client = FakeCompositionClient()
        let committedPrefix = "前😀"
        client.committedText = committedPrefix
        let surfaces = ["😀", "𠮷", "仮名", "か\u{3099}", "👨‍👩‍👧‍👦"]
        let ignoredKeys: [Key] = [.left(shift: false), .right(shift: true), .up, .down, .forget]
        var expected = ""
        for index in 0..<64 {
            type("ma", into: composition, client: client)
            if index > 0 {
                if index.isMultiple(of: 2) {
                    _ = composition.handle(.escape, client: client)
                    #expect(composition.markedText == expected)
                }
                let before = composition.markedText
                let ignored = composition.handle(ignoredKeys[index % ignoredKeys.count], client: client)
                #expect(ignored.handled)
                #expect(ignored.update.commit == nil)
                #expect(!ignored.update.refreshMarkedText)
                #expect(composition.markedText == before)
                if index.isMultiple(of: 2) { type("ma", into: composition, client: client) }
            }
            let id = try requestID(composition.handle(.space(shift: false), client: client))
            let surface = surfaces[index % surfaces.count]
            #expect(composition.receiveConversion(id: id, result: .success(ConversionResult(segments: [
                ConversionSegment(reading: "ま", candidates: [surface]),
            ])), client: client) != nil)
            #expect(composition.focusedSegmentRange == NSRange(location: expected.utf16.count, length: surface.utf16.count))
            expected += surface
            #expect(composition.markedText == expected)
            #expect(client.markedText == expected)
            #expect(client.committedText == committedPrefix)
        }
        let result = composition.handle(.enter, client: client)
        #expect(result.handled)
        #expect(result.update.commit == expected)
        #expect(composition.markedText.isEmpty)
        #expect(client.markedText.isEmpty)
        #expect(client.committedText == committedPrefix + expected)
        let insertions = client.calls.compactMap { call -> String? in
            if case .insert(let text) = call { return text }
            return nil
        }
        #expect(insertions == [expected])
        #expect(offsets.isEmpty)
        #expect(losses.isEmpty)
    }

    @Test(arguments: [3, -1])
    func movementIsReportedOnlyOnceWithoutChangingComposition(offset: Int) throws {
        var offsets: [Int] = []
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) })
        let client = FakeCompositionClient()
        client.committedText = "😀"
        _ = try prepare("converting", composition: composition, client: client)
        #expect(offsets.isEmpty)

        let generation = composition.candidateGeneration
        client.calls = []
        client.rangeOverride = NSRange(location: 2 + offset, length: 1)
        _ = composition.handle(.down, client: client)

        #expect(offsets == [offset])
        #expect(client.calls == [.markedRange])
        #expect(client.text == "😀ま")
        #expect(composition.markedText == "ま")
        #expect(composition.stateKind == "converting")
        #expect(composition.candidateGeneration == generation)
        client.rangeOverride = NSRange(location: 0, length: 1)
        _ = composition.handle(.down, client: client)
        client.rangeOverride = nil
        _ = composition.handle(.down, client: client)
        client.rangeOverride = NSRange(location: 5, length: 1)
        _ = composition.handle(.down, client: client)
        #expect(offsets == [offset])
    }

    @Test(arguments: ["enter", "escape", "backspace", "loss", "focus", "continue"])
    func movementTrackingResetsOnlyWhenTheWholeCompositionEnds(reset: String) throws {
        var offsets: [Int] = []
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) })
        let client = FakeCompositionClient()
        _ = try prepare("converting", composition: composition, client: client)
        client.rangeOverride = NSRange(location: 1, length: 1)
        _ = composition.handle(.down, client: client)
        #expect(offsets == [1])
        client.rangeOverride = nil

        switch reset {
        case "enter": _ = composition.handle(.enter, client: client)
        case "escape", "backspace":
            let key = reset == "escape" ? Key.escape : .backspace
            _ = composition.handle(key, client: client)
            _ = composition.handle(key, client: client)
        case "loss":
            client.commitMarkedText()
            _ = composition.handle(.character("s"), client: client)
        case "focus": composition.commitComposition(client: client)
        default: _ = composition.handle(.character("s"), client: client)
        }
        type("ma", into: composition, client: client)
        client.rangeOverride = NSRange(location: client.committedText.utf16.count + 2, length: composition.markedText.utf16.count)
        _ = composition.handle(.space(shift: false), client: client)
        #expect(offsets == (reset == "continue" ? [1] : [1, 2]))
    }

    @Test
    func unknownAnswerDoesNotClearTrustOrLocationHistory() throws {
        var offsets: [Int] = []
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) })
        let client = FakeCompositionClient()
        _ = try prepare("converting", composition: composition, client: client)
        client.rangeOverride = NSRange(location: NSNotFound, length: NSNotFound)
        client.calls = []
        _ = composition.handle(.down, client: client)
        #expect(client.calls == [.markedRange])
        #expect(offsets.isEmpty)
        #expect(composition.markedText == "ま")

        client.rangeOverride = NSRange(location: 2, length: 1)
        _ = composition.handle(.down, client: client)
        #expect(offsets == [2])
    }

    @Test
    func responsesAndClicksDoNotTrackMarkedRangeMovement() throws {
        var offsets: [Int] = []
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) })
        let client = FakeCompositionClient()
        let id = try #require(try prepare("converting", composition: composition, client: client))
        client.rangeOverride = NSRange(location: 2, length: 1)
        client.calls = []
        #expect(composition.receiveConversion(id: id, result: conversion(), client: client) != nil)
        #expect(composition.selectCandidate(at: 1, generation: composition.candidateGeneration, client: client) != nil)
        #expect(!client.calls.contains(.selectedRange))
        #expect(offsets.isEmpty)
        _ = composition.handle(.down, client: client)
        #expect(offsets == [2])
    }

    @Test
    func interruptedEmptyRangeSelectionQueryCannotDiscardNewComposition() throws {
        var offsets: [Int] = []
        var losses = 0
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in }, onMarkedRangeMoved: { offsets.append($0) }) { _, _ in losses += 1 }
        let oldClient = FakeCompositionClient()
        _ = try prepare("converting", composition: composition, client: oldClient)
        oldClient.rangeOverride = NSRange(location: 0, length: 0)
        oldClient.selectionOverride = NSRange(location: 0, length: 0)
        let client = FakeCompositionClient()
        oldClient.onSelectedRangeQuery = {
            composition.commitComposition(client: nil)
            type("ma", into: composition, client: client)
        }
        _ = composition.handle(.space(shift: false), client: oldClient)
        #expect(offsets.isEmpty)
        #expect(composition.markedText == "ま")
        #expect(losses == 0)
        client.rangeOverride = NSRange(location: 1, length: 1)
        _ = composition.handle(.down, client: client)
        #expect(offsets == [1])
    }

    @Test(arguments: [false, true])
    func interruptedPostSetQueryCannotChangeTrustForNewComposition(reportsRange: Bool) {
        let composition = ClientComposition(correctsTypos: { false }, learnsConversions: { false }, isSecureInput: { false }, onLearn: { _ in }, onForget: { _ in })
        let oldClient = FakeCompositionClient()
        if reportsRange { oldClient.rangeOverride = NSRange(location: NSNotFound, length: NSNotFound) }
        let client = FakeCompositionClient()
        client.reportsMarkedRange = reportsRange
        oldClient.onMarkedRangeQuery = {
            composition.commitComposition(client: nil)
            type("ma", into: composition, client: client)
        }
        type("m", into: composition, client: oldClient)
        if reportsRange { client.commitMarkedText() }
        type("sani", into: composition, client: client)
        _ = composition.handle(.enter, client: client)
        #expect(client.text == "まさに")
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
        guard case .requestConversion(let id, _, _, _, _) = effect else {
            throw ServerError.invalidRequest
        }
        return id
    }

    private func requestContext(_ result: KeyResult) throws -> String {
        let effect = try #require(result.effect)
        guard case .requestConversion(_, _, _, let context, _) = effect else {
            throw ServerError.invalidRequest
        }
        return context
    }

    private func type(_ input: String, into composition: ClientComposition, client: FakeCompositionClient) {
        for character in input { _ = composition.handle(.character(character), client: client) }
    }
}

private final class FakeCompositionClient: CompositionClient {
    enum Call: Equatable {
        case markedRange
        case selectedRange
        case insert(String)
        case setMarked(String, NSRange?)
    }

    var committedText = ""
    var markedText = ""
    var reportsMarkedRange = true
    var emptyRange = NSRange(location: NSNotFound, length: 0)
    var markedAnswers: [MarkedTextState] = []
    var rangeOverride: NSRange?
    var onMarkedRangeQuery: (() -> Void)?
    var selectionOverride: NSRange?
    var onSelectedRangeQuery: (() -> Void)?
    var onSetMarkedText: (() -> Void)?
    var calls: [Call] = []

    var text: String { committedText + markedText }

    var markedTextState: MarkedTextState {
        calls.append(.markedRange)
        let range = rangeOverride ?? (reportsMarkedRange && !markedText.isEmpty
            ? NSRange(location: committedText.utf16.count, length: markedText.utf16.count)
            : emptyRange)
        let answer = markedAnswers.isEmpty
            ? MarkedTextState(range: range, selectedLocation: selectedRange.location) : markedAnswers.removeFirst()
        let onQuery = onMarkedRangeQuery
        onMarkedRangeQuery = nil
        onQuery?()
        return answer
    }

    var selectedRange: NSRange {
        calls.append(.selectedRange)
        let range = selectionOverride ?? NSRange(location: text.utf16.count, length: 0)
        let onQuery = onSelectedRangeQuery
        onSelectedRangeQuery = nil
        onQuery?()
        return range
    }

    func insertText(_ text: String) {
        calls.append(.insert(text))
        committedText += text
        markedText = ""
    }

    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?) {
        calls.append(.setMarked(text, focusedSegmentRange))
        markedText = text
        let onSet = onSetMarkedText
        onSetMarkedText = nil
        onSet?()
    }

    func commitMarkedText() {
        committedText += markedText
        markedText = ""
    }
}
