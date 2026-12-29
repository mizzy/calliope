struct RomajiConverter {
    private var composed = ""
    private var pending = ""
    private static let consonants = Set("bcdfghjklmnpqrstvwxyz")
    private static let sokuonCluster = "tch"

    var markedText: String { composed + pending }
    var keepsAlphabet: Bool { composed.contains { $0.isASCII && $0.isUppercase } }

    init(composed: String = "") {
        self.composed = composed
    }

    mutating func append(_ character: Character) {
        if keepsAlphabet {
            composed.append(character)
            return
        }
        // 見えている末尾の英小文字を`pending`とつなぎ、1文字ずつ変換し直す。
        let trailingRomaji = composed.reversed()
            .prefix { $0.isASCII && $0.isLowercase }
            .reversed()
        let input = String(trailingRomaji) + pending + String(character)
        composed.removeLast(trailingRomaji.count)
        pending = ""
        for inputCharacter in input {
            appendToPending(inputCharacter)
        }
    }

    private mutating func appendToPending(_ character: Character) {
        pending.append(character)
        while let first = pending.first {
            if let kana = RomajiTable.kana[pending] {
                composed += kana
                pending = ""
                return
            }
            if RomajiTable.prefixes.contains(pending)
                || (pending != Self.sokuonCluster && Self.sokuonCluster.hasPrefix(pending)) { return }

            let next = pending.dropFirst().first
            // A rejected n-prefix resolves to ん before retrying its suffix.
            if first == "n" {
                composed += "ん"
            } else if (next == first && Self.consonants.contains(first))
                || pending == Self.sokuonCluster {
                composed += "っ"
            } else {
                composed.append(first)
            }
            pending.removeFirst()
        }
    }

    mutating func backspace() {
        if !pending.isEmpty {
            pending.removeLast()
        } else if !composed.isEmpty {
            composed.removeLast()
        }
    }

    mutating func flush() -> String {
        let text = composed + (pending.hasPrefix("n") ? "ん" + String(pending.dropFirst()) : pending)
        self = Self()
        return text
    }
}
