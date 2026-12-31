struct TypedReading: Equatable, Sendable {
    enum TypoKind: Equatable, Sendable {
        case swap, other
    }

    struct Chunk: Equatable, Sendable {
        var text: String
        let typed: String
    }

    var chunks: [Chunk] = []
    var typoKind: TypoKind?
    var text: String { chunks.map(\.text).joined() }
    var typed: String { chunks.map(\.typed).joined() }

    func typed(inScalarRange range: Range<Int>) -> String {
        var result = ""
        var start = 0
        for chunk in chunks {
            let end = start + chunk.text.unicodeScalars.count
            let lower = max(start, range.lowerBound)
            let upper = min(end, range.upperBound)
            defer { start = end }
            guard lower < upper else { continue }
            if lower == start && upper == end {
                result += chunk.typed
            } else {
                let scalars = chunk.text.unicodeScalars.dropFirst(lower - start).prefix(upper - lower)
                result += Self.split(String(String.UnicodeScalarView(scalars))).map(\.typed).joined()
            }
        }
        return result
    }

    static func split(_ text: String) -> [Chunk] {
        text.map {
            let text = String($0)
            return Chunk(text: text, typed: RomajiTable.romaji[text] ?? text)
        }
    }
}
