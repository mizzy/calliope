import Testing
@testable import CalliopeCore

struct LearningClearTests {
    @Test
    func anotherExplicitClearRemovesLearningAddedBeforeTheFirstReply() throws {
        var entries = 1
        var replies: [(Result<EmptyResult, ServerError>) -> Void] = []
        let clear = LearningClear(send: { entries = 0; replies.append($0) }, log: { _ in })
        clear.clear()
        #expect(entries == 0)
        entries = 1
        clear.clear()
        #expect(entries == 0)
        try #require(replies.count == 2)
        replies[0](.success(EmptyResult()))
        clear.serverReady()
        #expect(replies.count == 2)
        replies[1](.failure(.disconnected))
        clear.serverReady()
        try #require(replies.count == 3)
        replies[2](.success(EmptyResult()))
        clear.serverReady()
        #expect(replies.count == 3)
    }

    @Test
    func olderFailureDoesNotRetryAfterTheLatestClearSucceeded() throws {
        var replies: [(Result<EmptyResult, ServerError>) -> Void] = []
        var lines: [String] = []
        let clear = LearningClear(send: { replies.append($0) }, log: { lines.append($0.line) })
        clear.clear()
        clear.clear()
        try #require(replies.count == 2)
        replies[1](.success(EmptyResult()))
        replies[0](.failure(.disconnected))
        clear.serverReady()
        #expect(replies.count == 2)
        #expect(lines == ["event=learning_clear_failed"])
    }

    @Test
    func failedClearRetriesOncePerReadyEventUntilSuccessAndLogsOnlyFixedText() {
        var replies: [(Result<EmptyResult, ServerError>) -> Void] = []
        var lines: [String] = []
        let clear = LearningClear(send: { replies.append($0) }, log: { lines.append($0.line) })
        clear.serverReady()
        #expect(replies.isEmpty)
        clear.clear()
        clear.serverReady()
        #expect(replies.count == 1)
        replies[0](.failure(.disconnected))
        #expect(lines == ["event=learning_clear_failed"])
        #expect(replies.count == 1)
        clear.serverReady()
        clear.serverReady()
        #expect(replies.count == 2)
        replies[1](.failure(.remote(code: -32004, message: "秘密の読みと表記/Users/private/learning.tsv")))
        #expect(lines == ["event=learning_clear_failed", "event=learning_clear_failed"])
        clear.serverReady()
        #expect(replies.count == 3)
        replies[2](.success(EmptyResult()))
        clear.serverReady()
        #expect(replies.count == 3)
        clear.clear()
        #expect(replies.count == 4)
        replies[3](.success(EmptyResult()))
        clear.serverReady()
        #expect(replies.count == 4)
    }
}
