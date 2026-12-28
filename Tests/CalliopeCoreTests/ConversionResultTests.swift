import Foundation
import Testing
@testable import CalliopeCore

struct ConversionResultTests {
    @Test
    func decodesRealServerShapeUsingOnlyWholeSentenceCandidates() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":1,"result":{"candidates":["愛","亜伊"],"segments":[{"reading":"あい","candidates":["愛","あい"]}]}}"#.utf8))
        let result = try JSONDecoder().decode(ConversionResult.self, from: response.result.get())
        #expect(result.candidates == ["愛", "亜伊"])
    }

    @Test
    func decodesEmptyConversion() throws {
        let result = try JSONDecoder().decode(ConversionResult.self, from: Data(#"{"candidates":[],"segments":[]}"#.utf8))
        #expect(result.candidates.isEmpty)
    }

    @Test(arguments: [#"{}"#, #"{"candidates":null}"#, #"{"candidates":[1]}"#])
    func rejectsMalformedCandidates(json: String) {
        #expect(throws: DecodingError.self) {
            try JSONDecoder().decode(ConversionResult.self, from: Data(json.utf8))
        }
    }

    @Test
    func conversionRequestSendsReadingAndLimit() throws {
        let data = try JSONRPCCodec.encodeRequest(id: 1, method: "convert", params: ConversionParams(reading: "かな", limit: 10))
        let request = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let params = try #require(request["params"] as? [String: Any])
        #expect(request["method"] as? String == "convert")
        #expect(Set(params.keys) == ["reading", "limit"])
        #expect(params["reading"] as? String == "かな")
        #expect(params["limit"] as? Int == 10)
    }
}
