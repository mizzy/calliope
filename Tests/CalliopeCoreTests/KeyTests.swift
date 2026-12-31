import Testing
@testable import CalliopeCore

struct KeyTests {
    @Test(arguments: [
        (UInt16(97), ScriptTransform.hiragana), (98, .katakana),
        (100, .halfWidthKatakana), (101, .fullWidthAlphanumeric), (109, .halfWidthAlphanumeric),
    ], [(false, false), (true, false), (false, true), (true, true)])
    func mapsFunctionKeys(event: (UInt16, ScriptTransform), modifiers: (Bool, Bool)) {
        let (control, commandOrOption) = modifiers
        let key = Key(keyCode: event.0, characters: nil, charactersIgnoringModifiers: nil,
                      shift: true, control: control, commandOrOption: commandOrOption)
        #expect(key == (control || commandOrOption ? .other : .transform(event.1)))
    }

    @Test(arguments: [
        ("j", Key.transform(.hiragana)), ("J", .transform(.hiragana)),
        ("k", .transform(.katakana)), ("l", .transform(.fullWidthAlphanumeric)),
        (";", .transform(.halfWidthKatakana)), (":", .transform(.halfWidthAlphanumeric)),
        ("'", .transform(.halfWidthAlphanumeric)),
        ("a", .other), (nil, .other),
    ] as [(String?, Key)], [false, true])
    func mapsControlShortcuts(event: (String?, Key), commandOrOption: Bool) {
        let key = Key(keyCode: 0, characters: "\u{A}", charactersIgnoringModifiers: event.0,
                      shift: event.0 == ":", control: true, commandOrOption: commandOrOption)
        #expect(key == (commandOrOption ? .other : event.1))
    }

    @Test
    func letterWithoutControlRemainsCharacter() {
        let key = Key(keyCode: 38, characters: "J", charactersIgnoringModifiers: "j",
                      shift: true, control: false, commandOrOption: false)
        #expect(key == .character("J"))
    }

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
    ], [(false, false), (true, false), (false, true), (true, true)])
    func mapsEvents(event: (UInt16, String?, Bool, Key), modifiers: (Bool, Bool)) {
        let (keyCode, characters, shift, expected) = event
        let (control, commandOrOption) = modifiers
        let key = Key(keyCode: keyCode, characters: characters, charactersIgnoringModifiers: characters,
                      shift: shift, control: control, commandOrOption: commandOrOption)
        let modified = commandOrOption ? Key.other : (control && keyCode == 51 ? .forget : .other)
        #expect(key == (control || commandOrOption ? modified : expected))
    }
}
