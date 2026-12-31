import AppKit
import Testing
@testable import CalliopeIME

@Suite(.serialized)
@MainActor
struct CandidatePanelTests {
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
