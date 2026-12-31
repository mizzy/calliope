public enum Segmentation: Equatable, Sendable {
    case automatic
    case exact([Int])
    case resegmentTail([Int])
}

public struct ConversionAlternatives: Encodable, Equatable, Sendable {
    public let swaps: [String]
    public let others: [String]

    public init(swaps: [String], others: [String]) {
        self.swaps = swaps
        self.others = others
    }

    var isEmpty: Bool { swaps.isEmpty && others.isEmpty }

    init(_ readings: [TypedReading]) {
        swaps = readings.filter { $0.typoKind == .swap }.map(\.text)
        others = readings.filter { $0.typoKind == .other }.map(\.text)
    }
}

public struct ConversionParams: Encodable, Sendable {
    public let reading: String
    public let limit: Int
    public let segmentation: Segmentation
    public let context: String
    public let alternatives: ConversionAlternatives?
    public let learning: Bool

    public init(
        reading: String, limit: Int, segmentation: Segmentation, context: String,
        alternatives: ConversionAlternatives? = nil, learning: Bool = false
    ) {
        self.reading = reading
        self.limit = limit
        self.segmentation = segmentation
        self.context = context
        self.alternatives = alternatives.flatMap { $0.isEmpty ? nil : $0 }
        self.learning = learning
    }

    private enum CodingKeys: String, CodingKey {
        case reading, limit, boundaries, context, alternatives, learning
        case resegmentTail = "resegment_tail"
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(reading, forKey: .reading)
        try container.encode(limit, forKey: .limit)
        try container.encode(context, forKey: .context)
        try container.encodeIfPresent(alternatives, forKey: .alternatives)
        if learning { try container.encode(true, forKey: .learning) }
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
    let segments: [Segment]
    let correctedReading: String?
    private static let maxEmojiPerSegment = 10

    private enum CodingKeys: String, CodingKey {
        case segments
        case correctedReading = "corrected_reading"
    }

    struct Segment: Decodable, Sendable {
        let reading: String
        let candidates: [String]
        let emoji: [String]
    }

    public func result(isDrawableEmoji: (String) -> Bool) -> ConversionResult {
        ConversionResult(segments: segments.map { segment in
            var candidates = segment.candidates
            var added = 0
            var addedEmoji: [String] = []
            for emoji in segment.emoji {
                if added == Self.maxEmojiPerSegment { break }
                if !candidates.contains(emoji) && isDrawableEmoji(emoji) {
                    candidates.append(emoji)
                    addedEmoji.append(emoji)
                    added += 1
                }
            }
            return ConversionSegment(reading: segment.reading, candidates: candidates, emoji: addedEmoji)
        }, correctedReading: correctedReading)
    }
}

public struct ConversionResult: Sendable {
    public let segments: [ConversionSegment]
    public let correctedReading: String?

    init(segments: [ConversionSegment], correctedReading: String? = nil) {
        self.segments = segments
        self.correctedReading = correctedReading
    }
}

public struct ConversionSegment: Sendable {
    public let reading: String
    public let candidates: [String]
    public let emoji: [String]

    init(reading: String, candidates: [String], emoji: [String] = []) {
        self.reading = reading
        self.candidates = candidates
        self.emoji = emoji
    }
}
