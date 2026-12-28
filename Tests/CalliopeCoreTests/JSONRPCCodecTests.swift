import Foundation
import Testing
@testable import CalliopeCore

struct JSONRPCCodecTests {
    @Test
    func encodesRequestAsOneLine() throws {
        let data = try JSONRPCCodec.encodeRequest(id: 1, method: "ping", params: EmptyParams())
        #expect(data.last == 0x0A)
        #expect(data.filter { $0 == 0x0A }.count == 1)
        let request = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(request["jsonrpc"] as? String == "2.0")
        #expect(request["id"] as? Int == 1)
        #expect(request["method"] as? String == "ping")
        #expect((request["params"] as? [String: Any])?.isEmpty == true)
    }

    @Test
    func escapesEmbeddedNewlines() throws {
        struct Params: Encodable {
            let text: String
        }
        let data = try JSONRPCCodec.encodeRequest(
            id: 2, method: "確認\n\"ping\"", params: Params(text: "かな\n\"確認\"")
        )
        #expect(data.last == 0x0A)
        #expect(!data.dropLast().contains(0x0A))
        #expect(data.filter { $0 == 0x0A }.count == 1)
        let request = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(request["method"] as? String == "確認\n\"ping\"")
        #expect((request["params"] as? [String: String])?["text"] == "かな\n\"確認\"")
    }

    @Test
    func nonFiniteParamsThrowAnEncodingError() {
        struct Params: Encodable {
            let value: Double
        }
        #expect(throws: EncodingError.self) {
            try JSONRPCCodec.encodeRequest(id: 1, method: "ping", params: Params(value: .nan))
        }
    }

    @Test
    func decodesResult() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":7,"result":{}}"#.utf8))
        #expect(response.id == 7)
        let data = try response.result.get()
        #expect(data == Data("{}".utf8))
        _ = try JSONDecoder().decode(EmptyResult.self, from: data)
    }

    @Test
    func decodesError() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(
            #"{"jsonrpc":"2.0","id":8,"error":{"code":-32601,"message":"Method not found"}}"#.utf8
        ))
        #expect(response.id == 8)
        #expect(response.result == .failure(.remote(code: -32601, message: "Method not found")))
    }

    @Test
    func acceptsNullResult() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":1,"result":null}"#.utf8))
        let data = try response.result.get()
        #expect(data == Data("null".utf8))
        #expect(try JSONDecoder().decode(Int?.self, from: data) == nil)
    }

    @Test(arguments: ["null", "{}"])
    func emptyResultAcceptsNullAndObject(json: String) throws {
        let line = Data("{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\(json)}".utf8)
        let response = try JSONRPCCodec.decodeResponse(line)
        _ = try JSONDecoder().decode(EmptyResult.self, from: response.result.get())
    }

    @Test
    func preservesScalarAndArrayResults() throws {
        let integer = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":1,"result":42}"#.utf8))
        #expect(try JSONDecoder().decode(Int.self, from: integer.result.get()) == 42)
        let text = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":2,"result":"かな"}"#.utf8))
        #expect(try JSONDecoder().decode(String.self, from: text.result.get()) == "かな")
        let boolean = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":3,"result":true}"#.utf8))
        #expect(try JSONDecoder().decode(Bool.self, from: boolean.result.get()))
        let array = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":4,"result":["かな","漢字"]}"#.utf8))
        #expect(try JSONDecoder().decode([String].self, from: array.result.get()) == ["かな", "漢字"])
    }

    @Test(arguments: [Int.min, -1, 0, 1, Int.max])
    func decodesIntegerIDs(id: Int) throws {
        let line = try JSONSerialization.data(withJSONObject: ["jsonrpc": "2.0", "id": id, "result": [:]])
        let response = try JSONRPCCodec.decodeResponse(line)
        #expect(response.id == id)
        #expect(try response.result.get() == Data("{}".utf8))
    }

    @Test
    func acceptsIntegralFloatingPointID() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":1.0,"result":{}}"#.utf8))
        #expect(response.id == 1)
        #expect(try response.result.get() == Data("{}".utf8))
    }

    @Test(arguments: [-32601, 0, 1])
    func decodesIntegerErrorCodes(code: Int) throws {
        let line = try JSONSerialization.data(withJSONObject: [
            "jsonrpc": "2.0", "id": 1, "error": ["code": code, "message": "error"],
        ])
        let response = try JSONRPCCodec.decodeResponse(line)
        #expect(response.result == .failure(.remote(code: code, message: "error")))
    }

    @Test(arguments: [
        "{", "null", "[]", "42",
        #"{"jsonrpc":"2.0","result":{}}"#,
        #"{"jsonrpc":"2.0","id":"1","result":{}}"#,
        #"{"jsonrpc":"2.0","id":true,"result":{}}"#,
        #"{"jsonrpc":"2.0","id":false,"result":{}}"#,
        #"{"jsonrpc":"2.0","id":null,"result":{}}"#,
        #"{"jsonrpc":"2.0","id":9223372036854775808,"result":{}}"#,
        #"{"jsonrpc":"2.0","id":1.5,"result":{}}"#,
        #"{"jsonrpc":"1.0","result":{}}"#,
        #"{"jsonrpc":"2.0","id":1,"method":"notify"}"#,
        #"{"jsonrpc":"2.0","id":1,"method":"x","params":{}}"#,
    ])
    func rejectsNonResponsesAndUnusableIDs(line: String) {
        #expect(throws: ServerError.invalidResponse) {
            try JSONRPCCodec.decodeResponse(Data(line.utf8))
        }
    }

    @Test(arguments: [
        #"{"jsonrpc":"1.0","id":1,"result":{}}"#,
        #"{"id":1,"result":{}}"#,
        #"{"jsonrpc":"2.0","id":1}"#,
        #"{"jsonrpc":"2.0","id":1,"result":{},"error":{"code":-1,"message":"error"}}"#,
        #"{"jsonrpc":"2.0","id":1,"error":{"code":"-1","message":"error"}}"#,
        #"{"jsonrpc":"2.0","id":1,"error":{"code":true,"message":"error"}}"#,
        #"{"jsonrpc":"2.0","id":1,"error":{"code":false,"message":"error"}}"#,
        #"{"jsonrpc":"2.0","id":1,"error":{"code":1.5,"message":"error"}}"#,
        #"{"jsonrpc":"2.0","id":1,"error":{"code":-1}}"#,
        #"{"jsonrpc":"2.0","id":1,"error":null}"#,
    ])
    func malformedResponseWithUsableIDReturnsFailure(line: String) throws {
        let response = try JSONRPCCodec.decodeResponse(Data(line.utf8))
        #expect(response.id == 1)
        #expect(response.result == .failure(.invalidResponse))
    }
}
