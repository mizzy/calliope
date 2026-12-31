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

    @Test(arguments: Array("0123456789").map { "aiue\($0)ka" } + [
        "10punmattekudasai", "kaigiha15jikaradesu", "2026nen12gatsu31nichi",
    ])
    func skipsAsciiDigits(input: String) {
        #expect(typoAlternatives(for: reading(input)).isEmpty)
    }

    @Test(arguments: ["aiueltsy", String(repeating: "qrtps", count: 8)])
    func skipsMoreThanThreeRemainingAsciiLetters(input: String) {
        let original = reading(input)
        #expect(original.text.filter { $0.isASCII && $0.isLetter }.count > 3)
        #expect(typoAlternatives(for: original).isEmpty)
    }

    @Test
    func stillCorrectsThreeRemainingAsciiLetters() {
        let original = reading("aiuelty")
        #expect(original.text.filter { $0.isASCII && $0.isLetter }.count == 3)
        #expect(typoAlternatives(for: original).contains { $0.text == "あいうえっ" })
    }

    @Test(arguments: ["onegia,.!?shimasu", ",.!?aiue", "aiue,.!?", "aiue'ka"])
    func preservesPunctuation(input: String) {
        let original = reading(input)
        let alternatives = typoAlternatives(for: original)
        let punctuation: (String) -> String = { String($0.filter { $0.isPunctuation || $0.isSymbol }) }
        #expect(!alternatives.isEmpty)
        for alternative in alternatives {
            #expect(punctuation(alternative.typed) == punctuation(input))
            #expect(punctuation(alternative.text) == punctuation(original.text))
        }
        #expect(!alternatives.contains { $0.text == "あいうえんか" })
    }

    @Test(arguments: [("ariatou", "arigatou", "ありがとう"), ("hajimemahite", "hajimemashite", "はじめまして")])
    func insertsMissingConsonants(input: String, typed: String, expected: String) {
        #expect(typoAlternatives(for: reading(input)).contains {
            $0.text == expected && $0.typed == typed && $0.typoKind == .other
        })
    }

    @Test(arguments: ["naga-i", "mi-nnnade", "su-go-i"])
    func preservesProlongedSoundMarkCount(input: String) {
        let original = reading(input)
        let count = original.text.filter { $0 == "ー" }.count
        #expect(count > 0)
        let alternatives = typoAlternatives(for: original)
        #expect(!alternatives.isEmpty)
        let changed = alternatives.map(\.text).filter { $0.filter { $0 == "ー" }.count != count }
        #expect(changed.isEmpty)
    }

    @Test
    func dashCanStillSwapWithoutLosingProlongedSoundMark() {
        #expect(typoAlternatives(for: reading("naga-i")).contains {
            $0.typed == "nagai-" && $0.text == "ながいー" && $0.typoKind == .swap
        })
    }

    @Test(arguments: [
        ("jikangatarimasen", "じかんがありません", TypedReading.TypoKind.other),
        ("okanehatarimasuka", "おかねはありますか", .other),
        ("nandemokuemasu", "なんでもうけます", .swap),
        ("mizumoharimasen", "みずもありません", .other),
        ("mizumoharimasen", "みずもはいりません", .other),
        ("koppuhawarimasen", "こっぷはありません", .other),
    ])
    func includesCompetingVerbReadingsInTheirEditGroups(input: String, text: String, kind: TypedReading.TypoKind) {
        #expect(typoAlternatives(for: reading(input)).contains { $0.text == text && $0.typoKind == kind })
    }

    @Test(arguments: [
        ("aiu-e", "aii-e"), // 隣のキーへの置換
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
