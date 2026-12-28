import Testing
@testable import CalliopeCore

struct InputSessionTests {
    @Test
    func charactersStayMarkedUntilEnter() {
        var session = InputSession()
        for character in "kana" {
            let result = session.handle(.character(character))
            #expect(result.handled)
            #expect(result.commit == nil)
            #expect(result.refreshMarkedText)
            #expect(result.update.commit == nil)
            #expect(result.update.refreshMarkedText)
        }
        #expect(session.markedText == "かな")
        let result = session.handle(.enter)
        #expect(result.handled)
        #expect(result.commit == "かな")
        #expect(result.update.commit == "かな")
        #expect(result.refreshMarkedText)
        #expect(session.markedText.isEmpty)
        type("a", into: &session)
        #expect(session.markedText == "あ")
    }

    @Test
    func backspaceRemovesPendingThenKana() {
        var session = InputSession()
        type("kaky", into: &session)
        for expected in ["かk", "か", ""] {
            let result = session.handle(.backspace)
            #expect(result.handled)
            #expect(result.commit == nil)
            #expect(result.refreshMarkedText)
            #expect(session.markedText == expected)
        }
        #expect(!session.handle(.backspace).handled)
    }

    @Test
    func backspaceRemovesOneComposedCharacter() {
        var session = InputSession()
        type("kya", into: &session)
        #expect(session.handle(.backspace).handled)
        #expect(session.markedText == "き")
    }

    @Test(arguments: [("kan", "かん"), ("n", "ん"), ("ky", "ky"), ("kony", "こんy")])
    func enterFlushesPending(input: String, expected: String) {
        var session = InputSession()
        type(input, into: &session)
        let result = session.handle(.enter)
        #expect(result.handled)
        #expect(result.commit == expected)
        #expect(result.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: ["kana", "ky", "n"])
    func escapeDiscardsComposition(input: String) {
        var session = InputSession()
        type(input, into: &session)
        let result = session.handle(.escape)
        #expect(result.handled)
        #expect(result.commit == nil)
        #expect(result.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [Key.enter, .backspace, .escape, .space(shift: false), .up, .down, .other])
    func idleKeysPassThrough(key: Key) {
        var session = InputSession()
        let result = session.handle(key)
        #expect(!result.handled)
        #expect(result.commit == nil)
        #expect(!result.refreshMarkedText)
        #expect(result.effect == nil)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [("ka", "か"), ("ky", "ky"), ("n", "ん"), ("kan", "かん")])
    func plainSpaceFlushesReadingWithoutCommitting(input: String, reading: String) {
        var session = InputSession()
        type(input, into: &session)
        let before = session.markedText
        let result = session.handle(.space(shift: false))
        #expect(result.handled)
        #expect(result.commit == nil)
        #expect(result.refreshMarkedText == (before != reading))
        #expect(session.markedText == reading)
    }

    @Test
    func printableDuringConversionCommitsReadingAndStartsNewComposition() {
        var session = InputSession()
        type("kana", into: &session)
        _ = session.handle(.space(shift: false))
        let result = session.handle(.character("k"))
        #expect(result.handled)
        #expect(result.commit == "かな")
        #expect(result.refreshMarkedText)
        #expect(session.markedText == "k")
    }

    @Test(arguments: [("", ""), ("ka", "か"), ("kan", "かん"), ("ky", "ky"), ("kony", "こんy")])
    func shiftSpaceCommitsFullWidthSpace(input: String, expectedPrefix: String) {
        var session = InputSession()
        type(input, into: &session)
        let result = session.handle(.space(shift: true))
        #expect(result.handled)
        #expect(result.commit == expectedPrefix + "\u{3000}")
        #expect(result.refreshMarkedText == !input.isEmpty)
        #expect(result.commit?.unicodeScalars.last?.value == 0x3000)
        #expect(InputSession.fullWidthSpace.unicodeScalars.map(\.value) == [0x3000])
        #expect(session.markedText.isEmpty)
    }

    @Test
    func consecutiveShiftSpacesArePreserved() {
        var session = InputSession()
        let first = session.handle(.space(shift: true)).commit
        let second = session.handle(.space(shift: true)).commit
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
        let key = Key(keyCode: keyCode, characters: characters, shift: shift, commandLike: true)
        var session = InputSession()
        type("kan", into: &session)
        let result = session.handle(key)
        #expect(!result.handled)
        #expect(result.commit == "かん")
        #expect(result.refreshMarkedText)
        #expect(session.markedText.isEmpty)
        let idleResult = session.handle(key)
        #expect(!idleResult.handled)
        #expect(idleResult.commit == nil)
        #expect(!idleResult.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test
    func otherKeyCommitsAndPassesThrough() {
        var session = InputSession()
        type("kan", into: &session)
        let result = session.handle(.other)
        #expect(!result.handled)
        #expect(result.commit == "かん")
        #expect(result.refreshMarkedText)
        #expect(session.markedText.isEmpty)
    }

    @Test(arguments: [("ka", "か"), ("kan", "かん"), ("ky", "ky"), ("kony", "こんy")])
    func commitCompositionFlushesAndClears(input: String, expected: String) {
        var session = InputSession()
        type(input, into: &session)
        let result = session.commitComposition()
        #expect(!result.handled)
        #expect(result.commit == expected)
        #expect(result.refreshMarkedText)
        #expect(session.markedText.isEmpty)
        let secondResult = session.commitComposition()
        #expect(!secondResult.handled)
        #expect(secondResult.commit == nil)
        #expect(!secondResult.refreshMarkedText)
    }

    private func type(_ input: String, into session: inout InputSession) {
        input.forEach { _ = session.handle(.character($0)) }
    }
}
