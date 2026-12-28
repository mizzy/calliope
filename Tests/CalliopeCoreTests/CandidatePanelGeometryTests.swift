import CoreGraphics
import Testing
@testable import CalliopeCore

struct CandidatePanelGeometryTests {
    private let screen = CGRect(x: 100, y: 50, width: 800, height: 600)
    private let panel = CGSize(width: 200, height: 120)

    @Test
    func placesBelowLineAtMarkedTextStart() {
        let origin = candidatePanelOrigin(
            lineRect: CGRect(x: 300, y: 400, width: 1, height: 20), panelSize: panel, visibleFrame: screen
        )
        #expect(origin == CGPoint(x: 300, y: 276))
    }

    @Test
    func flipsAboveWhenThereIsNoRoomBelow() {
        let origin = candidatePanelOrigin(
            lineRect: CGRect(x: 300, y: 80, width: 1, height: 20), panelSize: panel, visibleFrame: screen
        )
        #expect(origin == CGPoint(x: 300, y: 104))
    }

    @Test
    func clampsToLeftEdge() {
        let origin = candidatePanelOrigin(
            lineRect: CGRect(x: 40, y: 400, width: 1, height: 20), panelSize: panel, visibleFrame: screen
        )
        #expect(origin == CGPoint(x: 100, y: 276))
    }

    @Test
    func clampsToRightEdge() {
        let origin = candidatePanelOrigin(
            lineRect: CGRect(x: 850, y: 400, width: 1, height: 20), panelSize: panel, visibleFrame: screen
        )
        #expect(origin == CGPoint(x: 700, y: 276))
    }

    @Test
    func zeroRectIsTreatedAsAPointAndStaysOnScreen() {
        let origin = candidatePanelOrigin(
            lineRect: .zero, panelSize: panel, visibleFrame: CGRect(x: 0, y: 0, width: 800, height: 600)
        )
        #expect(origin == CGPoint(x: 0, y: 4))
    }

    @Test
    func supportsScreenCoordinatesLeftOfPrimaryDisplay() {
        let origin = candidatePanelOrigin(
            lineRect: CGRect(x: -150, y: 400, width: 1, height: 20), panelSize: panel,
            visibleFrame: CGRect(x: -1000, y: 50, width: 900, height: 600)
        )
        #expect(origin == CGPoint(x: -300, y: 276))
    }

    @Test
    func clampsAboveAndOversizedPanelsWithoutReversingBounds() {
        let origin = candidatePanelOrigin(
            lineRect: CGRect(x: 850, y: 80, width: 1, height: 20),
            panelSize: CGSize(width: 1000, height: 700), visibleFrame: screen
        )
        #expect(origin == screen.origin)
    }
}
