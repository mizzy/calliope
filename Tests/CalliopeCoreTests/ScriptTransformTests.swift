import Testing
@testable import CalliopeCore

struct ScriptTransformTests {
    @Test(arguments: [
        (ScriptTransform.hiragana, "きょうは", "kyouha", "きょうは"),
        (.katakana, "きょうは", "kyouha", "キョウハ"),
        (.halfWidthKatakana, "きょうは", "kyouha", "ｷｮｳﾊ"),
        (.fullWidthAlphanumeric, "きょうは", "kyouha", "ｋｙｏｕｈａ"),
        (.halfWidthAlphanumeric, "きょうは", "kyouha", "kyouha"),
        (.halfWidthKatakana, "がーど、", "ga-do,", "ｶﾞｰﾄﾞ､"),
    ])
    func appliesScript(transform: ScriptTransform, reading: String, typed: String, expected: String) {
        #expect(transform.apply(reading: reading, typed: typed, current: "候補") == expected)
    }

    @Test(arguments: [
        (ScriptTransform.halfWidthAlphanumeric, "kyouha", ["kyouha", "KYOUHA", "Kyouha", "kyouha"]),
        (.fullWidthAlphanumeric, "kyouha", ["ｋｙｏｕｈａ", "ＫＹＯＵＨＡ", "Ｋｙｏｕｈａ", "ｋｙｏｕｈａ"]),
        (.halfWidthAlphanumeric, "Claude", ["Claude", "claude", "CLAUDE", "Claude"]),
        (.fullWidthAlphanumeric, "Claude", ["Ｃｌａｕｄｅ", "ｃｌａｕｄｅ", "ＣＬＡＵＤＥ", "Ｃｌａｕｄｅ"]),
        (.halfWidthAlphanumeric, "cLaUdE", ["cLaUdE", "claude", "CLAUDE", "Claude", "cLaUdE"]),
        (.halfWidthAlphanumeric, "123!", ["123!", "123!"]),
    ])
    func cyclesAlphanumericUsingCurrentCandidate(transform: ScriptTransform, typed: String, expected: [String]) {
        var current = "候補"
        for candidate in expected {
            current = transform.apply(reading: "よみ", typed: typed, current: current)
            #expect(current == candidate)
        }
    }
}
