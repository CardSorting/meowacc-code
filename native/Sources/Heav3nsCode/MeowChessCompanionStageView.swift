// [LAYER: UI]
import AppKit
import Foundation

/// Living animated Meow Nocturne Nekomimi Chess Companion Stage.
/// Renders the active opponent's Chess-Edition artwork with deterministic mood states,
/// damped-spring tactile bounce, restrained breathing/thinking aura, and bounded celebration
/// sparkles. Automatically suspends to 0 FPS when idle, occluded, paused, or under Reduce Motion.
final class MeowChessCompanionStageView: NSView {
    private struct Sparkle {
        var x: CGFloat
        var y: CGFloat
        var vx: CGFloat
        var vy: CGFloat
        var life: CGFloat
        var size: CGFloat
    }

    var onTapped: (() -> Void)?

    private(set) var companionID: CompanionID = .kuroha
    private(set) var mood: ChessCompanionMood = .welcome
    private(set) var isAnimating: Bool = false
    private(set) var interactionCount: Int = 0

    var ambientMotionEnabled: Bool = true { didSet { syncTimer() } }
    var reduceMotionOverride: Bool? { didSet { syncTimer() } }
    var assetResolver: MeowChessAssetResolver = .shared

    private var phase: CGFloat = 0
    private var bounceY: CGFloat = 0
    private var bounceVel: CGFloat = 0
    private var hoverAmount: CGFloat = 0
    private var isHovered: Bool = false
    private var activeReactionTicks: Int = 0
    private var sparkles = [Sparkle]()
    private let maxSparkles = 14
    private var motionToken: UUID?
    var motionScheduler: MeowChessMotionScheduler = .shared
    private var trackingAreaRef: NSTrackingArea?
    private var reduceMotionObserver: NSObjectProtocol?
    private var occlusionObserver: NSObjectProtocol?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.cornerRadius = 12
        layer?.masksToBounds = true
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        updateAccessibility()

        reduceMotionObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.syncTimer()
            self?.needsDisplay = true
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        motionScheduler.unsubscribe(motionToken)
        motionToken = nil
        isAnimating = false
        sparkles.removeAll()
        onTapped = nil
        if let trackingAreaRef { removeTrackingArea(trackingAreaRef); self.trackingAreaRef = nil }
        if let reduceMotionObserver { NSWorkspace.shared.notificationCenter.removeObserver(reduceMotionObserver); self.reduceMotionObserver = nil }
        if let occlusionObserver { NotificationCenter.default.removeObserver(occlusionObserver); self.occlusionObserver = nil }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingAreaRef { removeTrackingArea(trackingAreaRef) }
        let area = NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self, userInfo: nil)
        addTrackingArea(area)
        trackingAreaRef = area
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let occlusionObserver { NotificationCenter.default.removeObserver(occlusionObserver); self.occlusionObserver = nil }
        if let window {
            occlusionObserver = NotificationCenter.default.addObserver(
                forName: NSWindow.didChangeOcclusionStateNotification,
                object: window,
                queue: .main
            ) { [weak self] _ in
                self?.syncTimer()
            }
        }
        syncTimer()
    }

    override func mouseEntered(with event: NSEvent) {
        isHovered = true
        NSCursor.pointingHand.push()
        syncTimer()
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        isHovered = false
        NSCursor.pop()
        syncTimer()
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        triggerReaction(celebrate: false)
        onTapped?()
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 36 || event.keyCode == 49 {
            triggerReaction(celebrate: false)
            onTapped?()
            return
        }
        super.keyDown(with: event)
    }

    func update(companionID: CompanionID, mood: ChessCompanionMood) {
        let changed = self.companionID != companionID || self.mood != mood
        self.companionID = companionID
        self.mood = mood
        if changed {
            switch mood {
            case .celebrating, .victory:
                triggerReaction(celebrate: true)
            case .hinting, .encouraging, .welcome:
                triggerReaction(celebrate: false)
            default:
                break
            }
        }
        updateAccessibility()
        syncTimer()
        needsDisplay = true
    }

    func triggerReaction(celebrate: Bool) {
        interactionCount += 1
        let reduced = reduceMotionOverride ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard ambientMotionEnabled, !reduced else {
            needsDisplay = true
            return
        }
        bounceVel = celebrate ? -5.2 : -3.6
        activeReactionTicks = celebrate ? 56 : 24
        spawnSparkles(count: celebrate ? 10 : 5)
        syncTimer()
        needsDisplay = true
    }

    private func spawnSparkles(count: Int) {
        let originX = min(bounds.height * 0.55, 56)
        let originY = bounds.height * 0.45
        let angles: [CGFloat] = [-2.6, -2.1, -1.6, -1.1, -0.5, -2.9, -0.8, -1.9, -1.3, -2.3]
        for i in 0..<count {
            if sparkles.count >= maxSparkles { sparkles.removeFirst() }
            let a = angles[i % angles.count]
            let spd: CGFloat = 0.9 + CGFloat(i % 3) * 0.45
            sparkles.append(Sparkle(
                x: originX + CGFloat((i % 3) - 1) * 10,
                y: originY + CGFloat((i % 2) - 1) * 6,
                vx: cos(a) * spd,
                vy: sin(a) * spd - 0.3,
                life: 1.0,
                size: i % 2 == 0 ? 4.0 : 2.5
            ))
        }
    }

    private func updateAccessibility() {
        let persona = MeowChessPersona.forCompanion(companionID)
        setAccessibilityLabel("\(companionID.profile.name), \(persona.honestTierLabel), \(mood.accessibleDescription). Activate to interact.")
        toolTip = "\(companionID.profile.name) — \(persona.honestTierLabel)\n\(persona.searchSpecSummary)"
    }

    var shouldAnimateNow: Bool {
        let reduced = reduceMotionOverride ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard ambientMotionEnabled, !reduced, !isHiddenOrHasHiddenAncestor else { return false }
        if let window {
            guard window.isVisible, !window.isMiniaturized, window.occlusionState.contains(.visible) else { return false }
        }
        if mood == .thinking || mood == .hinting { return true }
        let hoverMoving = (isHovered && hoverAmount < 0.99) || (!isHovered && hoverAmount > 0.01)
        return activeReactionTicks > 0 || !sparkles.isEmpty || abs(bounceY) > 0.04 || hoverMoving
    }

    func syncTimer() {
        let want = shouldAnimateNow
        if want && motionToken == nil {
            isAnimating = true
            motionToken = motionScheduler.subscribe(cadence: .ambient24Hz) { [weak self] _ in
                self?.stepFrame()
            }
        } else if !want {
            motionScheduler.unsubscribe(motionToken)
            motionToken = nil
            isAnimating = false
            bounceY = 0
            bounceVel = 0
            sparkles.removeAll()
            hoverAmount = isHovered ? 1.0 : 0.0
        }
    }

    private func stepFrame() {
        let dt: CGFloat = CGFloat(1.0 / MeowNocturneMotion.companionFps)
        phase += 0.14
        if phase > 10_000 { phase = 0 }

        let targetHover: CGFloat = isHovered ? 1.0 : 0.0
        hoverAmount += (targetHover - hoverAmount) * 0.28

        let accel = -150.0 * bounceY - 15.0 * bounceVel
        bounceVel += accel * dt
        bounceY += bounceVel * dt
        if abs(bounceY) < 0.03 && abs(bounceVel) < 0.05 { bounceY = 0; bounceVel = 0 }

        if !sparkles.isEmpty {
            for i in sparkles.indices {
                sparkles[i].x += sparkles[i].vx
                sparkles[i].y += sparkles[i].vy
                sparkles[i].vy -= 0.02
                sparkles[i].life -= 0.036
            }
            sparkles.removeAll { $0.life <= 0 }
        }

        if activeReactionTicks > 0 { activeReactionTicks -= 1 }
        if !shouldAnimateNow { syncTimer() }
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext, bounds.width > 40, bounds.height > 40 else { return }
        let rect = bounds
        let accent = mood.accentColor
        let persona = MeowChessPersona.forCompanion(companionID)

        // 1. Layered Meow Nocturne surface gradient
        if let grad = NSGradient(starting: MeowNocturnePalette.surfaceGlass, ending: MeowNocturnePalette.canvasBase) {
            grad.draw(in: rect, angle: 110)
        }

        // Subtle atmospheric violet halo behind portrait
        ctx.saveGState()
        let glowAlpha: CGFloat = 0.14 + hoverAmount * 0.10 + (mood == .thinking && isAnimating ? 0.06 * sin(phase * 1.4) : 0)
        ctx.setFillColor(accent.withAlphaComponent(glowAlpha).cgColor)
        ctx.fillEllipse(in: CGRect(x: -14, y: -12, width: rect.height * 1.35, height: rect.height * 1.35))
        ctx.restoreGState()

        // 2. Living Chess-Edition Portrait with gentle breathing & tactile spring
        let pad: CGFloat = 8
        let side = max(44, min(rect.height - pad * 2, 74))
        let breathe: CGFloat = (isAnimating && (mood == .thinking || mood == .hinting)) ? sin(phase * 0.9) * 1.35 : 0
        let avatarRect = CGRect(x: pad, y: (rect.height - side) * 0.5 + bounceY + breathe - hoverAmount * 0.8, width: side, height: side)
        let corner: CGFloat = 10

        ctx.saveGState()
        let rim = NSBezierPath(roundedRect: avatarRect.insetBy(dx: -1.4, dy: -1.4), xRadius: corner + 1.4, yRadius: corner + 1.4)
        accent.withAlphaComponent(0.55 + hoverAmount * 0.35).setStroke()
        rim.lineWidth = 1.6
        rim.stroke()

        let clip = NSBezierPath(roundedRect: avatarRect, xRadius: corner, yRadius: corner)
        clip.addClip()
        if let img = assetResolver.chessPortrait(for: companionID) {
            img.draw(in: avatarRect, from: .zero, operation: .sourceOver, fraction: 1.0, respectFlipped: true, hints: nil)
        }
        ctx.restoreGState()

        // 3. Companion identity, calibrated rating & live deterministic mood pill (never overlaps portrait!)
        let textX = avatarRect.maxX + 10
        let textW = max(20, rect.width - textX - 10)

        let nameAttr = NSAttributedString(
            string: companionID.profile.name,
            attributes: [.font: MeowNocturneTypography.personaName, .foregroundColor: MeowNocturnePalette.textPearl]
        )
        nameAttr.draw(in: CGRect(x: textX, y: 10, width: textW, height: 18))

        let metaAttr = NSAttributedString(
            string: persona.honestTierLabel,
            attributes: [.font: MeowNocturneTypography.personaMeta, .foregroundColor: MeowNocturnePalette.textSilver]
        )
        metaAttr.draw(in: CGRect(x: textX, y: 29, width: textW, height: 15))

        // Crisp mood pill
        let pillStr = NSAttributedString(
            string: mood.badgeLabel,
            attributes: [.font: NSFont.systemFont(ofSize: 10, weight: .semibold), .foregroundColor: accent]
        )
        let pillSz = pillStr.size()
        let pillRect = CGRect(x: textX, y: 50, width: min(textW, pillSz.width + 14), height: 18)
        let pillPath = NSBezierPath(roundedRect: pillRect, xRadius: 9, yRadius: 9)
        accent.withAlphaComponent(0.16).setFill()
        pillPath.fill()
        accent.withAlphaComponent(0.42).setStroke()
        pillPath.lineWidth = 0.8
        pillPath.stroke()
        pillStr.draw(at: NSPoint(x: pillRect.minX + 7, y: pillRect.minY + 2.5))

        // Animated thinking dots right next to mood pill when calculating
        if mood == .thinking && isAnimating {
            for i in 0..<3 {
                let wave = 0.35 + 0.65 * max(0, sin(phase * 1.8 - CGFloat(i) * 0.7))
                ctx.setFillColor(MeowNocturnePalette.lavenderHighlight.withAlphaComponent(wave).cgColor)
                ctx.fillEllipse(in: CGRect(x: pillRect.maxX + 6 + CGFloat(i) * 6, y: pillRect.midY - 2, width: 3.6, height: 3.6))
            }
        }

        // 4. Bounded tactile sparkles
        for s in sparkles {
            let alpha = max(0, min(1, s.life))
            drawDiamondStar(at: CGPoint(x: s.x, y: s.y), radius: s.size * alpha, color: accent.withAlphaComponent(alpha * 0.9), ctx: ctx)
        }

        // 5. Fine Nocturne border
        let outer = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 12, yRadius: 12)
        (isHovered ? MeowNocturnePalette.borderAccent : MeowNocturnePalette.borderSubtle).setStroke()
        outer.lineWidth = 1.0
        outer.stroke()
    }

    private func drawDiamondStar(at c: CGPoint, radius r: CGFloat, color: NSColor, ctx: CGContext) {
        ctx.saveGState()
        ctx.setFillColor(color.cgColor)
        let p = CGMutablePath()
        p.move(to: CGPoint(x: c.x, y: c.y - r))
        p.addLine(to: CGPoint(x: c.x + r * 0.35, y: c.y - r * 0.35))
        p.addLine(to: CGPoint(x: c.x + r, y: c.y))
        p.addLine(to: CGPoint(x: c.x + r * 0.35, y: c.y + r * 0.35))
        p.addLine(to: CGPoint(x: c.x, y: c.y + r))
        p.addLine(to: CGPoint(x: c.x - r * 0.35, y: c.y + r * 0.35))
        p.addLine(to: CGPoint(x: c.x - r, y: c.y))
        p.addLine(to: CGPoint(x: c.x - r * 0.35, y: c.y - r * 0.35))
        p.closeSubpath()
        ctx.addPath(p)
        ctx.fillPath()
        ctx.restoreGState()
    }
}
