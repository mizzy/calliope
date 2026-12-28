struct RomajiConverter {
    private var composed = ""
    private var pending = ""
    private static let consonants = Set("bcdfghjklmnpqrstvwxyz")
    private static let sokuonCluster = "tch"
    private static let maxPrefixLength = max(
        RomajiTable.prefixes.map(\.count).max() ?? 0,
        sokuonCluster.count - 1
    )

    var markedText: String { composed + pending }

    init(composed: String = "") {
        self.composed = composed
    }

    mutating func append(_ character: Character) {
        // 未確定の末尾に残った最長のローマ字接頭辞を、次の入力につなげる。
        if pending.isEmpty, let prefix = composed.indices
            .suffix(Self.maxPrefixLength)
            .map({ String(composed[$0...]) })
            .first(where: Self.isIncompleteRomaji) {
            composed.removeLast(prefix.count)
            pending = prefix
        }
        pending.append(character)
        while let first = pending.first {
            if let kana = RomajiTable.kana[pending] {
                composed += kana
                pending = ""
                return
            }
            if Self.isIncompleteRomaji(pending) { return }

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

    private static func isIncompleteRomaji(_ romaji: String) -> Bool {
        RomajiTable.prefixes.contains(romaji)
            || (romaji != sokuonCluster && sokuonCluster.hasPrefix(romaji))
    }
}
