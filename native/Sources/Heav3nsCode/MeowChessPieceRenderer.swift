// [LAYER: UI]
import AppKit
import Foundation

/// Dedicated high-DPI chess piece rendering abstraction.
/// Draws custom Meow Nocturne Staunton sprites with consistent proportional padding and tactile
/// elevation shadows, falling back automatically to styled Unicode glyphs if any sprite is absent.
final class MeowChessPieceRenderer {
    static let shared = MeowChessPieceRenderer()

    var assetResolver: MeowChessAssetResolver

    init(assetResolver: MeowChessAssetResolver = .shared) {
        self.assetResolver = assetResolver
    }

    deinit { dispose() }

    func dispose() {
        // Explicit lifecycle hook per Joyzoning SPI-110
    }

    func usesCustomSprite(for piece: ChessPiece) -> Bool {
        assetResolver.chessPieceSprite(for: piece) != nil
    }

    func draw(
        _ piece: ChessPiece,
        in rect: CGRect,
        onDarkSquare: Bool = false,
        elevated: Bool,
        alpha: CGFloat = 1.0,
        in ctx: CGContext
    ) {
        if let sprite = assetResolver.chessPieceSprite(for: piece) {
            drawSprite(sprite, piece: piece, in: rect, onDarkSquare: onDarkSquare, elevated: elevated, alpha: alpha, ctx: ctx)
        } else {
            drawUnicodeFallback(piece, in: rect, elevated: elevated, alpha: alpha)
        }
    }

    /// Authentic Staunton proportional hierarchy: King tallest -> Pawn compact & balanced.
    private func scaleFactor(for kind: ChessPieceKind) -> CGFloat {
        switch kind {
        case .king: return 0.94
        case .queen: return 0.90
        case .bishop: return 0.85
        case .knight: return 0.83
        case .rook: return 0.79
        case .pawn: return 0.70
        }
    }

    private func drawSprite(
        _ sprite: NSImage,
        piece: ChessPiece,
        in rect: CGRect,
        onDarkSquare: Bool,
        elevated: Bool,
        alpha: CGFloat,
        ctx: CGContext
    ) {
        let scale = scaleFactor(for: piece.kind)
        let side = min(rect.width, rect.height) * scale
        // Align all pieces along a shared visual baseline near the bottom of the square
        let bottomInset = rect.height * 0.05
        let drawRect = CGRect(
            x: rect.midX - side * 0.5,
            y: rect.maxY - bottomInset - side,
            width: side,
            height: side
        )

        ctx.saveGState()
        NSGraphicsContext.current?.imageInterpolation = .high
        if piece.color == .black && onDarkSquare && !elevated {
            // Subtle luminous silver-lavender rim separation so obsidian pieces pop crisply on dark squares
            ctx.setShadow(
                offset: .zero,
                blur: 3.2,
                color: NSColor(calibratedRed: 0.86, green: 0.82, blue: 1.0, alpha: 0.42 * alpha).cgColor
            )
        } else {
            let shadowBlur: CGFloat = elevated ? 9.0 : 3.0
            let shadowOffset = CGSize(width: 0, height: elevated ? -5.0 : -1.8)
            let shadowAlpha: CGFloat = elevated ? 0.52 : 0.34
            ctx.setShadow(offset: shadowOffset, blur: shadowBlur, color: NSColor.black.withAlphaComponent(shadowAlpha * alpha).cgColor)
        }
        sprite.draw(in: drawRect, from: .zero, operation: .sourceOver, fraction: alpha, respectFlipped: true, hints: nil)
        ctx.restoreGState()
    }

    private func drawUnicodeFallback(_ piece: ChessPiece, in rect: CGRect, elevated: Bool, alpha: CGFloat) {
        let fontSize = rect.width * 0.72
        let font = NSFont.systemFont(ofSize: fontSize, weight: .regular)
        let shadow = NSShadow()
        shadow.shadowOffset = NSSize(width: 0, height: elevated ? -4.5 : -1.5)
        shadow.shadowBlurRadius = elevated ? 7 : 2.5
        shadow.shadowColor = NSColor.black.withAlphaComponent((elevated ? 0.50 : 0.32) * alpha)

        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: (piece.color == .white ? NSColor(calibratedWhite: 0.99, alpha: alpha) : NSColor(calibratedWhite: 0.08, alpha: alpha)),
            .strokeColor: piece.color == .white ? NSColor(calibratedWhite: 0.14, alpha: 0.94 * alpha) : NSColor(calibratedRed: 0.90, green: 0.86, blue: 0.98, alpha: 0.40 * alpha),
            .strokeWidth: piece.color == .white ? -2.2 : -1.0,
            .shadow: shadow
        ]
        let str = NSAttributedString(string: piece.glyph, attributes: attrs)
        let size = str.size()
        str.draw(at: NSPoint(x: rect.midX - size.width * 0.5, y: rect.midY - size.height * 0.5 - 1))
    }
}
