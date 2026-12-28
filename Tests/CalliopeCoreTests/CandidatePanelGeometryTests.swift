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

    @Test
    func choosesLargestOverlapInsteadOfTheScreenAtTheOrigin() {
        let frames = [
            CGRect(x: 0, y: 0, width: 100, height: 100),
            CGRect(x: 100, y: 0, width: 100, height: 100),
        ]
        let index = candidatePanelScreenIndex(
            lineRect: CGRect(x: 90, y: 20, width: 40, height: 20), screenFrames: frames
        )
        #expect(index == 1)
    }

    @Test
    func equalOverlapsKeepTheFirstScreen() {
        let frames = [
            CGRect(x: 0, y: 0, width: 100, height: 100),
            CGRect(x: 100, y: 0, width: 100, height: 100),
        ]
        let index = candidatePanelScreenIndex(
            lineRect: CGRect(x: 90, y: 20, width: 20, height: 20), screenFrames: frames
        )
        #expect(index == 0)
    }

    @Test
    func noOverlapUsesDistanceFromRectCentreToScreenFrame() {
        let frames = [
            CGRect(x: 0, y: 0, width: 1000, height: 1000),
            CGRect(x: 1060, y: 80, width: 20, height: 40),
        ]
        let index = candidatePanelScreenIndex(
            lineRect: CGRect(x: 1010, y: 90, width: 10, height: 20), screenFrames: frames
        )
        #expect(index == 0)
    }

    @Test
    func nearestScreenUsesBothAxes() {
        let frames = [
            CGRect(x: 0, y: 0, width: 100, height: 100),
            CGRect(x: 250, y: 250, width: 100, height: 100),
        ]
        let index = candidatePanelScreenIndex(
            lineRect: CGRect(x: 115, y: 215, width: 10, height: 10), screenFrames: frames
        )
        #expect(index == 0)
    }

    @Test
    func zeroWidthCaretUsesItsPosition() {
        let frames = [
            CGRect(x: 0, y: 0, width: 100, height: 100),
            CGRect(x: 100, y: 0, width: 100, height: 100),
        ]
        let index = candidatePanelScreenIndex(
            lineRect: CGRect(x: 150, y: 20, width: 0, height: 20), screenFrames: frames
        )
        #expect(index == 1)
    }

    @Test
    func zeroRectUsesNearestScreen() {
        let frames = [
            CGRect(x: 100, y: 100, width: 100, height: 100),
            CGRect(x: -100, y: -100, width: 50, height: 50),
        ]
        #expect(candidatePanelScreenIndex(lineRect: .zero, screenFrames: frames) == 1)
    }

    @Test
    func noScreensReturnsNil() {
        #expect(candidatePanelScreenIndex(lineRect: .zero, screenFrames: []) == nil)
    }
}
