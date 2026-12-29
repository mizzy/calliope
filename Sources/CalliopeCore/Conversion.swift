public enum Segmentation: Equatable, Sendable {
    case automatic
    case exact([Int])
    case resegmentTail([Int])
}

public struct ConversionParams: Encodable, Sendable {
    public let reading: String
    public let limit: Int
    public let segmentation: Segmentation

    public init(reading: String, limit: Int, segmentation: Segmentation) {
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

public struct ConversionReply: Decodable, Sendable {
    public let segments: [Segment]
    private static let maxEmojiPerSegment = 10

    public struct Segment: Decodable, Sendable {
        public let reading: String
        public let candidates: [String]
        public let emoji: [String]

        private enum CodingKeys: String, CodingKey {
            case reading, candidates, emoji
        }

        public init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            reading = try container.decode(String.self, forKey: .reading)
            candidates = try container.decode([String].self, forKey: .candidates)
            emoji = try container.decodeIfPresent([String].self, forKey: .emoji) ?? []
        }
    }

    public func result(isDrawableEmoji: (String) -> Bool) -> ConversionResult {
        ConversionResult(segments: segments.map { segment in
            var candidates = segment.candidates
            var added = 0
            for emoji in segment.emoji {
                if added == Self.maxEmojiPerSegment { break }
                if !candidates.contains(emoji) && isDrawableEmoji(emoji) {
                    candidates.append(emoji)
                    added += 1
                }
            }
            return ConversionSegment(reading: segment.reading, candidates: candidates)
        })
    }
}

public struct ConversionResult: Sendable {
    public let segments: [ConversionSegment]

    public init(segments: [ConversionSegment]) {
        self.segments = segments
    }
}

public struct ConversionSegment: Sendable {
    public let reading: String
    public let candidates: [String]

    public init(reading: String, candidates: [String]) {
        self.reading = reading
        self.candidates = candidates
    }
}
