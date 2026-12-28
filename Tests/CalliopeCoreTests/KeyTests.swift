import Testing
@testable import CalliopeCore

struct KeyTests {
    @Test(arguments: [
        (UInt16(49), " " as String?, false, Key.space(shift: false)),
        (49, " ", true, .space(shift: true)),
        (36, "\r", false, .enter),
        (76, "\u{3}", false, .enter),
        (51, "\u{7F}", false, .backspace),
        (53, "\u{1B}", false, .escape),
        (125, "\u{F701}", false, .down),
        (126, "\u{F700}", false, .up),
        (125, nil, true, .down),
        (126, nil, true, .up),
        (123, "\u{F702}", false, .left(shift: false)),
        (124, "\u{F703}", false, .right(shift: false)),
        (123, nil, true, .left(shift: true)),
        (124, nil, true, .right(shift: true)),
        (0, "a", false, .character("a")),
        (0, "A", true, .character("A")),
        (0, "!", false, .character("!")),
        (0, "~", false, .character("~")),
        (0, nil, false, .other),
        (0, "", false, .other),
        (0, "ab", false, .other),
        (0, "\u{20}", false, .other),
        (0, "\u{7F}", false, .other),
        (0, "\t", false, .other),
        (0, "あ", false, .other),
        (0, "é", false, .other),
        (0, "e\u{301}", false, .other),
        (0, "🙂", false, .other),
    ], [false, true])
    func mapsEvents(event: (UInt16, String?, Bool, Key), commandLike: Bool) {
        let (keyCode, characters, shift, expected) = event
        let key = Key(keyCode: keyCode, characters: characters, shift: shift, commandLike: commandLike)
        #expect(key == (commandLike ? .other : expected))
    }
}
