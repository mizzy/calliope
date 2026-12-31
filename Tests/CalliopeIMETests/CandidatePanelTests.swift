import AppKit
import Testing
@testable import CalliopeIME

@Suite(.serialized)
@MainActor
struct CandidatePanelTests {
    @Test
    func drawsCorrectionAboveTheShiftedCandidateRow() throws {
        _ = NSApplication.shared
        let list = CandidateListView(frame: .zero)
        list.appearance = NSAppearance(named: .aqua)
        let normalSize = list.update(
            candidates: ["候補"], selectedIndex: -1, transformRowCount: 0,
            jisKeyboard: false, generation: UUID(), correctionDisplayText: nil
        )
        list.frame.size = normalSize
        let normal = try bitmap(list)
        let correctedSize = list.update(
            candidates: ["候補"], selectedIndex: -1, transformRowCount: 0,
            jisKeyboard: false, generation: UUID(), correctionDisplayText: "ぎあ → がい"
        )
        list.frame.size = correctedSize
        let corrected = try bitmap(list)
        let header = Int(correctedSize.height - normalSize.height)
        #expect(correctedSize.width == normalSize.width)
        #expect(ink(corrected, rows: 6..<(6 + header)).contains(true))
        #expect(ink(corrected, rows: (6 + header)..<(34 + header)) == ink(normal, rows: 6..<34))
        #expect(!ink(corrected, rows: (header + 4)..<(header + 6)).contains(true))
    }

    private func bitmap(_ view: NSView) throws -> NSBitmapImageRep {
        let bitmap = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: Int(view.bounds.width), pixelsHigh: Int(view.bounds.height),
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        ))
        bitmap.size = view.bounds.size
        view.cacheDisplay(in: view.bounds, to: bitmap)
        return bitmap
    }

    private func ink(_ bitmap: NSBitmapImageRep, rows: Range<Int>) -> [Bool] {
        rows.flatMap { y in
            (0..<bitmap.pixelsWide).map { x in (bitmap.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0 }
        }
    }

    @Test
    func correctionHeaderIsNotSelectableAndMovesEveryCandidateRow() {
        _ = NSApplication.shared
        let list = CandidateListView(frame: .zero)
        let normal = list.update(
            candidates: ["お願い", "おねがい"], selectedIndex: 0, transformRowCount: 0,
            jisKeyboard: false, generation: UUID(), correctionDisplayText: nil
        )
        list.frame.size = normal
        #expect(normal.height == 68)
        #expect(list.rowIndex(at: NSPoint(x: 20, y: 8)) == 0)
        let corrected = list.update(
            candidates: ["お願い", "おねがい"], selectedIndex: 0, transformRowCount: 0,
            jisKeyboard: false, generation: UUID(), correctionDisplayText: "おねぎあします → おねがいします"
        )
        list.frame.size = corrected
        let header = corrected.height - normal.height
        #expect(header > 0)
        #expect(list.rowIndex(at: NSPoint(x: 20, y: 8)) == nil)
        #expect(list.rowIndex(at: NSPoint(x: 20, y: header + 8)) == 0)
        #expect(list.rowIndex(at: NSPoint(x: 20, y: header + 36)) == 1)
        #expect(list.rowIndex(at: NSPoint(x: 20, y: corrected.height - 1)) == nil)
        let restored = list.update(
            candidates: ["お願い", "おねがい"], selectedIndex: 0, transformRowCount: 0,
            jisKeyboard: false, generation: UUID(), correctionDisplayText: nil
        )
        #expect(restored == normal)
    }

    @Test
    func correctionCanWidenPanelBeyondCandidateLimitWithGuides() {
        _ = NSApplication.shared
        let list = CandidateListView(frame: .zero)
        let normal = list.update(
            candidates: ["候補", "候補2", "候補3", "候補4", "候補5"], selectedIndex: 0, transformRowCount: 5,
            jisKeyboard: true, generation: UUID(), correctionDisplayText: nil
        )
        let corrected = list.update(
            candidates: ["候補", "候補2", "候補3", "候補4", "候補5"], selectedIndex: 0, transformRowCount: 5,
            jisKeyboard: true, generation: UUID(), correctionDisplayText: String(repeating: "あ", count: 80)
        )
        #expect(corrected.width > max(normal.width, 480))
        list.frame.size = corrected
        let header = corrected.height - normal.height
        #expect(list.rowIndex(at: NSPoint(x: 20, y: header + 8)) == 0)
        #expect(list.rowIndex(at: NSPoint(x: corrected.width - 20, y: header + 8)) == 0)
    }
}
