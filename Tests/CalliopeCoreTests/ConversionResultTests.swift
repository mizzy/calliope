import Foundation
import Testing
@testable import CalliopeCore

struct ConversionResultTests {
    @Test
    func decodesRealServerSegments() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":1,"result":{"candidates":["愛","亜伊"],"segments":[{"reading":"あい","candidates":["愛","あい"]}]}}"#.utf8))
        let result = try JSONDecoder().decode(ConversionResult.self, from: response.result.get())
        #expect(result.segments.count == 1)
        #expect(result.segments[0].reading == "あい")
        #expect(result.segments[0].candidates == ["愛", "あい"])
    }

    @Test
    func decodesRawAndEscapedEmojiCandidatesAsSameString() throws {
        // 生のUTF-8とサロゲートペアのエスケープを同じ絵文字として復号する。
        let response = try JSONRPCCodec.decodeResponse(Data(
            #"{"jsonrpc":"2.0","id":1,"result":{"segments":[{"reading":"すし","candidates":["🍣","\uD83C\uDF63"]}]}}"#.utf8
        ))
        let result = try JSONDecoder().decode(ConversionResult.self, from: response.result.get())
        #expect(result.segments.count == 1)
        #expect(result.segments[0].candidates == ["🍣", "🍣"])
    }

    @Test
    func decodesEmptyConversion() throws {
        let result = try JSONDecoder().decode(ConversionResult.self, from: Data(#"{"candidates":[],"segments":[]}"#.utf8))
        #expect(result.segments.isEmpty)
    }

    @Test
    func wholeSentenceCandidatesAreNotRequiredOrDecoded() throws {
        let result = try JSONDecoder().decode(ConversionResult.self, from: Data(
            #"{"candidates":null,"segments":[{"reading":"あい","candidates":["愛"]}]}"#.utf8
        ))
        #expect(result.segments[0].candidates == ["愛"])
    }

    @Test(arguments: [
        #"{}"#, #"{"segments":null}"#, #"{"segments":[1]}"#,
        #"{"segments":[{"candidates":["愛"]}]}"#,
        #"{"segments":[{"reading":1,"candidates":["愛"]}]}"#,
        #"{"segments":[{"reading":"あい"}]}"#,
        #"{"segments":[{"reading":"あい","candidates":null}]}"#,
        #"{"segments":[{"reading":"あい","candidates":[1]}]}"#,
    ])
    func rejectsMalformedSegments(json: String) {
        #expect(throws: DecodingError.self) {
            try JSONDecoder().decode(ConversionResult.self, from: Data(json.utf8))
        }
    }

    @Test
    func conversionRequestSendsReadingAndLimit() throws {
        let data = try JSONRPCCodec.encodeRequest(id: 1, method: "convert", params: ConversionParams(
            reading: "かな", limit: 10, segmentation: .automatic
        ))
        let request = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let params = try #require(request["params"] as? [String: Any])
        #expect(request["method"] as? String == "convert")
        #expect(Set(params.keys) == ["reading", "limit"])
        #expect(params["reading"] as? String == "かな")
        #expect(params["limit"] as? Int == 10)
        #expect(params["boundaries"] == nil)
        #expect(params["resegment_tail"] == nil)
        #expect(ConversionParams(reading: "かな", limit: 10, segmentation: .automatic).segmentation == .automatic)
    }

    @Test(arguments: [
        (Segmentation.exact([2, 5]), [2, 5], false),
        (.resegmentTail([2, 5]), [2, 5], true),
        (.exact([]), [], false),
        (.resegmentTail([]), [], true),
    ])
    func conversionRequestEncodesSegmentation(segmentation: Segmentation, boundaries: [Int], resegmentTail: Bool) throws {
        let data = try JSONEncoder().encode(ConversionParams(
            reading: "かないえそら", limit: 10, segmentation: segmentation
        ))
        let params = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(Set(params.keys) == ["reading", "limit", "boundaries", "resegment_tail"])
        #expect(params["boundaries"] as? [Int] == boundaries)
        #expect(params["resegment_tail"] as? Bool == resegmentTail)
    }
}
