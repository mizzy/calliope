private let typoNeighbors: [Character: String] = [
    "q": "wa", "w": "qeas", "e": "wrsd", "r": "etdf", "t": "ryfg", "y": "tugh",
    "u": "yihj", "i": "uojk", "o": "ipkl", "p": "ol", "a": "qwsz", "s": "awedxz",
    "d": "serfcx", "f": "drtgvc", "g": "ftyhbv", "h": "gyujnb", "j": "huikmn",
    "k": "jiolm", "l": "kop", "z": "asx", "x": "zsdc", "c": "xdfv", "v": "cfgb",
    "b": "vghn", "n": "bhjm", "m": "njk", "-": "p",
]

func typoAlternatives(for reading: TypedReading) -> [TypedReading] {
    let typed = Array(reading.typed)
    // 数字の間への挿入が「1位」などの安い経路になり、正しい2桁以上の数字を壊すため除く。
    guard typed.count <= 40, reading.text.count >= 4,
          !typed.contains(where: { $0.isASCII && ($0.isUppercase || $0.isNumber) }),
          reading.text.filter({ $0.isASCII && $0.isLetter }).count <= 3 else { return [] }

    func convert(_ typed: [Character]) -> TypedReading {
        var converter = RomajiConverter()
        for character in typed { converter.append(character) }
        return converter.flush()
    }
    guard convert(typed).text.unicodeScalars.elementsEqual(reading.text.unicodeScalars) else { return [] }

    func symbols(_ text: String) -> [Unicode.Scalar] {
        text.unicodeScalars.filter {
            switch $0.value {
            case 0x30...0x39, 0x41...0x5A, 0x61...0x7A, 0x3040...0x309F, 0x30FC: return false
            default: return true
            }
        }
    }
    let originalSymbols = symbols(reading.text)
    var seen = Set([reading.text])
    var alternatives: [TypedReading] = []
    func add(_ typed: [Character], kind: TypedReading.TypoKind) {
        var alternative = convert(typed)
        let text = alternative.text
        guard let first = text.first, !["っ", "ん", "ー"].contains(first),
              !text.contains(where: { $0.isASCII && $0.isLetter }),
              symbols(text) == originalSymbols,
              seen.insert(text).inserted else { return }
        alternative.typoKind = kind
        alternatives.append(alternative)
    }
    for index in typed.indices.dropLast() {
        guard typed[index] != typed[index + 1],
              typoNeighbors[typed[index]] != nil, typoNeighbors[typed[index + 1]] != nil else { continue }
        var edited = typed
        edited.swapAt(index, index + 1)
        add(edited, kind: .swap)
    }
    for index in typed.indices {
        for neighbor in typoNeighbors[typed[index]] ?? "" {
            var edited = typed
            edited[index] = neighbor
            add(edited, kind: .other)
        }
    }
    for index in typed.indices where typoNeighbors[typed[index]] != nil {
        var edited = typed
        edited.remove(at: index)
        add(edited, kind: .other)
    }
    for index in 0...typed.count {
        for character in "aiueoknstrhmygdbzwjpcf" {
            var edited = typed
            edited.insert(character, at: index)
            add(edited, kind: .other)
        }
    }
    return alternatives
}
