import Foundation

public enum ScriptTransform: Equatable, Sendable {
    case hiragana, katakana, halfWidthKatakana, fullWidthAlphanumeric, halfWidthAlphanumeric

    func apply(reading: String, typed: String, current: String) -> String {
        switch self {
        case .hiragana:
            return reading
        case .katakana:
            return reading.applyingTransform(.hiraganaToKatakana, reverse: false) ?? reading
        case .halfWidthKatakana:
            let katakana = reading.applyingTransform(.hiraganaToKatakana, reverse: false) ?? reading
            return katakana.applyingTransform(.fullwidthToHalfwidth, reverse: false) ?? katakana
        case .fullWidthAlphanumeric, .halfWidthAlphanumeric:
            let capitalized = typed.prefix(1).uppercased() + typed.dropFirst().lowercased()
            var seen = Set<String>()
            let candidates = [typed, typed.lowercased(), typed.uppercased(), capitalized].map {
                self == .fullWidthAlphanumeric
                    ? $0.applyingTransform(.fullwidthToHalfwidth, reverse: true) ?? $0 : $0
            }.filter { seen.insert($0).inserted }
            guard let index = candidates.firstIndex(of: current) else { return candidates[0] }
            return candidates[(index + 1) % candidates.count]
        }
    }
}
