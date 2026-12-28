import Foundation
import Testing
@testable import CalliopeCore

struct PendingRequestsTests {
    @Test
    func allocatesIncreasingIDsAcrossFailures() {
        var pending = PendingRequests()
        let first = pending.add { _ in }
        let second = pending.add { _ in }
        pending.failAll()
        let third = pending.add { _ in }
        let ids = [first, second, third]
        #expect(ids == [1, 2, 3])
    }

    @Test
    func matchesOutOfOrderReplies() {
        var pending = PendingRequests()
        var replies: [String] = []
        let first = pending.add { replies.append((try? JSONDecoder().decode(String.self, from: $0.get())) ?? "") }
        let second = pending.add { replies.append((try? JSONDecoder().decode(String.self, from: $0.get())) ?? "") }
        pending.complete(id: second, result: .success(Data(#""second""#.utf8)))
        pending.complete(id: first, result: .success(Data(#""first""#.utf8)))
        #expect(replies == ["second", "first"])
    }

    @Test
    func completesOnlyOnceAndIgnoresUnknownIDs() {
        var pending = PendingRequests()
        var count = 0
        let id = pending.add { _ in count += 1 }
        pending.complete(id: id, result: .success(Data("{}".utf8)))
        pending.complete(id: id, result: .success(Data("{}".utf8)))
        pending.complete(id: id + 100, result: .success(Data("{}".utf8)))
        _ = pending.timeOut(id: id)
        _ = pending.timeOut(id: id + 100)
        pending.failAll()
        #expect(count == 1)
    }

    @Test
    func timesOutAndIgnoresLateReplies() {
        var pending = PendingRequests()
        var errors: [ServerError] = []
        let id = pending.add { result in
            if case .failure(let error) = result {
                errors.append(error)
            } else {
                Issue.record("タイムアウトが必要")
            }
        }
        _ = pending.timeOut(id: id)
        pending.complete(id: id, result: .success(Data("{}".utf8)))
        pending.failAll()
        #expect(errors == [.timeout])
    }

    @Test
    func timeOutReportsWhetherRequestWasPending() {
        var pending = PendingRequests()
        var count = 0
        let id = pending.add { _ in count += 1 }
        let unknown = pending.timeOut(id: id + 1)
        let first = pending.timeOut(id: id)
        let repeated = pending.timeOut(id: id)
        #expect(!unknown)
        #expect(first)
        #expect(!repeated)
        #expect(count == 1)

        let completed = pending.add { _ in count += 1 }
        pending.complete(id: completed, result: .success(Data("{}".utf8)))
        let alreadyCompleted = pending.timeOut(id: completed)
        #expect(!alreadyCompleted)
        #expect(count == 2)
    }

    @Test
    func failsAllPendingAndClearsThem() {
        var pending = PendingRequests()
        var errors: [ServerError] = []
        let ids = (0..<2).map { _ in
            pending.add { result in
                if case .failure(let error) = result {
                    errors.append(error)
                } else {
                    Issue.record("切断エラーが必要")
                }
            }
        }
        pending.failAll()
        pending.failAll()
        for id in ids {
            pending.complete(id: id, result: .success(Data("{}".utf8)))
            let wasPending = pending.timeOut(id: id)
            #expect(!wasPending)
        }
        #expect(errors == [.disconnected, .disconnected])
    }

    @Test
    func forwardsResponseErrors() {
        var pending = PendingRequests()
        var received: ServerError?
        let id = pending.add { result in
            if case .failure(let error) = result { received = error }
        }
        let error = ServerError.remote(code: -32601, message: "Method not found")
        pending.complete(id: id, result: .failure(error))
        #expect(received == error)
    }
}

struct LineSplitterTests {
    @Test
    func joinsPartialLines() {
        var splitter = LineSplitter()
        #expect(splitter.append(Data("{\"id\":".utf8)).isEmpty)
        #expect(splitter.append(Data("1}\n".utf8)) == [Data("{\"id\":1}".utf8)])
    }

    @Test
    func splitsSeveralLinesAndKeepsTheTail() {
        var splitter = LineSplitter()
        #expect(splitter.append(Data("one\ntwo\nthr".utf8)) == [Data("one".utf8), Data("two".utf8)])
        #expect(splitter.append(Data("ee\n".utf8)) == [Data("three".utf8)])
    }

    @Test
    func longLineAcrossManyChunksThenSeveralLinesInOneChunk() {
        var splitter = LineSplitter()
        let chunk = Data(repeating: 0x61, count: 1024)
        var expected = Data()
        for _ in 0..<128 {
            expected.append(chunk)
            #expect(splitter.append(chunk).isEmpty)
        }
        let lines = splitter.append(Data("\nsecond\nthird\npartial".utf8))
        #expect(lines == [expected, Data("second".utf8), Data("third".utf8)])
        #expect(splitter.append(Data("-tail".utf8)).isEmpty)
        #expect(splitter.append(Data("\nfourth\n".utf8)) == [Data("partial-tail".utf8), Data("fourth".utf8)])
    }

    @Test
    func handlesEmptyChunksAndLines() {
        var splitter = LineSplitter()
        #expect(splitter.append(Data()).isEmpty)
        #expect(splitter.append(Data("one".utf8)).isEmpty)
        #expect(splitter.append(Data()).isEmpty)
        #expect(splitter.append(Data("\n\n".utf8)) == [Data("one".utf8), Data()])
    }

    @Test
    func preservesUTF8SplitBetweenBytes() {
        var splitter = LineSplitter()
        var lines: [Data] = []
        for byte in Data("あ\nい\n".utf8) {
            lines += splitter.append(Data([byte]))
        }
        #expect(lines == [Data("あ".utf8), Data("い".utf8)])
    }
}
