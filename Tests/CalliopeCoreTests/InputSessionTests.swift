import Testing
@testable import CalliopeCore

struct InputSessionTests {
    @Test
    func variantCandidatesStayDistinctAndRefreshMarkedText() {
        var session = InputSession(correctsTypos: { false })
        type("kami", into: &session)
        _ = session.handle(.space(shift: false))
        _ = session.receiveConversion(id: 1, result: .success(ConversionResult(segments: [
            ConversionSegment(reading: "かみ", candidates: ["\u{FA19}", "\u{795E}", "\u{FA19}"]),
        ])))
        #expect(session.candidateSelection?.candidates.map { Array($0.unicodeScalars) }
            == ["\u{FA19}", "\u{795E}", "かみ"].map { Array($0.unicodeScalars) })
        for (key, surface) in [(Key.down, "\u{795E}"), (.up, "\u{FA19}")] {
            let generation = session.candidateGeneration
            let update = session.handle(key).update
            #expect(session.markedText.unicodeScalars.elementsEqual(surface.unicodeScalars))
            #expect(update.refreshMarkedText)
            #expect(session.candidateGeneration != generation)
        }
    }

    @Test
    func candidateSelectionsCompareScalarValues() {
        let selections = ["\u{FA19}", "\u{795E}"].map { surface in
            var session = InputSession(correctsTypos: { false })
            type("kami", into: &session)
            _ = session.handle(.space(shift: false))
            _ = session.receiveConversion(id: 1, result: .success(ConversionResult(segments: [
                ConversionSegment(reading: "かみ", candidates: [surface]),
            ])))
            return session.candidateSelection
        }
        #expect(selections[0] != selections[1])
    }

    @Test
    func functionKeysTransformAndCommitComposition() {
        var session = InputSession(correctsTypos: { false })
        type("kyouha", into: &session)
        for (keyCode, expected) in [(UInt16(98), "キョウハ"), (109, "kyouha"), (109, "KYOUHA"), (97, "きょうは")] {
            let result = session.handle(Key(keyCode: keyCode, characters: nil, charactersIgnoringModifiers: nil,
                                            shift: false, control: false, commandOrOption: false))
            #expect(result.handled)
            #expect(result.effect == nil)
            #expect(result.update.commit == nil)
            #expect(session.stateKind == "selecting")
            #expect(session.markedText == expected)
        }
        #expect(session.handle(.enter).update.commit == "きょうは")
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [
        ("kyouha", ScriptTransform.hiragana, "きょうは"),
        ("kyouha", .katakana, "キョウハ"), ("kyouha", .halfWidthKatakana, "ｷｮｳﾊ"),
        ("kyouha", .fullWidthAlphanumeric, "ｋｙｏｕｈａ"), ("kyouha", .halfWidthAlphanumeric, "kyouha"),
        ("Claude", .halfWidthAlphanumeric, "Claude"), ("q", .halfWidthAlphanumeric, "q"),
        ("n", .halfWidthAlphanumeric, "n"),
    ])
    func transformStartsSelectionAndCommitsDisplay(input: String, transform: ScriptTransform, expected: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let result = session.handle(.transform(transform))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == expected)
        #expect(session.candidateSelection?.transformRowCount == 5)
        #expect(session.candidateSelection?.candidates.count == 5)
        #expect(session.candidateSelection?.index == ScriptTransform.allCases.firstIndex(of: transform))
        #expect(session.handle(.enter).update.commit == expected)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [
        ("kyouha", ScriptTransform.katakana, Key.left(shift: true), "キョウハ"),
        ("kyouha", .katakana, .right(shift: true), "キョウハ"),
        ("Claude", .halfWidthAlphanumeric, .left(shift: true), "Claude"),
    ])
    func unconvertedTransformSelectionCannotResize(input: String, transform: ScriptTransform, key: Key, expected: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        _ = session.handle(.transform(transform))
        let selection = session.candidateSelection
        let generation = session.candidateGeneration
        let range = session.focusedSegmentRange
        let result = session.handle(key)
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == expected)
        #expect(session.candidateSelection == selection)
        #expect(session.candidateSelection?.candidates.count == 5)
        #expect(session.candidateSelection?.transformRowCount == 5)
        #expect(session.candidateGeneration == generation)
        #expect(session.focusedSegmentRange == range)
    }

    @Test
    func transformsKeepTypedKeysAfterAlphabetRestoresSymbolWidth() {
        var session = InputSession(correctsTypos: { false })
        type("(Claude", into: &session)
        for (transform, expected) in [
            (ScriptTransform.halfWidthAlphanumeric, "(Claude"),
            (.fullWidthAlphanumeric, "（Ｃｌａｕｄｅ"),
            (.hiragana, "(Claude"),
        ] {
            let result = session.handle(.transform(transform))
            #expect(result.handled)
            #expect(result.effect == nil)
            #expect(session.markedText == expected)
        }
    }

    @Test
    func alphanumericTransformKeepsTypedSymbolAfterDeletingUppercase() {
        var session = InputSession(correctsTypos: { false })
        type("(C", into: &session)
        _ = session.handle(.backspace)
        #expect(session.markedText == "（")
        let result = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(session.markedText == "(")
    }

    @Test(arguments: [("tchi", "っち"), ("kany", "かんy")])
    func alphanumericTransformKeepsTypedSokuonAndFlushedN(input: String, reading: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let result = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(session.markedText == input)
        _ = session.handle(.transform(.hiragana))
        #expect(session.markedText == reading)
    }

    @Test(arguments: [Key.escape, .backspace])
    func transformedReadingRestoresTypedKeys(key: Key) {
        var session = InputSession(correctsTypos: { false })
        type("kyouha", into: &session)
        _ = session.handle(.transform(.katakana))
        let cancelled = session.handle(key)
        #expect(cancelled.handled)
        #expect(cancelled.effect == nil)
        #expect(cancelled.update.commit == nil)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == "きょうは")
        #expect(session.candidateSelection == nil)
        _ = session.handle(.transform(.halfWidthAlphanumeric))
        #expect(session.markedText == "kyouha")
        #expect(session.candidateSelection?.transformRowCount == 5)
    }

    @Test
    func idleTransformPassesThrough() {
        var session = InputSession(correctsTypos: { false })
        let result = session.handle(.transform(.katakana))
        #expect(!result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(session.stateKind == "composing")
        #expect(session.markedText.isEmpty)
    }

    @Test
    func alphabetTransformIncludesFullWidthSpace() {
        var session = InputSession(correctsTypos: { false })
        type("Claude", into: &session)
        _ = session.handle(.space(shift: false))
        type("Code", into: &session)
        let result = session.handle(.transform(.fullWidthAlphanumeric))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(session.stateKind == "selecting")
        #expect(session.markedText == "Ｃｌａｕｄｅ　Ｃｏｄｅ")
        #expect(session.handle(.enter).update.commit == "Ｃｌａｕｄｅ　Ｃｏｄｅ")
    }

    @Test(arguments: [Key.space(shift: false), .down])
    func transformedSelectionKeepsCandidateNavigation(key: Key) {
        var session = InputSession(correctsTypos: { false })
        type("kyouha", into: &session)
        _ = session.handle(.transform(.katakana))
        #expect(session.candidateSelection?.candidates == ["きょうは", "キョウハ", "ｷｮｳﾊ", "ｋｙｏｕｈａ", "kyouha"])
        #expect(session.candidateSelection?.transformRowCount == 5)
        #expect(session.candidateSelection?.index == 1)
        _ = session.handle(key)
        #expect(session.candidateSelection?.index == 2)
        #expect(session.markedText == "ｷｮｳﾊ")
        _ = session.handle(.up)
        #expect(session.candidateSelection?.index == 1)
        #expect(session.markedText == "キョウハ")
        for _ in 0..<5 { _ = session.handle(.space(shift: false)) }
        #expect(session.candidateSelection?.index == 1)
        #expect(session.markedText == "キョウハ")
        #expect(session.handle(.enter).update.commit == "キョウハ")
    }

    @Test(arguments: [
        (ScriptTransform.halfWidthAlphanumeric, 4, ["kyouha", "KYOUHA", "Kyouha", "kyouha", "KYOUHA"]),
        (.fullWidthAlphanumeric, 3, ["ｋｙｏｕｈａ", "ＫＹＯＵＨＡ", "Ｋｙｏｕｈａ", "ｋｙｏｕｈａ", "ＫＹＯＵＨＡ"]),
    ])
    func alphanumericCyclesOnlyWhenItsRowIsAlreadySelected(transform: ScriptTransform, index: Int, expected: [String]) {
        var session = InputSession(correctsTypos: { false })
        type("kyouha", into: &session)
        _ = session.handle(.transform(.katakana))
        for candidate in expected {
            _ = session.handle(.transform(transform))
            #expect(session.candidateSelection?.index == index)
            #expect(session.candidateSelection?.candidates.count == 5)
            #expect(session.markedText == candidate)
        }
        let candidates = session.candidateSelection?.candidates
        _ = session.handle(.transform(.katakana))
        #expect(session.candidateSelection?.index == 1)
        #expect(session.markedText == "キョウハ")
        _ = session.handle(.transform(transform))
        #expect(session.candidateSelection?.index == index)
        #expect(session.candidateSelection?.candidates == candidates)
        #expect(session.markedText == expected.last)
    }

    @Test
    func transformKeepsFiveRowsWithDuplicateText() {
        var session = InputSession(correctsTypos: { false })
        type("123", into: &session)
        _ = session.handle(.transform(.katakana))
        #expect(session.candidateSelection?.candidates == ["123", "123", "123", "１２３", "123"])
        #expect(session.candidateSelection?.transformRowCount == 5)
        #expect(session.candidateSelection?.index == 1)
    }

    @Test(arguments: [(0, "きょうは"), (1, "キョウハ"), (2, "ｷｮｳﾊ"), (3, "ｋｙｏｕｈａ"), (4, "kyouha")])
    func mouseSelectsTransformRow(index: Int, expected: String) {
        var session = InputSession(correctsTypos: { false })
        type("kyouha", into: &session)
        _ = session.handle(.transform(.katakana))
        let update = session.selectCandidate(at: index, generation: session.candidateGeneration)
        #expect(update != nil)
        #expect(update?.commit == nil)
        #expect(session.candidateSelection?.index == index)
        #expect(session.markedText == expected)
        #expect(session.handle(.enter).update.commit == expected)
    }

    @Test
    func enterCommitsFullWidthSymbolWithoutConversion() {
        var session = InputSession(correctsTypos: { false })
        let typed = session.handle(.character("?"))
        #expect(typed.handled)
        #expect(typed.update.commit == nil)
        #expect(session.markedText == "？")
        #expect(session.handle(.enter).update.commit == "？")
        #expect(session.markedText.isEmpty)
    }

    @Test
    func charactersStayMarkedUntilEnter() {
        var session = InputSession(correctsTypos: { false })
        for character in "kana" {
            let result = session.handle(.character(character))
            #expect(result.handled)
            #expect(result.update.commit == nil)
            #expect(result.update.refreshMarkedText)
        }
        #expect(session.markedText == "かな")
        let result = session.handle(.enter)
        #expect(result.handled)
        #expect(result.update.commit == "かな")
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
        type("a", into: &session)
        #expect(session.markedText == "あ")
    }

    @Test
    func backspaceRemovesPendingThenKana() {
        var session = InputSession(correctsTypos: { false })
        type("kaky", into: &session)
        for expected in ["かk", "か", ""] {
            let result = session.handle(.backspace)
            #expect(result.handled)
            #expect(result.update.commit == nil)
            #expect(result.update.refreshMarkedText)
            #expect(session.markedText == expected)
        }
        #expect(!session.handle(.backspace).handled)
    }

    @Test
    func backspaceRemovesOneComposedCharacter() {
        var session = InputSession(correctsTypos: { false })
        type("kya", into: &session)
        #expect(session.handle(.backspace).handled)
        #expect(session.markedText == "き")
    }

    @Test
    func appendAfterBackspaceResumesTrailingRomaji() {
        var session = InputSession(correctsTypos: { false })
        type("chokp", into: &session)
        #expect(session.markedText == "ちょkp")
        let deleted = session.handle(.backspace)
        #expect(deleted.handled)
        #expect(deleted.update.commit == nil)
        #expect(deleted.update.refreshMarkedText)
        #expect(session.markedText == "ちょk")
        let appended = session.handle(.character("u"))
        #expect(appended.handled)
        #expect(appended.update.commit == nil)
        #expect(appended.update.refreshMarkedText)
        #expect(session.markedText == "ちょく")
        let committed = session.handle(.enter)
        #expect(committed.handled)
        #expect(committed.update.commit == "ちょく")
        #expect(committed.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [("kan", "かん"), ("n", "ん"), ("ky", "ky"), ("kony", "こんy")])
    func enterFlushesPending(input: String, expected: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let result = session.handle(.enter)
        #expect(result.handled)
        #expect(result.update.commit == expected)
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: ["kana", "ky", "n"])
    func escapeDiscardsComposition(input: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let result = session.handle(.escape)
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [Key.enter, .backspace, .escape, .space(shift: false), .up, .down, .left(shift: false), .right(shift: false), .left(shift: true), .right(shift: true), .other])
    func idleKeysPassThrough(key: Key) {
        var session = InputSession(correctsTypos: { false })
        let result = session.handle(key)
        #expect(!result.handled)
        #expect(result.update.commit == nil)
        #expect(!result.update.refreshMarkedText)
        #expect(result.effect == nil)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [("ka", "か"), ("ky", "ky"), ("n", "ん"), ("kan", "かん")])
    func plainSpaceFlushesReadingWithoutCommitting(input: String, reading: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let before = session.markedText
        let result = session.handle(.space(shift: false))
        #expect(result.handled)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText == (before != reading))
        #expect(session.markedText == reading)
    }

    @Test(arguments: [
        ("Claude", false, "Code", "Claude Code"),
        ("Claude", true, "Code", "Claude Code"),
        ("HELLO", true, "WORLD", "HELLO WORLD"),
        ("kyouhaC", false, "", "きょうはC "),
        ("kyouhaC", true, "", "きょうはC "),
    ])
    func spaceKeepsAlphabetComposition(input: String, shift: Bool, continuation: String, expected: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let before = session.markedText
        let result = session.handle(.space(shift: shift))
        #expect(result.handled)
        #expect(result.effect == nil)
        #expect(result.update.commit == nil)
        #expect(result.update.refreshMarkedText)
        #expect(session.stateKind == "composing")
        #expect(session.markedText == before + " ")
        type(continuation, into: &session)
        #expect(session.markedText == expected)
        let committed = session.handle(.enter)
        #expect(committed.handled)
        #expect(committed.update.commit == expected)
        #expect(session.markedText.isEmpty)
    }

    @Test
    func plainSpaceStartsConversionAfterDeletingUppercase() {
        var session = InputSession(correctsTypos: { false })
        type("aBc", into: &session)
        _ = session.handle(.backspace)
        _ = session.handle(.backspace)
        let result = session.handle(.space(shift: false))
        #expect(session.stateKind == "converting")
        #expect(result.effect == .requestConversion(id: 1, reading: "あ", segmentation: .automatic, context: ""))
    }

    @Test(arguments: [Key.enter, .escape])
    func alphabetCompositionResetsAfterEnterOrEscape(key: Key) {
        var session = InputSession(correctsTypos: { false })
        type("Claude", into: &session)
        _ = session.handle(key)
        type("ka", into: &session)
        #expect(session.markedText == "か")
    }

    @Test(arguments: [
        (.escape, nil, "", true),
        (.left(shift: false), "Claude", "", false),
        (.other, "Claude", "", false),
        (.backspace, nil, "Claud", true),
    ] as [(Key, String?, String, Bool)])
    func alphabetCompositionPreservesOtherKeyBehavior(key: Key, commit: String?, markedText: String, handled: Bool) {
        var session = InputSession(correctsTypos: { false })
        type("Claude", into: &session)
        let result = session.handle(key)
        #expect(result.update.commit == commit)
        #expect(session.markedText == markedText)
        #expect(result.handled == handled)
    }

    @Test(arguments: [
        nil,
        [ConversionSegment(reading: "ちょk", candidates: ["候補"])],
        [
            ConversionSegment(reading: "ちょ", candidates: ["候"]),
            ConversionSegment(reading: "k", candidates: ["補"]),
        ],
    ] as [[ConversionSegment]?])
    func cancelledConversionResumesTrailingRomaji(segments: [ConversionSegment]?) {
        var session = InputSession(correctsTypos: { false })
        type("chok", into: &session)
        #expect(session.markedText == "ちょk")
        let conversion = session.handle(.space(shift: false))
        #expect(conversion.effect == .requestConversion(id: 1, reading: "ちょk", segmentation: .automatic, context: ""))
        #expect(conversion.update.commit == nil)
        if let segments {
            _ = session.receiveConversion(id: 1, result: .success(ConversionResult(segments: segments)))
            #expect(session.stateKind == "selecting")
            #expect(session.markedText == "候補")
        } else {
            #expect(session.stateKind == "converting")
        }
        let cancellation = session.handle(.escape)
        #expect(cancellation.handled)
        #expect(cancellation.update.commit == nil)
        #expect(session.stateKind == "composing")
        #expect(session.candidateSelection == nil)
        #expect(session.markedText == "ちょk")
        let appended = session.handle(.character("u"))
        #expect(appended.handled)
        #expect(appended.update.commit == nil)
        #expect(appended.update.refreshMarkedText)
        #expect(session.markedText == "ちょく")
        #expect(session.handle(.enter).update.commit == "ちょく")
    }

    @Test
    func printableDuringConversionCommitsReadingAndStartsNewComposition() {
        var session = InputSession(correctsTypos: { false })
        type("kana", into: &session)
        _ = session.handle(.space(shift: false))
        let result = session.handle(.character("k"))
        #expect(result.handled)
        #expect(result.update.commit == "かな")
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText == "k")
    }

    @Test(arguments: [("", ""), ("ka", "か"), ("kan", "かん"), ("ky", "ky"), ("kony", "こんy")])
    func shiftSpaceCommitsFullWidthSpace(input: String, expectedPrefix: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let result = session.handle(.space(shift: true))
        #expect(result.handled)
        #expect(result.update.commit == expectedPrefix + "\u{3000}")
        #expect(result.update.refreshMarkedText == !input.isEmpty)
        #expect(result.update.commit?.unicodeScalars.last?.value == 0x3000)
        #expect(InputSession.fullWidthSpace.unicodeScalars.map(\.value) == [0x3000])
        #expect(session.markedText.isEmpty)
    }

    @Test
    func consecutiveShiftSpacesArePreserved() {
        var session = InputSession(correctsTypos: { false })
        let first = session.handle(.space(shift: true)).update.commit
        let second = session.handle(.space(shift: true)).update.commit
        #expect(first == "\u{3000}")
        #expect(second == "\u{3000}")
        #expect(!session.handle(.space(shift: false)).handled)
    }

    @Test(arguments: [
        (UInt16(0), "a" as String?, false),
        (49, " ", false), (49, " ", true),
        (36, "\r", false), (76, "\u{3}", false),
        (51, "\u{7F}", false), (53, "\u{1B}", false), (123, nil, false),
    ])
    func commandLikeModifiersCommitAndPassThrough(keyCode: UInt16, characters: String?, shift: Bool) {
        let key = Key(keyCode: keyCode, characters: characters, charactersIgnoringModifiers: characters,
                      shift: shift, control: false, commandOrOption: true)
        var session = InputSession(correctsTypos: { false })
        type("kan", into: &session)
        let result = session.handle(key)
        #expect(!result.handled)
        #expect(result.update.commit == "かん")
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
        let idleResult = session.handle(key)
        #expect(!idleResult.handled)
        #expect(idleResult.update.commit == nil)
        #expect(!idleResult.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test
    func otherKeyCommitsAndPassesThrough() {
        var session = InputSession(correctsTypos: { false })
        type("kan", into: &session)
        let result = session.handle(.other)
        #expect(!result.handled)
        #expect(result.update.commit == "かん")
        #expect(result.update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [("ka", "か"), ("kan", "かん"), ("ky", "ky"), ("kony", "こんy")])
    func commitCompositionFlushesAndClears(input: String, expected: String) {
        var session = InputSession(correctsTypos: { false })
        type(input, into: &session)
        let update: InputUpdate = session.commitComposition()
        #expect(update.commit == expected)
        #expect(update.refreshMarkedText)
        #expect(session.markedText.isEmpty)
        let secondUpdate: InputUpdate = session.commitComposition()
        #expect(secondUpdate.commit == nil)
        #expect(!secondUpdate.refreshMarkedText)
    }

    private func type(_ input: String, into session: inout InputSession) {
        input.forEach { _ = session.handle(.character($0)) }
    }
}
