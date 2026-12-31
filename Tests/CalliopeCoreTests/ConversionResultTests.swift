import Foundation
import Testing
@testable import CalliopeCore

struct ConversionResultTests {
    @Test(arguments: ["1", "[]", "{}", "true"])
    func rejectsMalformedCorrectedReading(value: String) {
        let data = Data("{\"segments\":[],\"corrected_reading\":\(value)}".utf8)
        #expect(throws: DecodingError.self) {
            try JSONDecoder().decode(ConversionReply.self, from: data)
        }
    }

    @Test
    func decodesRealServerSegments() throws {
        let response = try JSONRPCCodec.decodeResponse(Data(#"{"jsonrpc":"2.0","id":1,"result":{"candidates":["愛","亜伊"],"segments":[{"reading":"あい","candidates":["愛","あい"],"emoji":[]}]}}"#.utf8))
        let reply = try JSONDecoder().decode(ConversionReply.self, from: response.result.get())
        #expect(reply.segments[0].emoji.isEmpty)
        let result = reply.result(isDrawableEmoji: { _ in
            Issue.record("絵文字欄が空なら描画可否を確認しない")
            return false
        })
        #expect(result.segments.count == 1)
        #expect(result.segments[0].reading == "あい")
        #expect(result.segments[0].candidates == ["愛", "あい"])
    }

    @Test
    func decodesRawAndEscapedEmojiAsSameString() throws {
        // 生のUTF-8とサロゲートペアのエスケープを同じ絵文字として復号する。
        let response = try JSONRPCCodec.decodeResponse(Data(
            #"{"jsonrpc":"2.0","id":1,"result":{"segments":[{"reading":"すし","candidates":["寿司"],"emoji":["🍣","\uD83C\uDF63"]}]}}"#.utf8
        ))
        let reply = try JSONDecoder().decode(ConversionReply.self, from: response.result.get())
        #expect(reply.segments.count == 1)
        #expect(reply.segments[0].candidates == ["寿司"])
        #expect(reply.segments[0].emoji == ["🍣", "🍣"])
    }

    @Test
    func decodesEmptyConversion() throws {
        let reply = try JSONDecoder().decode(ConversionReply.self, from: Data(#"{"candidates":[],"segments":[]}"#.utf8))
        let result = reply.result(isDrawableEmoji: { _ in false })
        #expect(result.segments.isEmpty)
    }

    @Test
    func wholeSentenceCandidatesAreNotRequiredOrDecoded() throws {
        let reply = try JSONDecoder().decode(ConversionReply.self, from: Data(
            #"{"candidates":null,"segments":[{"reading":"あい","candidates":["愛"],"emoji":[]}]}"#.utf8
        ))
        #expect(reply.segments[0].candidates == ["愛"])
    }

    @Test(arguments: [
        #"{}"#, #"{"segments":null}"#, #"{"segments":[1]}"#,
        #"{"segments":[{"candidates":["愛"],"emoji":[]}]}"#,
        #"{"segments":[{"reading":1,"candidates":["愛"],"emoji":[]}]}"#,
        #"{"segments":[{"reading":"あい","emoji":[]}]}"#,
        #"{"segments":[{"reading":"あい","candidates":null,"emoji":[]}]}"#,
        #"{"segments":[{"reading":"あい","candidates":[1],"emoji":[]}]}"#,
        #"{"segments":[{"reading":"あい","candidates":["愛"]}]}"#,
        #"{"segments":[{"reading":"あい","candidates":["愛"],"emoji":null}]}"#,
        #"{"segments":[{"reading":"あい","candidates":["愛"],"emoji":"x"}]}"#,
    ])
    func rejectsMalformedSegments(json: String) {
        #expect(throws: DecodingError.self) {
            try JSONDecoder().decode(ConversionReply.self, from: Data(json.utf8))
        }
    }

    @Test
    func appendsFirstTenDrawableEmojiInOrderToEachSegment() throws {
        let emoji = ["😀", "😁", "😂", "😃", "😄", "😅", "😆", "😉", "😊", "😋", "😎", "😍", "😘", "😗", "😙"]
        let data = try JSONSerialization.data(withJSONObject: ["segments": ["かお", "えがお"].map {
            ["reading": $0, "candidates": ["顔", $0], "emoji": emoji] as [String: Any]
        }])
        let reply = try JSONDecoder().decode(ConversionReply.self, from: data)
        let result = reply.result(isDrawableEmoji: { $0 != emoji[1] && $0 != emoji[4] })
        let expected = ["😀", "😂", "😃", "😅", "😆", "😉", "😊", "😋", "😎", "😍"]
        #expect(result.segments.map(\.reading) == ["かお", "えがお"])
        for segment in result.segments {
            #expect(segment.candidates == ["顔", segment.reading] + expected)
        }
    }

    @Test
    func keepsCandidatesWhenNoEmojiAreDrawable() throws {
        let reply = try JSONDecoder().decode(ConversionReply.self, from: Data(
            #"{"segments":[{"reading":"すし","candidates":["寿司","すし"],"emoji":["🍣","🍺"]}]}"#.utf8
        ))
        let result = reply.result(isDrawableEmoji: { _ in false })
        #expect(result.segments[0].candidates == ["寿司", "すし"])
    }

    @Test
    func doesNotAppendOrCheckEmojiAlreadyInCandidates() throws {
        let reply = try JSONDecoder().decode(ConversionReply.self, from: Data(
            #"{"segments":[{"reading":"すし","candidates":["寿司","🍣"],"emoji":["🍣","🍺","🍺","😀"]}]}"#.utf8
        ))
        var checked: [String] = []
        let result = reply.result(isDrawableEmoji: {
            checked.append($0)
            return true
        })
        #expect(result.segments[0].candidates == ["寿司", "🍣", "🍺", "😀"])
        #expect(result.segments[0].emoji == ["🍺", "😀"])
        #expect(checked == ["🍺", "😀"])
    }

    @Test
    func conversionRequestSendsReadingAndLimit() throws {
        let data = try JSONRPCCodec.encodeRequest(id: 1, method: "convert", params: ConversionParams(
            reading: "かな", limit: 10, segmentation: .automatic, context: ""
        ))
        let request = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let params = try #require(request["params"] as? [String: Any])
        #expect(request["method"] as? String == "convert")
        #expect(Set(params.keys) == ["reading", "limit", "context"])
        #expect(params["reading"] as? String == "かな")
        #expect(params["limit"] as? Int == 10)
        #expect(params["context"] as? String == "")
        #expect(params["boundaries"] == nil)
        #expect(params["resegment_tail"] == nil)
        #expect(ConversionParams(reading: "かな", limit: 10, segmentation: .automatic, context: "").segmentation == .automatic)
    }

    @Test(arguments: [
        (Segmentation.exact([2, 5]), [2, 5], false),
        (.resegmentTail([2, 5]), [2, 5], true),
        (.exact([]), [], false),
        (.resegmentTail([]), [], true),
    ])
    func conversionRequestEncodesSegmentation(segmentation: Segmentation, boundaries: [Int], resegmentTail: Bool) throws {
        let data = try JSONEncoder().encode(ConversionParams(
            reading: "かないえそら", limit: 10, segmentation: segmentation, context: ""
        ))
        let params = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(Set(params.keys) == ["reading", "limit", "context", "boundaries", "resegment_tail"])
        #expect(params["boundaries"] as? [Int] == boundaries)
        #expect(params["resegment_tail"] as? Bool == resegmentTail)
    }
}
