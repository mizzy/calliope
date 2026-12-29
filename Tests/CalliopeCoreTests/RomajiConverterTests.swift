import Testing
@testable import CalliopeCore

struct RomajiConverterTests {
    @Test
    func reverseRomajiPrefersLettersForN() {
        #expect(RomajiTable.romaji["ん"] == "nn")
        #expect(TypedReading.split("ん") == [.init(text: "ん", typed: "nn")])
    }

    @Test(arguments: [
        ("ぇ", "xe"), ("ょ", "xyo"), ("っ", "xtu"), ("ぁ", "xa"),
        ("き", "ki"), ("し", "si"), ("じ", "ji"), ("ー", "-"),
    ])
    func reverseRomajiUsesRepresentativeKeys(kana: String, expected: String) {
        #expect(RomajiTable.romaji[kana] == expected)
    }

    @Test
    func splitSmallKanaUsesXPrefixedKeys() {
        #expect(TypedReading.split("っぇ") == [
            .init(text: "っ", typed: "xtu"), .init(text: "ぇ", typed: "xe"),
        ])
    }

    @Test(arguments: [
        ("kyouha", "きょうは"), ("kka", "っか"),
        ("kanji", "かんじ"), ("kannji", "かんじ"),
        ("shi", "し"), ("si", "し"), ("n", "ん"), ("nn", "ん"), ("n'", "ん"), ("kan", "かん"),
        ("!", "！"), ("Claude", "Claude"), ("(Claude)", "(Claude)"),
        ("q1é🙂", "q1é🙂"),
    ])
    func flushPreservesTypedKeys(input: String, expected: String) {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        let reading = converter.flush()
        #expect(reading.text == expected)
        #expect(reading.typed(inScalarRange: 0..<reading.text.unicodeScalars.count) == input)
        #expect(converter.markedText.isEmpty)
    }

    @Test(arguments: [
        ("kyou", 0..<1, "ki"), ("kyou", 1..<2, "xyo"),
        ("kyou", 0..<2, "kyo"), ("kyou", 1..<3, "xyou"),
        ("kyou", 2..<3, "u"), ("kyou", 0..<0, ""),
        ("sha", 0..<1, "si"), ("ja", 0..<1, "ji"),
    ])
    func typedScalarRangesSplitOnlyIntersectingChunks(input: String, range: Range<Int>, expected: String) {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        #expect(converter.flush().typed(inScalarRange: range) == expected)
    }

    @Test(arguments: [(0..<2, "a\u{301}"), (2..<3, "🙂"), (0..<3, "original")])
    func typedScalarRangesUseScalarsAndPreserveUnmappedCharacters(range: Range<Int>, expected: String) {
        let reading = TypedReading(chunks: [.init(text: "a\u{301}🙂", typed: "original")])
        #expect(reading.typed(inScalarRange: range) == expected)
    }

    @Test(arguments: [("kyo", "き", "ki"), ("sha", "し", "si"), ("ja", "じ", "ji")])
    func backspaceSplitsChunkAndUsesShortestRomaji(input: String, expected: String, typed: String) {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        converter.backspace()
        let reading = converter.flush()
        #expect(reading.text == expected)
        #expect(reading.typed(inScalarRange: 0..<reading.text.unicodeScalars.count) == typed)
    }

    @Test
    func resumedTrailingRomajiPreservesTypedKeys() {
        var converter = RomajiConverter()
        "chokp".forEach { converter.append($0) }
        converter.backspace()
        converter.append("u")
        let reading = converter.flush()
        #expect(reading.text == "ちょく")
        #expect(reading.typed(inScalarRange: 0..<3) == "choku")
    }

    @Test(arguments: [
        ("aiueo", "あいうえお"),
        ("kakikukeko", "かきくけこ"),
        ("sashisuseso", "さしすせそ"),
        ("sasisuseso", "さしすせそ"),
        ("tachitsuteto", "たちつてと"),
        ("tatituteto", "たちつてと"),
        ("naninuneno", "なにぬねの"),
        ("hahifuheho", "はひふへほ"),
        ("hahihuheho", "はひふへほ"),
        ("mamimumemo", "まみむめも"),
        ("yayuyo", "やゆよ"),
        ("rarirurero", "らりるれろ"),
        ("wawo", "わを"),
        ("gagigugego", "がぎぐげご"),
        ("zajizuzezo", "ざじずぜぞ"),
        ("zazizuzezo", "ざじずぜぞ"),
        ("dadidudedo", "だぢづでど"),
        ("babibubebo", "ばびぶべぼ"),
        ("papipupepo", "ぱぴぷぺぽ"),
    ])
    func basicSyllables(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("kyakyukyo", "きゃきゅきょ"),
        ("shashusho", "しゃしゅしょ"),
        ("syasyusyo", "しゃしゅしょ"),
        ("chachucho", "ちゃちゅちょ"),
        ("tyatyutyo", "ちゃちゅちょ"),
        ("jajujo", "じゃじゅじょ"),
        ("jyajyujyo", "じゃじゅじょ"),
        ("zyazyuzyo", "じゃじゅじょ"),
        ("nyanyunyo", "にゃにゅにょ"),
        ("hyahyuhyo", "ひゃひゅひょ"),
        ("myamyumyo", "みゃみゅみょ"),
        ("ryaryuryo", "りゃりゅりょ"),
        ("gyagyugyo", "ぎゃぎゅぎょ"),
        ("dyadyudyo", "ぢゃぢゅぢょ"),
        ("byabyubyo", "びゃびゅびょ"),
        ("pyapyupyo", "ぴゃぴゅぴょ"),
        ("kye", "きぇ"), ("nye", "にぇ"), ("hye", "ひぇ"),
        ("mye", "みぇ"), ("rye", "りぇ"), ("gye", "ぎぇ"),
        ("bye", "びぇ"), ("pye", "ぴぇ"), ("dye", "ぢぇ"),
    ])
    func youon(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("fa", "ふぁ"), ("fi", "ふぃ"), ("fe", "ふぇ"), ("fo", "ふぉ"),
        ("she", "しぇ"), ("che", "ちぇ"), ("je", "じぇ"),
        ("thi", "てぃ"), ("dhi", "でぃ"),
        ("tha", "てゃ"), ("thu", "てゅ"), ("tho", "てょ"),
        ("dha", "でゃ"), ("dhu", "でゅ"), ("dho", "でょ"),
        ("va", "ゔぁ"), ("vi", "ゔぃ"), ("vu", "ゔ"), ("ve", "ゔぇ"), ("vo", "ゔぉ"),
        ("tsa", "つぁ"), ("tsi", "つぃ"), ("tse", "つぇ"), ("tso", "つぉ"),
        ("whi", "うぃ"), ("whe", "うぇ"),
        ("the", "てぇ"), ("dhe", "でぇ"), ("ye", "いぇ"),
        ("tye", "ちぇ"), ("sye", "しぇ"), ("zye", "じぇ"), ("jye", "じぇ"),
        ("chekku", "ちぇっく"), ("fairu", "ふぁいる"),
    ])
    func extendedSyllables(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("xaxixuxexo", "ぁぃぅぇぉ"),
        ("lalilulelo", "ぁぃぅぇぉ"),
        ("xtuxtsultultsu", "っっっっ"),
        ("xyaxyuxyo", "ゃゅょ"),
        ("lyalyulyo", "ゃゅょ"),
        ("xwalwa", "ゎゎ"),
        ("xkaxkelkalke", "ゕゖゕゖ"),
    ])
    func smallKana(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("kka", "っか"), ("tte", "って"), ("sshi", "っし"),
        ("ccha", "っちゃ"), ("kkka", "っっか"), ("nn", "ん"),
        ("matcha", "まっちゃ"),
    ])
    func doubledConsonants(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("nn", "ん"), ("n'", "ん"), ("n'a", "んあ"),
        ("kanji", "かんじ"), ("konnnichiha", "こんにちは"),
        ("kanya", "かにゃ"), ("na", "な"), ("nya", "にゃ"),
        ("nka", "んか"), ("nnna", "んな"),
        ("sumimasen.", "すみません。"), ("hon.", "ほん。"), ("hon,", "ほん、"),
        ("kan-", "かんー"), ("san1", "さん1"), ("n!", "ん！"),
        ("ny.", "んy。"), ("nyka", "んyか"),
    ])
    func nasalRules(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("-", "ー"), (",", "、"), (".", "。"), ("[", "「"), ("]", "」"),
        ("[ka],ko-.", "「か」、こー。"),
    ])
    func punctuation(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    private static let addedSymbols = (UInt32(0x21)...UInt32(0x7E)).compactMap { value -> Character? in
        let character = Character(UnicodeScalar(value)!)
        guard !character.isLetter, !character.isNumber, !"-.,[]".contains(character) else { return nil }
        return character
    }

    @Test(arguments: addedSymbols)
    func asciiSymbolsComposeImmediatelyAndDoNotProduceSokuon(symbol: Character) {
        #expect(Self.addedSymbols.count == 27)
        let value = UInt32(symbol.asciiValue!)
        let expected = String(UnicodeScalar(symbol == "~" ? 0x301C : value + 0xFEE0)!)
        var converter = RomajiConverter()
        converter.append(symbol)
        #expect(converter.markedText == expected)
        converter.append(symbol)
        #expect(converter.markedText == expected + expected)
        #expect(converter.flush().text == expected + expected)
        #expect(!RomajiTable.prefixes.contains(String(symbol)))
    }

    @Test(arguments: RomajiTable.kana.keys.filter { key in
        guard key.count == 1, let character = key.first, character.isASCII else { return false }
        return character.isPunctuation || character.isSymbol
    }.sorted())
    func asciiSymbolsRestoreFullwidthAfterBackspace(symbol: String) {
        let character = symbol.first!
        let fullwidth = RomajiTable.kana[symbol]!
        var converter = RomajiConverter()
        converter.append(character)
        converter.append("C")
        let expected = RomajiTable.symbolsKeptFullwidth.contains(character) ? fullwidth : symbol
        #expect(converter.markedText == expected + "C")
        converter.backspace()
        #expect(converter.markedText == fullwidth)
    }

    @Test(arguments: [
        ("0123456789", "0123456789"), ("ABCXYZ", "ABCXYZ"),
        ("Ka2!", "Ka2!"), ("q", "q"), ("k1a", "k1あ"),
        ("Calliope", "Calliope"), ("Calliope-1.0!", "Calliope-1.0!"),
        ("kyouhaCalliope", "きょうはCalliope"), ("nAn", "んAn"),
        ("(Claude)", "(Claude)"), ("[Calliope]", "[Calliope]"),
        ("\"Hello\"", "\"Hello\""), ("@Claude", "@Claude"), ("~/Library", "~/Library"),
        ("kyouha(Claude)", "きょうは(Claude)"),
        ("[kyou]Claude", "「きょう」Claude"), ("(warai)(Claude)", "（わらい）(Claude)"),
        ("\"kyou\"C", "＂きょう\"C"),
        ("desu.Claude", "です。Claude"), ("ko-hi-C", "こーひーC"),
        ("sugoi!C", "すごい！C"), ("desu.(Claude)", "です。(Claude)"),
        ("(.C", "（。C"), ("(,C", "（、C"), ("(?C", "（？C"),
        ("()C", "（）C"), ("(]C", "（」C"),
        ("(}C", "（｝C"), ("(>C", "（＞C"),
        ("(1C", "（1C"), ("(aC", "（あC"), ("(kC", "（kC"),
    ])
    func passthrough(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [("kza", "kざ"), ("shka", "shか"), ("kya!", "きゃ！"), ("kA", "kA")])
    func brokenSequences(input: String, expected: String) {
        #expect(convert(input) == expected)
    }

    @Test(arguments: [
        ("kanya", ["k", "か", "かn", "かny", "かにゃ"]),
        ("tcha", ["t", "tc", "っch", "っちゃ"]),
        ("k?", ["k", "k？"]),
        ("n?", ["n", "ん？"]),
        ("nn!", ["n", "ん", "ん！"]),
        ("'", ["＇"]),
        ("a'", ["あ", "あ＇"]),
        ("k'", ["k", "k＇"]),
        ("n'", ["n", "ん"]),
        ("nn'", ["n", "ん", "ん＇"]),
        ("n''", ["n", "ん", "ん＇"]),
        ("kza", ["k", "kz", "kざ"]),
        ("kstu", ["k", "ks", "kst", "ksつ"]),
        ("nypa", ["n", "ny", "んyp", "んyぱ"]),
        ("kkyp", ["k", "っk", "っky", "っkyp"]),
        ("xtsp", ["x", "xt", "xts", "xtsp"]),
        ("ttcha", ["t", "っt", "っtc", "っっch", "っっちゃ"]),
        ("nka", ["n", "んk", "んか"]),
        ("kna", ["k", "kn", "kな"]),
        ("xka", ["x", "xk", "ゕ"]),
        ("shka", ["s", "sh", "shk", "shか"]),
        ("kya!", ["k", "ky", "きゃ", "きゃ！"]),
        ("kA", ["k", "kA"]),
        ("[(C", ["「", "「（", "[(C"]),
        ("Ka2!", ["K", "Ka", "Ka2", "Ka2!"]),
        ("k1a", ["k", "k1", "k1あ"]),
        ("q", ["q"]),
        ("qa", ["q", "qあ"]),
        ("n'a", ["n", "ん", "んあ"]),
        ("tchi", ["t", "tc", "っch", "っち"]),
        ("kka", ["k", "っk", "っか"]),
        ("konnnichiha,kza!", [
            "k", "こ", "こn", "こん", "こんn", "こんに", "こんにc", "こんにch",
            "こんにち", "こんにちh", "こんにちは", "こんにちは、", "こんにちは、k",
            "こんにちは、kz", "こんにちは、kざ", "こんにちは、kざ！",
        ]),
        ("shkakstuxka.", [
            "s", "sh", "shk", "shか", "shかk", "shかks", "shかkst", "shかksつ",
            "shかksつx", "shかksつxk", "shかksつゕ", "shかksつゕ。",
        ]),
    ])
    func incrementalComposition(input: String, expected: [String]) {
        #expect(input.count == expected.count)
        var converter = RomajiConverter()
        for (character, expected) in zip(input, expected) {
            converter.append(character)
            #expect(converter.markedText == expected)
        }
    }

    @Test(arguments: [
        ("shy", "shy", ["sh"], "a", "しゃ"),
        ("shyp", "shyp", ["shy", "sh"], "i", "し"),
        ("chy", "chy", ["ch"], "o", "ちょ"),
        ("tsy", "tsy", ["ts"], "u", "つ"),
        ("xty", "xty", ["xt"], "u", "っ"),
        ("thy", "thy", ["th"], "a", "てゃ"),
        ("dhy", "dhy", ["dh"], "o", "でょ"),
        ("chokp", "ちょkp", ["ちょk"], "u", "ちょく"),
        ("k?", "k？", ["k"], "a", "か"),
        ("kza", "kざ", ["k"], "a", "か"),
        ("Kp", "Kp", ["K"], "a", "Ka"),
        ("Ca", "Ca", ["C", ""], "ka", "か"),
        ("aB", "あB", ["あ"], "ka", "あか"),
        ("(C", "(C", ["（"], "ka", "（か"),
        ("(C", "(C", ["（"], "C", "(C"),
        ("[(C", "[(C", ["「（"], "ka", "「（か"),
        ("k1p", "k1p", ["k1"], "a", "k1あ"),
        ("kyp", "kyp", ["ky"], "o", "きょ"),
        ("kp", "kp", ["k"], "k", "っk"),
        ("kkp", "っkp", ["っk"], "a", "っか"),
        ("kstp", "kstp", ["kst"], "u", "ksつ"),
        ("np", "んp", ["ん"], "a", "んあ"),
        ("nyp", "んyp", ["んy"], "a", "んや"),
        ("tcp", "tcp", ["tc"], "hi", "っち"),
    ])
    func appendAfterBackspaceResumesTrailingRomaji(
        input: String, marked: String, deleted: [String], continuation: String, expected: String
    ) {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        #expect(converter.markedText == marked)
        for text in deleted {
            converter.backspace()
            #expect(converter.markedText == text)
        }
        continuation.forEach { converter.append($0) }
        #expect(converter.markedText == expected)
        #expect(converter.flush().text == expected)
        #expect(converter.markedText.isEmpty)
    }

    @Test(arguments: [
        ("(C)", ["(C", "（"]),
        (".(C", ["。（"]),
        ("1(C", ["1（"]),
        ("(C(D", ["(C("]),
        ("chokp", ["ちょk", "ちょ", "ち", ""]),
        ("kyp", ["ky", "k", ""]),
        ("kkp", ["っk", "っ", ""]),
        ("kstp", ["kst", "ks", "k", ""]),
    ])
    func backspaceRemovesOneVisibleCharacter(input: String, expected: [String]) {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        for text in expected {
            converter.backspace()
            #expect(converter.markedText == text)
        }
    }

    @Test(arguments: [
        ("ちょk", "u", "ちょく"),
        ("ky", "o", "きょ"),
        ("xts", "u", "っ"),
        ("kst", "u", "ksつ"),
        ("tc", "hi", "っち"),
        ("んy", "a", "んや"),
        ("kaKk", "a", "kaKka"),
        ("ka1k", "a", "ka1か"),
        ("kaék", "a", "kaéか"),
    ])
    func restoredTrailingRomajiResumesComposition(reading: String, continuation: String, expected: String) {
        var converter = RomajiConverter(composed: literalReading(reading))
        #expect(converter.markedText == reading)
        continuation.forEach { converter.append($0) }
        #expect(converter.markedText == expected)
        #expect(converter.flush().text == expected)
        #expect(converter.markedText.isEmpty)
    }

    @Test(arguments: [("n", "ん"), ("kan", "かん"), ("ky", "ky"), ("nn", "ん"), ("", "")])
    func flush(input: String, expected: String) {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        #expect(converter.flush().text == expected)
        #expect(converter.markedText.isEmpty)
    }

    @Test(arguments: [("かん", "かんあ", "かん", "か"), ("ky", "きゃ", "き", "")])
    func restoredReadingRemainsEditable(reading: String, appended: String, deleted: String, deletedTwice: String) {
        var converter = RomajiConverter(composed: literalReading(reading))
        #expect(converter.markedText == reading)
        converter.append("a")
        #expect(converter.markedText == appended)
        converter.backspace()
        #expect(converter.markedText == deleted)
        converter.backspace()
        #expect(converter.markedText == deletedTwice)
        #expect(converter.flush().text == deletedTwice)
        #expect(converter.markedText.isEmpty)
    }

    private func literalReading(_ text: String) -> TypedReading {
        TypedReading(chunks: text.map { .init(text: String($0), typed: String($0)) })
    }

    private func convert(_ input: String) -> String {
        var converter = RomajiConverter()
        input.forEach { converter.append($0) }
        return converter.markedText
    }
}
