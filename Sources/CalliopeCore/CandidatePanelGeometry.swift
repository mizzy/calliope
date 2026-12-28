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

/// 重なりが最大の画面を選ぶ。重ならなければ、矩形の中心に最も近い画面を選ぶ。
public func candidatePanelScreenIndex(lineRect: CGRect, screenFrames: [CGRect]) -> Int? {
    let centre = CGPoint(x: lineRect.midX, y: lineRect.midY)
    var bestIndex: Int?
    var bestOverlap: CGFloat = 0
    var bestDistance = CGFloat.infinity
    for (index, frame) in screenFrames.enumerated() {
        let intersection = frame.intersection(lineRect)
        let overlap = intersection.isNull ? 0 : intersection.width * intersection.height
        let dx = max(frame.minX - centre.x, max(0, centre.x - frame.maxX))
        let dy = max(frame.minY - centre.y, max(0, centre.y - frame.maxY))
        let distance = dx * dx + dy * dy
        if overlap > bestOverlap || (overlap == 0 && bestOverlap == 0 && distance < bestDistance) {
            bestIndex = index
            bestOverlap = overlap
            bestDistance = distance
        }
    }
    return bestIndex
}
