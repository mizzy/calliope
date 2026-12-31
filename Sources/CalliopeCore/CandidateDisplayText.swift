/// 候補の描画と幅の計測に使う1行の表記を返す。
public func candidateDisplayText(_ surface: String) -> String {
    surface.reduce(into: "") { result, character in
        switch character {
        case _ where character.isNewline: result.append("⏎")
        case "\t": result.append("⇥")
        default: result.append(character)
        }
    }
}

func typoCorrectionDisplayText(original: String, corrected: String) -> String {
    let before = Array(original)
    let after = Array(corrected)
    let count = min(before.count, after.count)
    var prefix = 0
    while prefix < count && before[prefix] == after[prefix] { prefix += 1 }
    var suffix = 0
    while suffix < count - prefix && before[before.count - suffix - 1] == after[after.count - suffix - 1] {
        suffix += 1
    }
    func shortened(_ characters: [Character]) -> String {
        let start = max(0, prefix - 4)
        let end = characters.count - max(0, suffix - 4)
        return (start > 0 ? "…" : "") + String(characters[start..<end]) + (suffix > 4 ? "…" : "")
    }
    return candidateDisplayText(shortened(before) + " → " + shortened(after))
}
