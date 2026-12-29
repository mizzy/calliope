import CoreText
import Foundation

/// そのMacで絵文字が1つの絵文字として描けるかを、実際に組んで調べる。
/// 描けるのは、予備のフォント（LastResort）も字形0も使われず、幅を持つ字形がちょうど1つのとき。
/// 重ねて描く絵文字（幅0の字形と幅を持つ字形）は描ける、2つ並んで出る組み合わせは描けない、とする。
/// 対応していない地域の旗（タグの並び）は黒い旗1つになるので、描けると判定してしまう。
/// 文字列ごとの結果を再利用し、キャッシュの読み書きをロックで守る。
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
