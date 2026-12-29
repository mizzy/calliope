enum RomajiTable {
    static let kana: [String: String] = [
        "a": "あ", "i": "い", "u": "う", "e": "え", "o": "お",
        "ka": "か", "ki": "き", "ku": "く", "ke": "け", "ko": "こ",
        "sa": "さ", "si": "し", "su": "す", "se": "せ", "so": "そ", "shi": "し",
        "ta": "た", "ti": "ち", "tu": "つ", "te": "て", "to": "と", "chi": "ち", "tsu": "つ",
        "na": "な", "ni": "に", "nu": "ぬ", "ne": "ね", "no": "の",
        "ha": "は", "hi": "ひ", "hu": "ふ", "he": "へ", "ho": "ほ", "fu": "ふ",
        "ma": "ま", "mi": "み", "mu": "む", "me": "め", "mo": "も",
        "ya": "や", "yu": "ゆ", "ye": "いぇ", "yo": "よ",
        "ra": "ら", "ri": "り", "ru": "る", "re": "れ", "ro": "ろ",
        "wa": "わ", "wi": "うぃ", "we": "うぇ", "wo": "を",
        "ga": "が", "gi": "ぎ", "gu": "ぐ", "ge": "げ", "go": "ご",
        "za": "ざ", "zi": "じ", "zu": "ず", "ze": "ぜ", "zo": "ぞ", "ji": "じ",
        "da": "だ", "di": "ぢ", "du": "づ", "de": "で", "do": "ど",
        "ba": "ば", "bi": "び", "bu": "ぶ", "be": "べ", "bo": "ぼ",
        "pa": "ぱ", "pi": "ぴ", "pu": "ぷ", "pe": "ぺ", "po": "ぽ",
        "fa": "ふぁ", "fi": "ふぃ", "fe": "ふぇ", "fo": "ふぉ",
        "she": "しぇ", "che": "ちぇ", "je": "じぇ",
        "tha": "てゃ", "thi": "てぃ", "thu": "てゅ", "the": "てぇ", "tho": "てょ",
        "dha": "でゃ", "dhi": "でぃ", "dhu": "でゅ", "dhe": "でぇ", "dho": "でょ",
        "va": "ゔぁ", "vi": "ゔぃ", "vu": "ゔ", "ve": "ゔぇ", "vo": "ゔぉ",
        "tsa": "つぁ", "tsi": "つぃ", "tse": "つぇ", "tso": "つぉ",
        "whi": "うぃ", "whe": "うぇ",
        "kya": "きゃ", "kyu": "きゅ", "kye": "きぇ", "kyo": "きょ",
        "sha": "しゃ", "shu": "しゅ", "sho": "しょ",
        "sya": "しゃ", "syu": "しゅ", "sye": "しぇ", "syo": "しょ",
        "cha": "ちゃ", "chu": "ちゅ", "cho": "ちょ",
        "tya": "ちゃ", "tyu": "ちゅ", "tye": "ちぇ", "tyo": "ちょ",
        "ja": "じゃ", "ju": "じゅ", "jo": "じょ",
        "jya": "じゃ", "jyu": "じゅ", "jye": "じぇ", "jyo": "じょ",
        "zya": "じゃ", "zyu": "じゅ", "zye": "じぇ", "zyo": "じょ",
        "nya": "にゃ", "nyu": "にゅ", "nye": "にぇ", "nyo": "にょ",
        "hya": "ひゃ", "hyu": "ひゅ", "hye": "ひぇ", "hyo": "ひょ",
        "mya": "みゃ", "myu": "みゅ", "mye": "みぇ", "myo": "みょ",
        "rya": "りゃ", "ryu": "りゅ", "rye": "りぇ", "ryo": "りょ",
        "gya": "ぎゃ", "gyu": "ぎゅ", "gye": "ぎぇ", "gyo": "ぎょ",
        "dya": "ぢゃ", "dyu": "ぢゅ", "dye": "ぢぇ", "dyo": "ぢょ",
        "bya": "びゃ", "byu": "びゅ", "bye": "びぇ", "byo": "びょ",
        "pya": "ぴゃ", "pyu": "ぴゅ", "pye": "ぴぇ", "pyo": "ぴょ",
        "xa": "ぁ", "xi": "ぃ", "xu": "ぅ", "xe": "ぇ", "xo": "ぉ",
        "la": "ぁ", "li": "ぃ", "lu": "ぅ", "le": "ぇ", "lo": "ぉ",
        "xtu": "っ", "xtsu": "っ", "ltu": "っ", "ltsu": "っ",
        "xya": "ゃ", "xyu": "ゅ", "xyo": "ょ",
        "lya": "ゃ", "lyu": "ゅ", "lyo": "ょ",
        "xwa": "ゎ", "lwa": "ゎ", "xka": "ゕ", "xke": "ゖ", "lka": "ゕ", "lke": "ゖ",
        "nn": "ん", "n'": "ん",
        "-": "ー", ",": "、", ".": "。", "[": "「", "]": "」",
        "!": "！", "\"": "＂", "#": "＃", "$": "＄", "%": "％", "&": "＆", "'": "＇",
        "(": "（", ")": "）", "*": "＊", "+": "＋", "/": "／", ":": "：", ";": "；",
        "<": "＜", "=": "＝", ">": "＞", "?": "？", "@": "＠", "\\": "＼", "^": "＾",
        "_": "＿", "`": "｀", "{": "｛", "|": "｜", "}": "｝", "~": "〜",
    ]

    // 大文字の直前にあっても半角に戻さない記号。句読点、長音、感嘆符と疑問符、閉じる括弧
    static let symbolsKeptFullwidth = Set(",.-!?)]}>")

    static let halfwidthSymbols: [String: String] = Dictionary(uniqueKeysWithValues: kana.compactMap { key, value in
        guard key.count == 1, let character = key.first, character.isASCII,
            character.isPunctuation || character.isSymbol,
            !symbolsKeptFullwidth.contains(character) else { return nil }
        return (value, key)
    })

    // 短いキーを優先し、同じ長さなら英字だけのキー、lで始まらないキー、辞書順で選ぶ。
    static let romaji: [String: String] = kana.sorted {
        if $0.key.count != $1.key.count { return $0.key.count < $1.key.count }
        let leftIsAlphabetic = $0.key.allSatisfy { $0.isASCII && $0.isLetter }
        let rightIsAlphabetic = $1.key.allSatisfy { $0.isASCII && $0.isLetter }
        if leftIsAlphabetic != rightIsAlphabetic { return leftIsAlphabetic }
        let leftStartsWithL = $0.key.hasPrefix("l")
        let rightStartsWithL = $1.key.hasPrefix("l")
        if leftStartsWithL != rightStartsWithL { return !leftStartsWithL }
        return $0.key < $1.key
    }.reduce(into: [:]) { result, entry in
        if result[entry.value] == nil { result[entry.value] = entry.key }
    }

    static let prefixes = Set(kana.keys.flatMap { entry in
        (1..<entry.count).map { String(entry.prefix($0)) }
    })
}
