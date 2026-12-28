import Cocoa
import CalliopeCore
import os

final class CandidatePanel: NSPanel {
    weak var owner: AnyObject?
    var onSelect: ((Int) -> Void)?
    private let list = CandidateListView(frame: .zero)

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    init() {
        super.init(
            contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: false
        )
        level = .popUpMenu
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient, .ignoresCycle]
        hidesOnDeactivate = false
        hasShadow = true
        isOpaque = false
        backgroundColor = .clear
        ignoresMouseEvents = false
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = true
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
        list.onSelect = { [weak self] index in
            candidateLogger.notice("event=panel action=click index=\(index, privacy: .public)")
            guard let self, self.owner != nil else { return }
            self.onSelect?(index)
        }
    }

    func show(candidates: [String], selectedIndex: Int, near rect: NSRect) {
        guard owner != nil, candidates.indices.contains(selectedIndex),
              let screen = NSScreen.screens.first(where: { $0.frame.contains(rect.origin) })
                ?? NSScreen.main ?? NSScreen.screens.first else { return }
        var size = list.update(candidates: candidates, selectedIndex: selectedIndex)
        size.width = min(size.width, screen.visibleFrame.width)
        setContentSize(size)
        let origin = candidatePanelOrigin(lineRect: rect, panelSize: size, visibleFrame: screen.visibleFrame)
        setFrameOrigin(origin)
        orderFrontRegardless()
        let count = candidates.count
        let x = Double(origin.x)
        let y = Double(origin.y)
        candidateLogger.notice("""
            event=panel action=show count=\(count, privacy: .public) index=\(selectedIndex, privacy: .public) \
            x=\(x, privacy: .public) y=\(y, privacy: .public)
            """)
    }

    func hide(ifOwnedBy requester: AnyObject) {
        guard owner === requester else { return }
        hide()
    }

    private func hide() {
        candidateLogger.notice("event=panel action=hide")
        orderOut(nil)
        owner = nil
        onSelect = nil
    }
}

private final class CandidateListView: NSView {
    private let font = NSFont.systemFont(ofSize: 15)
    private let rowHeight: CGFloat = 28
    private let inset: CGFloat = 6
    private let textInset: CGFloat = 12
    private var candidates: [String] = []
    private var selectedIndex = 0
    var onSelect: ((Int) -> Void)?

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func update(candidates: [String], selectedIndex: Int) -> NSSize {
        self.candidates = candidates
        self.selectedIndex = selectedIndex
        needsDisplay = true
        let width = candidates.map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
        return NSSize(width: min(max(160, ceil(width + 2 * textInset)), 480),
                      height: CGFloat(candidates.count) * rowHeight + 2 * inset)
    }

    override func draw(_ dirtyRect: NSRect) {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        for (index, candidate) in candidates.enumerated() {
            let row = NSRect(x: 0, y: inset + CGFloat(index) * rowHeight, width: bounds.width, height: rowHeight)
            let selected = index == selectedIndex
            if selected {
                NSColor.selectedContentBackgroundColor.setFill()
                NSBezierPath(roundedRect: row.insetBy(dx: 4, dy: 1), xRadius: 3, yRadius: 3).fill()
            }
            let height = (candidate as NSString).size(withAttributes: [.font: font]).height
            let textRect = NSRect(x: textInset, y: row.minY + (rowHeight - height) / 2,
                                  width: max(0, bounds.width - 2 * textInset), height: height)
            (candidate as NSString).draw(in: textRect, withAttributes: [
                .font: font, .paragraphStyle: paragraph,
                .foregroundColor: selected ? NSColor.alternateSelectedControlTextColor : NSColor.labelColor,
            ])
        }
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard point.y >= inset else { return }
        let index = Int((point.y - inset) / rowHeight)
        if candidates.indices.contains(index) { onSelect?(index) }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}
