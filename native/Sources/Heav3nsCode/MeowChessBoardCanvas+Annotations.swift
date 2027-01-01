// [LAYER: UI]
import AppKit
import Foundation

struct ChessBoardArrow: Equatable, Hashable {
    let from: ChessSquare
    let to: ChessSquare
}

extension MeowChessBoardCanvas {
    /// Draws a crisp tactical or engine-hint vector arrow between two board squares.
    func drawBoardArrow(
        from: ChessSquare,
        to: ChessSquare,
        color: NSColor,
        in bRect: CGRect,
        cell: CGFloat,
        ctx: CGContext
    ) {
        let rFrom = squareRect(for: from, in: bRect)
        let rTo = squareRect(for: to, in: bRect)
        let start = CGPoint(x: rFrom.midX, y: rFrom.midY)
        let end = CGPoint(x: rTo.midX, y: rTo.midY)
        let dx = end.x - start.x, dy = end.y - start.y
        let dist = hypot(dx, dy)
        guard dist > 1 else { return }

        let ux = dx / dist, uy = dy / dist
        let headLen = max(14, cell * 0.34)
        let headHalfW = max(9, cell * 0.22)
        let shaftEnd = CGPoint(x: end.x - ux * headLen * 0.72, y: end.y - uy * headLen * 0.72)

        ctx.saveGState()
        ctx.setStrokeColor(color.cgColor)
        ctx.setFillColor(color.cgColor)
        ctx.setLineWidth(max(5, cell * 0.13))
        ctx.setLineCap(.round)
        ctx.move(to: start)
        ctx.addLine(to: shaftEnd)
        ctx.strokePath()

        let px = -uy, py = ux
        let baseCenter = CGPoint(x: end.x - ux * headLen, y: end.y - uy * headLen)
        let left = CGPoint(x: baseCenter.x + px * headHalfW, y: baseCenter.y + py * headHalfW)
        let right = CGPoint(x: baseCenter.x - px * headHalfW, y: baseCenter.y - py * headHalfW)
        ctx.move(to: end)
        ctx.addLine(to: left)
        ctx.addLine(to: right)
        ctx.closePath()
        ctx.fillPath()
        ctx.restoreGState()
    }

    func toggleAnnotatedArrow(from: ChessSquare, to: ChessSquare) {
        guard from != to else { return }
        let arrow = ChessBoardArrow(from: from, to: to)
        if let idx = annotatedArrows.firstIndex(of: arrow) {
            annotatedArrows.remove(at: idx)
        } else {
            if annotatedArrows.count >= 16 { annotatedArrows.removeFirst() }
            annotatedArrows.append(arrow)
        }
        needsDisplay = true
    }

    func clearBoardAnnotations() {
        guard !annotatedSquares.isEmpty || !annotatedArrows.isEmpty else { return }
        annotatedSquares.removeAll()
        annotatedArrows.removeAll()
        rightDragOrigin = nil
        needsDisplay = true
    }
}
