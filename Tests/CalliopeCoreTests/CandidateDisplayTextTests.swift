import Testing
@testable import CalliopeCore

struct CandidateDisplayTextTests {
    @Test
    func correctionKeepsTheDifferenceAndFourCommonCharactersOnEachSide() {
        let prefix = String(repeating: "あ", count: 5)
        let suffix = String(repeating: "う", count: 5)
        #expect(typoCorrectionDisplayText(original: prefix + "ぎあ" + suffix, corrected: prefix + "がい" + suffix)
            == "…ああああぎあうううう… → …ああああがいうううう…")
        #expect(typoCorrectionDisplayText(original: "あいうえぎあかきくけ", corrected: "あいうえがいかきくけ")
            == "あいうえぎあかきくけ → あいうえがいかきくけ")
    }

    @Test
    func correctionSanitizesControlsLikeCandidates() {
        #expect(typoCorrectionDisplayText(original: "あ\nぎあ\t\r", corrected: "あ\nがい\t\r")
            == "あ⏎ぎあ⇥⏎ → あ⏎がい⇥⏎")
    }

    @Test(arguments: [
        ("前\n後", "前⏎後"),
        ("前\r後", "前⏎後"),
        ("前\r\n後", "前⏎後"),
        ("前\u{2028}後", "前⏎後"),
        ("前\u{2029}後", "前⏎後"),
        ("前\u{0085}後", "前⏎後"),
        ("前\u{000B}後", "前⏎後"),
        ("前\u{000C}後", "前⏎後"),
        ("前\t後", "前⇥後"),
        ("\n\r\n\r\t", "⏎⏎⏎⇥"),
        ("先頭\t中\r\n次\n末尾\r", "先頭⇥中⏎次⏎末尾⏎"),
        ("  表記　 👩‍💻⏎⇥\\n", "  表記　 👩‍💻⏎⇥\\n"),
        ("", ""),
    ])
    func replacesOnlyLineBreaksAndTabs(surface: String, expected: String) {
        #expect(candidateDisplayText(surface) == expected)
    }
}
