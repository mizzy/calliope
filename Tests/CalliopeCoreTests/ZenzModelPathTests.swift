import Testing
@testable import CalliopeCore

struct ZenzModelPathTests {
    @Test(arguments: [
        ("/Users/example", "/Users/example/Library/Application Support/Calliope/zenz.gguf"),
        ("/Users/利用者", "/Users/利用者/Library/Application Support/Calliope/zenz.gguf"),
        ("/Users/example/", "/Users/example/Library/Application Support/Calliope/zenz.gguf"),
    ])
    func modelPathUsesApplicationSupportInGivenHome(home: String, expected: String) {
        #expect(zenzModelPath(homeDirectory: home) == expected)
    }
}
