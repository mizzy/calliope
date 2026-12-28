public enum Segmentation: Equatable, Sendable {
    case automatic
    case exact([Int])
    case resegmentTail([Int])
}

public struct ConversionParams: Encodable, Sendable {
    public let reading: String
    public let limit: Int
    public let segmentation: Segmentation

    public init(reading: String, limit: Int, segmentation: Segmentation = .automatic) {
        self.reading = reading
        self.limit = limit
        self.segmentation = segmentation
    }

    private enum CodingKeys: String, CodingKey {
        case reading, limit, boundaries
        case resegmentTail = "resegment_tail"
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(reading, forKey: .reading)
        try container.encode(limit, forKey: .limit)
        switch segmentation {
        case .automatic:
            break
        case .exact(let boundaries):
            try container.encode(boundaries, forKey: .boundaries)
            try container.encode(false, forKey: .resegmentTail)
        case .resegmentTail(let boundaries):
            try container.encode(boundaries, forKey: .boundaries)
            try container.encode(true, forKey: .resegmentTail)
        }
    }
}

public struct ConversionResult: Decodable, Sendable {
    public let segments: [ConversionSegment]

    public init(segments: [ConversionSegment]) {
        self.segments = segments
    }
}

public struct ConversionSegment: Decodable, Sendable {
    public let reading: String
    public let candidates: [String]

    public init(reading: String, candidates: [String]) {
        self.reading = reading
        self.candidates = candidates
    }
}
