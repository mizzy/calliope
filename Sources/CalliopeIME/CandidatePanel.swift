import Cocoa
import CalliopeCore
import os

final class CandidatePanel: NSPanel {
    weak var owner: AnyObject? {
        didSet {
            if oldValue !== owner { list.clearMouseFeedback() }
        }
    }
    var onSelect: ((Int, UUID) -> Void)?
    private let list = CandidateListView(frame: .zero)

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    init() {
        super.init(
            contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: false
        )
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        hidesOnDeactivate = false
        hasShadow = true
        isOpaque = false
        backgroundColor = .clear
        acceptsMouseMovedEvents = true
        worksWhenModal = true
        isReleasedWhenClosed = false
        animationBehavior = .none

        let background = NSVisualEffectView(frame: .zero)
        background.material = .menu
        background.blendingMode = .behindWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 6
        background.layer?.masksToBounds = true
        list.autoresizingMask = [.width, .height]
        background.addSubview(list)
        contentView = background
        list.onSelect = { [weak self] index, generation in
            inputLogger.debug("event=panel action=click index=\(index, privacy: .public)")
            guard let self, self.owner != nil else { return }
            self.onSelect?(index, generation)
        }
    }

    func show(
        candidates: [String], selectedIndex: Int, transformRowCount: Int, jisKeyboard: Bool,
        generation: UUID, near rect: NSRect, clientWindowLevel: Int, correctionDisplayText: String?
    ) {
        let screens = NSScreen.screens
        guard owner != nil, candidates.indices.contains(selectedIndex),
              let screenIndex = candidatePanelScreenIndex(lineRect: rect, screenFrames: screens.map(\.frame)) else {
            hide()
            return
        }
        let screen = screens[screenIndex]
        if !isVisible { list.clearMouseFeedback() }
        var size = list.update(
            candidates: candidates, selectedIndex: selectedIndex, transformRowCount: transformRowCount,
            jisKeyboard: jisKeyboard, generation: generation, correctionDisplayText: correctionDisplayText
        )
        size.width = min(size.width, screen.visibleFrame.width)
        let origin = candidatePanelOrigin(lineRect: rect, panelSize: size, visibleFrame: screen.visibleFrame)
        let appliedLevel = max(NSWindow.Level.popUpMenu.rawValue, clientWindowLevel + 1)
        level = NSWindow.Level(rawValue: appliedLevel)
        setFrame(NSRect(origin: origin, size: size), display: true)
        orderFrontRegardless()
        let count = candidates.count
        let x = Double(origin.x)
        let y = Double(origin.y)
        inputLogger.debug("""
            event=panel action=show count=\(count, privacy: .public) index=\(selectedIndex, privacy: .public) \
            x=\(x, privacy: .public) y=\(y, privacy: .public) level=\(appliedLevel, privacy: .public)
            """)
    }

    func hide(ifOwnedBy requester: AnyObject) {
        guard owner == nil || owner === requester else { return }
        hide()
    }

    private func hide() {
        list.clearMouseFeedback()
        guard isVisible || owner != nil else {
            onSelect = nil
            return
        }
        inputLogger.debug("event=panel action=hide")
        orderOut(nil)
        owner = nil
        onSelect = nil
    }
}

final class CandidateListView: NSView {
    // 短いクリックでも押下色を認識できるよう、選択前に120ms保持する。
    private static let pressedFeedbackDuration: TimeInterval = 0.12
    private let font = NSFont.systemFont(ofSize: 15)
    private let correctionFont = NSFont.systemFont(ofSize: 12)
    private let rowHeight: CGFloat = 28
    private let inset: CGFloat = 6
    private let textInset: CGFloat = 12
    private var displayCandidates: [String] = []
    private var correctionDisplayText: String?
    private var correctionHeight: CGFloat { correctionDisplayText == nil ? 0 : 24 }
    private var rowsStart: CGFloat { inset + correctionHeight }
    private var guides: [(keys: String, name: String)] = []
    private var keyWidth: CGFloat = 0
    private var nameWidth: CGFloat = 0
    private var guideWidth: CGFloat { guides.isEmpty ? 0 : keyWidth + nameWidth + 2 * textInset }
    private var selectedIndex = 0
    private var hoveredIndex: Int?
    private var generation: UUID?
    private var pressedSelection: (index: Int, generation: UUID)?
    private var pendingSelectionID: UUID?
    private var pointerTrackingArea: NSTrackingArea?
    var onSelect: ((Int, UUID) -> Void)?

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func update(
        candidates: [String], selectedIndex: Int, transformRowCount: Int, jisKeyboard: Bool, generation: UUID,
        correctionDisplayText: String?
    ) -> NSSize {
        if self.generation != generation { clearMouseFeedback() }
        self.generation = generation
        self.correctionDisplayText = correctionDisplayText
        displayCandidates = candidates.map(candidateDisplayText)
        self.selectedIndex = selectedIndex
        guides = ScriptTransform.allCases.prefix(transformRowCount).map { $0.guide(jisKeyboard: jisKeyboard) }
        keyWidth = ceil(guides.map { ($0.keys as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0)
        nameWidth = ceil(guides.map { ($0.name as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0)
        needsDisplay = true
        let width = displayCandidates.map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
        let candidateWidth = min(max(160, ceil(width + guideWidth + 2 * textInset)), 480 + guideWidth)
        let correctionWidth = correctionDisplayText.map {
            ceil(($0 as NSString).size(withAttributes: [.font: correctionFont]).width + 2 * textInset)
        } ?? 0
        return NSSize(width: max(candidateWidth, correctionWidth),
                      height: correctionHeight + CGFloat(candidates.count) * rowHeight + 2 * inset)
    }

    override func draw(_ dirtyRect: NSRect) {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        if let correctionDisplayText {
            let height = (correctionDisplayText as NSString).size(withAttributes: [.font: correctionFont]).height
            (correctionDisplayText as NSString).draw(in: NSRect(
                x: textInset, y: inset + (correctionHeight - height) / 2,
                width: max(0, bounds.width - 2 * textInset), height: height
            ), withAttributes: [
                .font: correctionFont, .foregroundColor: NSColor.secondaryLabelColor, .paragraphStyle: paragraph,
            ])
        }
        for (index, candidate) in displayCandidates.enumerated() {
            let row = NSRect(x: 0, y: rowsStart + CGFloat(index) * rowHeight, width: bounds.width, height: rowHeight)
            let pressed = index == pressedSelection?.index && index == hoveredIndex
            let selected = index == selectedIndex || pressed
            let highlight = NSBezierPath(roundedRect: row.insetBy(dx: 4, dy: 1), xRadius: 3, yRadius: 3)
            if selected {
                NSColor.selectedContentBackgroundColor.setFill()
                highlight.fill()
            }
            if index == hoveredIndex && !pressed {
                NSColor.labelColor.withAlphaComponent(0.08).setFill()
                highlight.fill()
            }
            let height = (candidate as NSString).size(withAttributes: [.font: font]).height
            let textRect = NSRect(x: textInset + guideWidth, y: row.minY + (rowHeight - height) / 2,
                                  width: max(0, bounds.width - guideWidth - 2 * textInset), height: height)
            if guides.indices.contains(index) {
                let attributes: [NSAttributedString.Key: Any] = [
                    .font: font, .paragraphStyle: paragraph,
                    .foregroundColor: selected ? NSColor.alternateSelectedControlTextColor : NSColor.secondaryLabelColor,
                ]
                (guides[index].keys as NSString).draw(in: NSRect(
                    x: textInset, y: textRect.minY, width: keyWidth, height: height
                ), withAttributes: attributes)
                (guides[index].name as NSString).draw(in: NSRect(
                    x: textInset + keyWidth + textInset, y: textRect.minY, width: nameWidth, height: height
                ), withAttributes: attributes)
            }
            (candidate as NSString).draw(in: textRect, withAttributes: [
                .font: font, .paragraphStyle: paragraph,
                .foregroundColor: selected ? NSColor.alternateSelectedControlTextColor : NSColor.labelColor,
            ])
        }
    }

    override func mouseDown(with event: NSEvent) {
        guard pendingSelectionID == nil, let generation else { return }
        let index = rowIndex(at: convert(event.locationInWindow, from: nil))
        hoveredIndex = index
        pressedSelection = index.map { (index: $0, generation: generation) }
        needsDisplay = true
        displayIfNeeded()
    }

    override func mouseUp(with event: NSEvent) {
        guard pendingSelectionID == nil else { return }
        let releasedIndex = rowIndex(at: convert(event.locationInWindow, from: nil))
        hoveredIndex = releasedIndex
        needsDisplay = true
        guard let pressedSelection, let index = releasedIndex, index == pressedSelection.index else {
            pressedSelection = nil
            return
        }
        let generation = pressedSelection.generation
        let selectionID = UUID()
        pendingSelectionID = selectionID
        displayIfNeeded()
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.pressedFeedbackDuration) { [weak self] in
            guard let self, self.pendingSelectionID == selectionID else { return }
            let visible = self.window?.isVisible == true
            self.clearMouseFeedback()
            if visible { self.onSelect?(index, generation) }
        }
    }

    override func mouseEntered(with event: NSEvent) {
        mouseMoved(with: event)
    }

    override func mouseMoved(with event: NSEvent) {
        guard pendingSelectionID == nil else { return }
        hoveredIndex = rowIndex(at: convert(event.locationInWindow, from: nil))
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard pendingSelectionID == nil else { return }
        let point = convert(event.locationInWindow, from: nil)
        guard bounds.contains(point) else {
            clearMouseFeedback()
            return
        }
        hoveredIndex = rowIndex(at: point)
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        guard pendingSelectionID == nil else { return }
        clearMouseFeedback()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let pointerTrackingArea { removeTrackingArea(pointerTrackingArea) }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .mouseMoved, .activeAlways, .inVisibleRect, .enabledDuringMouseDrag],
            owner: self, userInfo: nil
        )
        addTrackingArea(area)
        pointerTrackingArea = area
    }

    func clearMouseFeedback() {
        pendingSelectionID = nil
        hoveredIndex = nil
        pressedSelection = nil
        needsDisplay = true
    }

    func rowIndex(at point: NSPoint) -> Int? {
        guard bounds.contains(point), point.y >= rowsStart else { return nil }
        let index = Int((point.y - rowsStart) / rowHeight)
        return displayCandidates.indices.contains(index) ? index : nil
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}
