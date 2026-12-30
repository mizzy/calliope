import Testing
@testable import CalliopeCore

struct UserDictionaryDisplayTextTests {
    @Test
    func marksOnlyReplacedFullWidthSpacesUsingUTF16Offsets() {
        let display = userDictionaryDisplayText("😀□　\t\r\n後　か\u{3099}")
        #expect(display.text.unicodeScalars.elementsEqual("😀□□⇥⏎後□か\u{3099}".unicodeScalars))
        #expect(display.spacePlaceholderRanges == [3..<4, 7..<8])
        #expect(userDictionaryDisplayText("□  ").spacePlaceholderRanges.isEmpty)
        #expect(userDictionaryDisplayText("").text.isEmpty)
    }

    @Test(arguments: [
        ("/Users/example/Library/辞書.tsv", "/Users/example", "~/Library/辞書.tsv"),
        ("/Users/example2/辞書.tsv", "/Users/example", "/Users/example2/辞書.tsv"),
        ("/tmp/辞書.tsv", "/Users/example", "/tmp/辞書.tsv"),
        ("relative/辞書.tsv", "/Users/example", "relative/辞書.tsv"),
        ("/Users/example", "/Users/example", "~"),
    ])
    func abbreviatesOnlyPathsUnderHome(path: String, home: String, expected: String) {
        #expect(userDictionaryDisplayPath(path, homeDirectory: home) == expected)
    }

    @Test(arguments: [30, 1_000])
    func previewsTruncateOnlyBeyondLimitWithoutSplittingCharacters(limit: Int) {
        for character in ["か\u{3099}", "👩‍💻", "□"] {
            let exact = String(repeating: character, count: limit)
            #expect(userDictionaryPreviewText(exact, limit: limit).unicodeScalars.elementsEqual(exact.unicodeScalars))
            let longer = exact + character
            #expect(userDictionaryPreviewText(longer, limit: limit).unicodeScalars.elementsEqual((exact + "…").unicodeScalars))
        }
        #expect(userDictionaryPreviewText("", limit: limit).isEmpty)
    }

}
