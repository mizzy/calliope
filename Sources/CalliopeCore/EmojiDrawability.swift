import CoreText
import Foundation

/// 文字列ごとの描画可否を再利用し、キャッシュの読み書きをロックで守る。
public final class EmojiDrawability {
    private let font = CTFontCreateUIFontForLanguage(.system, 15, nil)
    private let lock = NSLock()
    private var cache: [String: Bool] = [:]

    public init() {}

    public func isDrawable(_ emoji: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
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
            guard let fontAttribute = attributes[kCTFontAttributeName],
                  CFGetTypeID(fontAttribute as CFTypeRef) == CTFontGetTypeID() else { return false }
            let runFont = fontAttribute as! CTFont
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
