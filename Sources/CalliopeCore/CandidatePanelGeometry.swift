import CoreGraphics

/// 画面座標で行の下へ置き、収まらなければ上へ移して表示領域に収める。
public func candidatePanelOrigin(lineRect: CGRect, panelSize: CGSize, visibleFrame: CGRect) -> CGPoint {
    let gap: CGFloat = 4
    let below = lineRect.minY - panelSize.height - gap
    let preferredY = below >= visibleFrame.minY ? below : lineRect.maxY + gap
    let maxX = max(visibleFrame.minX, visibleFrame.maxX - panelSize.width)
    let maxY = max(visibleFrame.minY, visibleFrame.maxY - panelSize.height)
    return CGPoint(
        x: min(max(lineRect.minX, visibleFrame.minX), maxX),
        y: min(max(preferredY, visibleFrame.minY), maxY)
    )
}
