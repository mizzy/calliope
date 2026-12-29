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
