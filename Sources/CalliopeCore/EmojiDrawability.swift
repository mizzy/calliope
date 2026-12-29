import CoreText
import Foundation

/// メインスレッドで共有し、文字列ごとの描画可否を再利用する。
public final class EmojiDrawability {
    private let font = CTFontCreateUIFontForLanguage(.system, 15, nil)
    private var cache: [String: Bool] = [:]

    public init() {}

    public func isDrawable(_ emoji: String) -> Bool {
        if let cached = cache[emoji] { return cached }
        let drawable = measure(emoji)
        cache[emoji] = drawable
        return drawable
    }

    private func measure(_ emoji: String) -> Bool {
        guard let font else { return false }
        let text = NSAttributedString(string: emoji, attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): font,
        ])
        let line = CTLineCreateWithAttributedString(text)
        var advancingGlyphs = 0
        for run in CTLineGetGlyphRuns(line) as! [CTRun] {
            let attributes = CTRunGetAttributes(run) as NSDictionary
            let runFont = attributes[kCTFontAttributeName] as! CTFont
            if (CTFontCopyPostScriptName(runFont) as String).contains("LastResort") { return false }
            let count = CTRunGetGlyphCount(run)
            var glyphs = [CGGlyph](repeating: 0, count: count)
            var advances = [CGSize](repeating: .zero, count: count)
            CTRunGetGlyphs(run, CFRange(location: 0, length: count), &glyphs)
            CTRunGetAdvances(run, CFRange(location: 0, length: count), &advances)
            if glyphs.contains(0) { return false }
            advancingGlyphs += advances.filter { $0.width > 0 }.count
        }
        return advancingGlyphs == 1
    }
}
