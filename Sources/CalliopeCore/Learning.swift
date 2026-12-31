import Foundation

public func learnsConversions(defaults: UserDefaults) -> Bool {
    defaults.object(forKey: "LearnConversions") as? Bool ?? true
}

public struct LearnParams: Encodable, Equatable, Sendable {
    public struct Segment: Encodable, Equatable, Sendable {
        public let reading: String
        public let surface: String
        public let changed: Bool
    }

    public let reading: String
    public let segments: [Segment]
}

public struct ForgetParams: Encodable, Equatable, Sendable {
    public let reading: String
    public let segmentReading: String
    public let surface: String

    private enum CodingKeys: String, CodingKey {
        case reading, surface
        case segmentReading = "segment_reading"
    }
}
