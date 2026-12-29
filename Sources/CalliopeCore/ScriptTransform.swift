import Foundation

public enum ScriptTransform: CaseIterable, Equatable, Sendable {
    case hiragana, katakana, halfWidthKatakana, fullWidthAlphanumeric, halfWidthAlphanumeric

    public func guide(jisKeyboard: Bool) -> (keys: String, name: String) {
        switch self {
        case .hiragana: return ("F6 ⌃J", "ひらがな")
        case .katakana: return ("F7 ⌃K", "カタカナ")
        case .halfWidthKatakana: return ("F8 ⌃;", "半角カタカナ")
        case .fullWidthAlphanumeric: return ("F9 ⌃L", "全角英数")
        case .halfWidthAlphanumeric: return (jisKeyboard ? "F10 ⌃:" : "F10 ⌃'", "半角英数")
        }
    }

    func apply(reading: String, typed: String, current: String? = nil) -> String {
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
            guard let current, let index = candidates.firstIndex(of: current) else { return candidates[0] }
            return candidates[(index + 1) % candidates.count]
        }
    }
}
