import Testing
@testable import CalliopeCore

struct TypoAlternativesTests {
    @Test(arguments: [("onegiashimasu", "おねがいします"), ("arigtaou", "ありがとう")])
    func includesSingleSwap(input: String, expected: String) throws {
        let alternatives = typoAlternatives(for: reading(input))
        let corrected = try #require(alternatives.first { $0.text == expected })
        #expect(corrected.typoKind == .swap)
        #expect(reading(corrected.typed).text == expected)
        #expect(Set(alternatives.map(\.text)).count == alternatives.count)
    }

    @Test(arguments: ["Onegiashimasu", "kana", String(repeating: "a", count: 41)])
    func skipsIneligibleInput(input: String) {
        #expect(typoAlternatives(for: reading(input)).isEmpty)
    }

    @Test
    func acceptsFourKanaAndFortyTypedCharacters() {
        #expect(!typoAlternatives(for: reading("aiue")).isEmpty)
        #expect(!typoAlternatives(for: reading(String(repeating: "ka", count: 20))).isEmpty)
    }

    @Test
    func skipsReadingChangedByEditing() {
        var value = reading("onegiashimasu")
        value.chunks[0].text = "あ"
        #expect(typoAlternatives(for: value).isEmpty)
    }

    @Test(arguments: ["onegia12,.!?shimasu", "12,.!?aiue", "aiue12,.!?"])
    func preservesDigitsAndPunctuation(input: String) {
        let alternatives = typoAlternatives(for: reading(input))
        #expect(!alternatives.isEmpty)
        for alternative in alternatives {
            #expect(alternative.typed.filter { $0.isNumber || ($0.isPunctuation && $0 != "-") }
                == input.filter { $0.isNumber || ($0.isPunctuation && $0 != "-") })
        }
    }

    @Test(arguments: [
        ("aiu-e", "aiupe"), // 隣のキーへの置換
        ("aiueo", "aiue"), // 削除
        ("aiue", "kaiue"), // 先頭への挿入
        ("aiue", "aiueo"), // 末尾への挿入
    ])
    func includesOtherSingleEdits(input: String, typed: String) {
        #expect(typoAlternatives(for: reading(input)).contains { $0.typed == typed && $0.typoKind == .other })
    }

    @Test(arguments: ["aiue", "nnaiue", "urlwookuru", "arigtaou"])
    func filtersInvalidAndUnchangedReadings(input: String) {
        let original = reading(input)
        let alternatives = typoAlternatives(for: original)
        for alternative in alternatives {
            #expect(!alternative.text.isEmpty)
            #expect(!alternative.text.contains { $0.isASCII && $0.isLetter })
            #expect(!["っ", "ん", "ー"].contains(alternative.text.first))
            #expect(alternative.text != original.text)
        }
        #expect(alternatives == typoAlternatives(for: original))
    }

    private func reading(_ typed: String) -> TypedReading {
        var converter = RomajiConverter()
        typed.forEach { converter.append($0) }
        return converter.flush()
    }
}
