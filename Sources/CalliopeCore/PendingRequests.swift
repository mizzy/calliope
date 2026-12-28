import Foundation

struct PendingRequests {
    typealias Completion = (Result<Data, ServerError>) -> Void
    private var nextID = 0
    private var completions: [Int: Completion] = [:]

    mutating func add(completion: @escaping Completion) -> Int {
        nextID += 1
        completions[nextID] = completion
        return nextID
    }

    mutating func complete(id: Int, result: Result<Data, ServerError>) {
        completions.removeValue(forKey: id)?(result)
    }

    mutating func timeOut(id: Int) -> Bool {
        guard let completion = completions.removeValue(forKey: id) else { return false }
        completion(.failure(ServerError.timeout))
        return true
    }

    mutating func failAll() {
        let callbacks = Array(completions.values)
        completions.removeAll()
        for completion in callbacks { completion(.failure(ServerError.disconnected)) }
    }
}

struct LineSplitter {
    private var buffer = Data()
    private var scannedCount = 0

    mutating func append(_ chunk: Data) -> [Data] {
        buffer.append(chunk)
        var lines: [Data] = []
        var searchStart = buffer.index(buffer.startIndex, offsetBy: scannedCount)
        var lineStart = buffer.startIndex
        // 未走査の範囲だけを調べ、切り出した行の削除はまとめて行う。
        while let newline = buffer[searchStart...].firstIndex(of: 0x0A) {
            lines.append(Data(buffer[lineStart..<newline]))
            searchStart = buffer.index(after: newline)
            lineStart = searchStart
        }
        buffer.removeSubrange(buffer.startIndex..<lineStart)
        scannedCount = buffer.count
        return lines
    }
}
