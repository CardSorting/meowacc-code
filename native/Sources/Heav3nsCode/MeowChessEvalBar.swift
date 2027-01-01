// [LAYER: UI]
import AppKit
import Foundation

/// Lichess/Chess.com-style vertical deterministic evaluation bar.
/// Strictly reflects engine-calculated centipawns / mate distance — never fabricated.
final class MeowChessEvalBar: NSView {
    private(set) var whiteCentipawns: Int = 0
    private(set) var mateInPlies: Int? = nil
    var boardFlipped: Bool = false { didSet { needsDisplay = true } }
    private var alignedTopInset: CGFloat = 2
    private var alignedHeight: CGFloat? = nil

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.levelIndicator)
        setAccessibilityLabel("Deterministic chess engine evaluation")
        update(analysis: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        // Explicit lifecycle hook per Joyzoning SPI-110
    }

    func update(analysis: ChessEngineAnalysis?) {
        whiteCentipawns = analysis?.whiteCentipawns ?? 0
        mateInPlies = analysis?.mateInPlies
        let label = analysis?.formattedScore ?? "0.0"
        setAccessibilityValue("Engine evaluation \(label)")
        toolTip = "Engine evaluation (White perspective): \(label)"
        needsDisplay = true
    }

    /// Fraction of the bar filled with White advantage (`0.04...0.96`, or `0.0`/`1.0` on forced mate).
    var whiteFillFraction: CGFloat {
        if let mate = mateInPlies {
            return mate > 0 ? 1.0 : 0.0
        }
        let logistic = 1.0 / (1.0 + exp(-Double(whiteCentipawns) / 400.0))
        return CGFloat(max(0.04, min(0.96, logistic)))
    }

    func alignToBoardFrame(minY: CGFloat, height: CGFloat) {
        guard height >= 64 else { return }
        if abs(alignedTopInset - minY) > 0.5 || abs((alignedHeight ?? 0) - height) > 0.5 {
            alignedTopInset = minY
            alignedHeight = height
            needsDisplay = true
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext, bounds.width >= 10, bounds.height >= 40 else { return }

        let barY = alignedHeight != nil ? max(2, alignedTopInset) : 2
        let barH = alignedHeight.map { min(bounds.height - barY - 2, $0) } ?? (bounds.height - 4)
        guard barH >= 40 else { return }
        let barRect = CGRect(x: 1, y: barY, width: bounds.width - 2, height: barH)
        let clipPath = NSBezierPath(roundedRect: barRect, xRadius: 5, yRadius: 5)
        ctx.saveGState()
        clipPath.addClip()

        let darkColor = NSColor(calibratedRed: 0.14, green: 0.15, blue: 0.20, alpha: 1)
        let lightColor = NSColor(calibratedRed: 0.94, green: 0.95, blue: 0.98, alpha: 1)

        // Fill dark base
        ctx.setFillColor(darkColor.cgColor)
        ctx.fill(barRect)

        // Fill white portion from bottom (standard White perspective) or top (flipped Black perspective)
        let frac = whiteFillFraction
        let whiteH = barRect.height * frac
        let whiteRect = boardFlipped
            ? CGRect(x: barRect.minX, y: barRect.minY, width: barRect.width, height: whiteH)
            : CGRect(x: barRect.minX, y: barRect.maxY - whiteH, width: barRect.width, height: whiteH)
        ctx.setFillColor(lightColor.cgColor)
        ctx.fill(whiteRect)

        // Subtle center equality notch
        ctx.setFillColor(NSColor.controlAccentColor.withAlphaComponent(0.55).cgColor)
        ctx.fill(CGRect(x: barRect.minX, y: barRect.midY - 0.75, width: barRect.width, height: 1.5))

        // Compact numeric score at the winning end
        let scoreText: String
        if let mate = mateInPlies {
            scoreText = "M\(max(1, (abs(mate) + 1) / 2))"
        } else {
            let pawns = abs(Double(whiteCentipawns) / 100.0)
            scoreText = pawns >= 10 ? String(format: "%.0f", pawns) : String(format: "%.1f", pawns)
        }
        let whiteAhead = (mateInPlies ?? whiteCentipawns) >= 0
        let textColor = whiteAhead ? darkColor : lightColor
        let attr = NSAttributedString(
            string: scoreText,
            attributes: [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 8.5, weight: .bold),
                .foregroundColor: textColor
            ]
        )
        let sz = attr.size()
        let drawAtBottom = whiteAhead ? !boardFlipped : boardFlipped
        let y = drawAtBottom ? (barRect.maxY - sz.height - 3) : (barRect.minY + 3)
        attr.draw(at: NSPoint(x: barRect.midX - sz.width * 0.5, y: y))

        ctx.restoreGState()

        NSColor.separatorColor.withAlphaComponent(0.6).setStroke()
        clipPath.lineWidth = 1.0
        clipPath.stroke()
    }
}
