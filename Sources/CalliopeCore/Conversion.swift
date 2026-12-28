public struct ConversionParams: Encodable, Sendable {
    public let reading: String
    public let limit: Int

    public init(reading: String, limit: Int) {
        self.reading = reading
        self.limit = limit
    }
}

public struct ConversionResult: Decodable, Sendable {
    public let candidates: [String]

    public init(candidates: [String]) {
        self.candidates = candidates
    }
}
