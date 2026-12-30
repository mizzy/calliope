public struct UserDictionaryDisplayText: Sendable {
    public let text: String
    public let spacePlaceholderRanges: [Range<Int>]
}

public func userDictionaryDisplayText(_ surface: String) -> UserDictionaryDisplayText {
    var text = ""
    var ranges: [Range<Int>] = []
    var offset = 0
    for scalar in candidateDisplayText(surface).unicodeScalars {
        if scalar.value == 0x3000 {
            text.append("□")
            ranges.append(offset..<(offset + 1))
            offset += 1
        } else {
            text.unicodeScalars.append(scalar)
            offset += scalar.utf16.count
        }
    }
    return UserDictionaryDisplayText(text: text, spacePlaceholderRanges: ranges)
}

public func userDictionaryPreviewText(_ text: String, limit: Int) -> String {
    let preview = text.prefix(limit)
    return String(preview) + (preview.endIndex == text.endIndex ? "" : "…")
}
