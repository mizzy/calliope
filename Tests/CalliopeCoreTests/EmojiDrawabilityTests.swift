import Testing
@testable import CalliopeCore

struct EmojiDrawabilityTests {
    @Test(arguments: [
        ("🍣", true),
        ("👨‍❤️‍👨", true),
        ("🇯🇵", true),
        ("🍣\u{200D}🍺", false),
        ("\u{1F1FF}\u{1F1FF}", false),
        ("\u{1FFFD}", false),
        ("\u{E000}", false),
    ])
    func recognizesAndCachesEmojiDrawability(emoji: String, expected: Bool) {
        let drawability = EmojiDrawability()
        #expect(drawability.isDrawable(emoji) == expected)
        #expect(drawability.isDrawable(emoji) == expected)
    }
}
