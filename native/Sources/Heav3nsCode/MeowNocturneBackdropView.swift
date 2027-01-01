// [LAYER: UI]
import AppKit
import Foundation

/// Restrained atmospheric Meow Nocturne studio backdrop.
/// Composites the production `ChessNocturneBackdrop` artwork under a controlled obsidian-violet
/// depth veil so the foreground 8x8 chessboard and typography maintain crisp legibility.
final class MeowNocturneBackdropView: NSView {
    var assetResolver: MeowChessAssetResolver = .shared
    var atmosphere: ChessEnvironmentAtmosphere = .calm {
        didSet { if oldValue != atmosphere { needsDisplay = true } }
    }

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.cornerRadius = 12
        layer?.masksToBounds = true
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        // Explicit lifecycle hook per Joyzoning SPI-110
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext, bounds.width > 10, bounds.height > 10 else { return }

        // 1. Base Nocturne obsidian-violet gradient
        if let grad = NSGradient(starting: MeowNocturnePalette.canvasTop, ending: MeowNocturnePalette.canvasBase) {
            grad.draw(in: bounds, angle: 115)
        }

        // 2. Aspect-fill atmospheric backdrop artwork at restrained opacity
        if let backdrop = assetResolver.nocturneBackdrop() {
            let imgSize = backdrop.size
            if imgSize.width > 0 && imgSize.height > 0 {
                let scale = max(bounds.width / imgSize.width, bounds.height / imgSize.height)
                let drawW = imgSize.width * scale
                let drawH = imgSize.height * scale
                let drawRect = CGRect(
                    x: (bounds.width - drawW) * 0.5,
                    y: (bounds.height - drawH) * 0.5,
                    width: drawW,
                    height: drawH
                )
                backdrop.draw(in: drawRect, from: .zero, operation: .sourceOver, fraction: 0.42, respectFlipped: true, hints: nil)
            }
        }

        // 3. Soft center darkening veil + unified game-state rim atmosphere
        ctx.saveGState()
        let veil = NSColor(calibratedRed: 0.05, green: 0.04, blue: 0.09, alpha: 0.46)
        ctx.setFillColor(veil.cgColor)
        ctx.fill(bounds)

        // Subtle atmospheric perimeter luminescence reflecting current game state (check/victory/focused)
        if atmosphere != .calm {
            let glow = atmosphere.rimTint.withAlphaComponent(atmosphere.edgeGlowAlpha)
            ctx.setFillColor(glow.cgColor)
            ctx.fill(CGRect(x: 0, y: 0, width: bounds.width, height: 3))
            ctx.fill(CGRect(x: 0, y: bounds.height - 3, width: bounds.width, height: 3))
        }

        // Subtle architectural rim border
        let border = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 12, yRadius: 12)
        atmosphere.rimTint.setStroke()
        border.lineWidth = 1.0
        border.stroke()
        ctx.restoreGState()
    }
}
