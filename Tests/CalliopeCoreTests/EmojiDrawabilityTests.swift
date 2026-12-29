import Foundation
import Testing
@testable import CalliopeCore

struct EmojiDrawabilityTests {
    @Test(arguments: [
        ("🍣", true),
        ("👨‍❤️‍👨", true),
        ("🇯🇵", true),
        ("1️⃣", true),
        ("☺️", true),
        ("〰️", true),
        ("\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}", true),
        ("👩‍💻", true),
        ("", false),
        ("寿司", false),
        ("🍣\u{200D}🍺", false),
        ("\u{1F1FF}\u{1F1FF}", false),
        ("\u{1FFFD}", false),
    ])
    func recognizesEmojiDrawabilityConsistently(emoji: String, expected: Bool) {
        let drawability = EmojiDrawability()
        #expect(drawability.isDrawable(emoji) == expected)
        #expect(drawability.isDrawable(emoji) == expected)
    }

    @Test
    func concurrentChecksReturnSameAnswer() {
        let drawability = EmojiDrawability()
        let examples = [("🍣", true), ("👩‍💻", true), ("寿司", false), ("", false)]
        DispatchQueue.concurrentPerform(iterations: 100) { index in
            let (emoji, expected) = examples[index % examples.count]
            #expect(drawability.isDrawable(emoji) == expected)
        }
    }

    @Test(.enabled(
        if: ProcessInfo.processInfo.environment["CALLIOPE_EMOJI_DATA_PATH"] != nil,
        "CALLIOPE_EMOJI_DATA_PATHが未設定です。make testで実行します。"
    ))
    func recognizesAllEmojiThroughVersion13FromRealData() throws {
        let path = try #require(ProcessInfo.processInfo.environment["CALLIOPE_EMOJI_DATA_PATH"])
        let data = try String(contentsOfFile: path, encoding: .utf8)
        let drawability = EmojiDrawability()
        var checked = 0
        for line in data.split(separator: "\n") where !line.hasPrefix("#") {
            let columns = line.split(separator: "\t", omittingEmptySubsequences: false)
            try #require(columns.count >= 7)
            let version = try #require(Double(columns[6].dropFirst()))
            if version <= 13.0 {
                #expect(drawability.isDrawable(String(columns[1])), "\(columns[1])（\(columns[6])）を描画できない")
                checked += 1
            }
        }
        #expect(checked >= 1000)
    }
}
