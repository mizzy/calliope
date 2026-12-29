import Testing
@testable import CalliopeCore

struct UserDictionaryPathTests {
    @Test(arguments: [nil, ""] as [String?])
    func absentOrEmptySettingUsesDefaultPath(value: String?) {
        #expect(userDictionaryPath(defaultsValue: value, homeDirectory: "/Users/example")
            == "/Users/example/Library/Application Support/Calliope/user-dictionary.tsv")
    }

    @Test(arguments: [
        ("/tmp/辞書.tsv", "/tmp/辞書.tsv"),
        ("~/辞書.tsv", "/Users/example/辞書.tsv"),
        ("~", "/Users/example"),
        ("relative/辞書.tsv", "relative/辞書.tsv"),
        (" /tmp/辞書.tsv ", " /tmp/辞書.tsv "),
        ("/tmp/~辞書.tsv", "/tmp/~辞書.tsv"),
    ])
    func settingTakesPrecedenceAndExpandsLeadingTilde(value: String, expected: String) {
        #expect(userDictionaryPath(defaultsValue: value, homeDirectory: "/Users/example") == expected)
    }
}
