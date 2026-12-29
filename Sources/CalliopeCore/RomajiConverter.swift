struct RomajiConverter {
    private var composed: [TypedReading.Chunk] = []
    private var pending = ""
    private static let consonants = Set("bcdfghjklmnpqrstvwxyz")
    private static let sokuonCluster = "tch"

    var markedText: String { composed.map(\.text).joined() + pending }
    var keepsAlphabet: Bool { composed.contains { $0.text.contains { $0.isASCII && $0.isUppercase } } }

    init(composed: TypedReading = TypedReading()) {
        self.composed = composed.chunks
    }

    mutating func append(_ character: Character) {
        if keepsAlphabet {
            composed.append(.init(text: String(character), typed: String(character)))
            return
        }
        // 見えている末尾の英小文字を`pending`とつなぎ、1文字ずつ変換し直す。
        let trailingRomaji = composed.reversed()
            .prefix { $0.text.allSatisfy { $0.isASCII && $0.isLowercase } }
            .reversed()
        let input = trailingRomaji.map(\.text).joined() + pending + String(character)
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
                composed.append(.init(text: kana, typed: pending))
                pending = ""
                return
            }
            if RomajiTable.prefixes.contains(pending)
                || (pending != Self.sokuonCluster && Self.sokuonCluster.hasPrefix(pending)) { return }

            let next = pending.dropFirst().first
            // 弾かれたnを「ん」にしてから、残りを変換し直す。
            if first == "n" {
                composed.append(.init(text: "ん", typed: "n"))
            } else if (next == first && Self.consonants.contains(first))
                || pending == Self.sokuonCluster {
                composed.append(.init(text: "っ", typed: String(first)))
            } else {
                if first.isASCII && first.isUppercase {
                    convertTrailingSymbols(toFullwidth: false)
                }
                composed.append(.init(text: String(first), typed: String(first)))
            }
            pending.removeFirst()
        }
    }

    mutating func backspace() {
        let keptAlphabet = keepsAlphabet
        if !pending.isEmpty {
            pending.removeLast()
        } else if !composed.isEmpty {
            let last = composed.removeLast()
            composed += TypedReading.split(String(last.text.dropLast()))
        }
        if keptAlphabet && !keepsAlphabet {
            convertTrailingSymbols(toFullwidth: true)
        }
    }

    private mutating func convertTrailingSymbols(toFullwidth: Bool) {
        let table = toFullwidth ? RomajiTable.kana : RomajiTable.halfwidthSymbols
        for index in composed.indices.reversed() {
            let chunk = composed[index]
            guard chunk.text.allSatisfy({ $0.isPunctuation || $0.isSymbol }), table[chunk.text] != nil else { break }
            composed[index].text = toFullwidth ? RomajiTable.kana[chunk.typed] ?? chunk.text : chunk.typed
        }
    }

    mutating func flush() -> TypedReading {
        if pending.hasPrefix("n") {
            composed.append(.init(text: "ん", typed: "n"))
            pending.removeFirst()
        }
        composed += pending.map { .init(text: String($0), typed: String($0)) }
        let reading = TypedReading(chunks: composed)
        self = Self()
        return reading
    }
}
