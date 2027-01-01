// [LAYER: UI]
import AppKit
import Foundation

/// Lightweight, high-craft 2D CoreGraphics living Meow/ACC companion stage with damped-spring
/// interactivity, hover response, bounded particle effects, and strict execution-truth subordination.
/// Drops to 0 FPS automatically when idle, occluded, paused, disconnected, or under Reduce Motion.
final class CompanionAtelierCanvasView: NSView {
    enum PresentationSize {
        case headerInline    // Ultra-compact merged header bar (84x46 or 46x46)
        case compactStrip    // Standard compact tile
        case workstationCard // Multi-agent overview card
        case studioPreview   // Popover / Atelier studio preview
    }

    private struct SparkleParticle {
        var x: CGFloat
        var y: CGFloat
        var vx: CGFloat
        var vy: CGFloat
        var life: CGFloat      // 1.0 -> 0.0
        var radius: CGFloat
        var isStar: Bool
    }

    var onCompanionTapped: (() -> Void)?
    var onCompanionSecondaryClicked: (() -> Void)?

    private(set) var profile: CompanionProfile = CompanionCatalog.profile(for: .kuroha)
    private(set) var fashion: CompanionFashionConfig = CompanionCatalog.profile(for: .kuroha).defaultFashion
    private(set) var environmentTheme: AtelierEnvironmentTheme = .felineWorkshop
    private(set) var snapshot: ExecutionTelemetrySnapshot = .idle(workspaceID: "default", workspaceName: "Workspace", connected: true)
    private(set) var expression: CompanionExpression = .resting
    private(set) var isAnimating: Bool = false
    private(set) var interactionCount: Int = 0

    var presentationSize: PresentationSize = .headerInline { didSet { needsDisplay = true } }
    var animationsAllowedByMode: Bool = true { didSet { syncAnimationTimer() } }
    var animationsPausedByUser: Bool = false { didSet { syncAnimationTimer() } }
    var reduceMotionOverride: Bool? { didSet { syncAnimationTimer() } }
    var assetResolver: CompanionAssetResolver = .shared

    private var phaseTick: CGFloat = 0
    private var celebrationTicksRemaining: Int = 0
    private var reactionTicksRemaining: Int = 0
    private var bounceOffset: CGFloat = 0
    private var bounceVelocity: CGFloat = 0
    private var hoverAmount: CGFloat = 0
    private var isHovered: Bool = false
    private var particles = [SparkleParticle]()
    private let maxParticles = 14
    private var lastActivityKind: ExecutionActivityKind = .idle
    private var animationTimer: Timer?
    private var trackingAreaRef: NSTrackingArea?
    private var reduceMotionObserver: NSObjectProtocol?
    private var windowOcclusionObserver: NSObjectProtocol?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = 10
        layer?.masksToBounds = true
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        reduceMotionObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.syncAnimationTimer()
            self?.needsDisplay = true
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        animationTimer?.invalidate()
        animationTimer = nil
        isAnimating = false
        particles.removeAll()
        onCompanionTapped = nil
        onCompanionSecondaryClicked = nil
        if let trackingAreaRef {
            removeTrackingArea(trackingAreaRef)
            self.trackingAreaRef = nil
        }
        if let reduceMotionObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(reduceMotionObserver)
            self.reduceMotionObserver = nil
        }
        if let windowOcclusionObserver {
            NotificationCenter.default.removeObserver(windowOcclusionObserver)
            self.windowOcclusionObserver = nil
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingAreaRef { removeTrackingArea(trackingAreaRef) }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingAreaRef = area
    }

    override func mouseEntered(with event: NSEvent) {
        isHovered = true
        NSCursor.pointingHand.push()
        syncAnimationTimer()
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        isHovered = false
        NSCursor.pop()
        syncAnimationTimer()
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.control) {
            onCompanionSecondaryClicked?()
            return
        }
        triggerInteractiveReaction()
        onCompanionTapped?()
    }

    override func rightMouseDown(with event: NSEvent) {
        onCompanionSecondaryClicked?()
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 36 || event.keyCode == 49 { // Return or Space
            triggerInteractiveReaction()
            onCompanionTapped?()
            return
        }
        super.keyDown(with: event)
    }

    /// Triggers a calm, bounded tactile spring bounce and starlight micro-burst when the user clicks/pets the companion.
    /// Respects Reduce Motion & paused state (updates count and fires callback without motion when reduced).
    func triggerInteractiveReaction() {
        interactionCount += 1
        let reduceMotion = reduceMotionOverride ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard animationsAllowedByMode, !animationsPausedByUser, !reduceMotion, snapshot.activityKind != .disconnected else {
            needsDisplay = true
            return
        }
        bounceVelocity = -4.2
        reactionTicksRemaining = 26
        spawnSparkles(count: 6, originX: min(bounds.width * 0.35, 34), originY: bounds.height * 0.42)
        syncAnimationTimer()
        needsDisplay = true
    }

    private func spawnSparkles(count: Int, originX: CGFloat, originY: CGFloat) {
        let angles: [CGFloat] = [-2.5, -2.0, -1.5, -1.0, -0.6, -2.8]
        for i in 0..<count {
            if particles.count >= maxParticles { particles.removeFirst() }
            let angle = angles[i % angles.count] + CGFloat(i % 3) * 0.12
            let speed: CGFloat = 0.8 + CGFloat(i % 3) * 0.45
            particles.append(SparkleParticle(
                x: originX + CGFloat((i % 3) - 1) * 8,
                y: originY + CGFloat((i % 2) - 1) * 4,
                vx: cos(angle) * speed,
                vy: sin(angle) * speed - 0.35,
                life: 1.0,
                radius: i % 2 == 0 ? 3.2 : 2.1,
                isStar: i % 2 == 0
            ))
        }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let windowOcclusionObserver {
            NotificationCenter.default.removeObserver(windowOcclusionObserver)
            self.windowOcclusionObserver = nil
        }
        if let window {
            windowOcclusionObserver = NotificationCenter.default.addObserver(
                forName: NSWindow.didChangeOcclusionStateNotification,
                object: window,
                queue: .main
            ) { [weak self] _ in
                self?.syncAnimationTimer()
            }
        }
        syncAnimationTimer()
    }

    func update(
        profile: CompanionProfile,
        fashion: CompanionFashionConfig,
        environment: AtelierEnvironmentTheme,
        snapshot: ExecutionTelemetrySnapshot
    ) {
        let transitionedToCompleted = snapshot.activityKind == .completed && lastActivityKind != .completed
        let stateChanged = snapshot.activityKind != lastActivityKind
        self.profile = profile
        self.fashion = fashion
        self.environmentTheme = environment
        self.snapshot = snapshot
        self.expression = CompanionDialogueEngine.expression(for: snapshot.activityKind)
        self.lastActivityKind = snapshot.activityKind

        if transitionedToCompleted {
            celebrationTicksRemaining = 84 // ~3.5s at 24fps, then settles cleanly to 0 FPS
            bounceVelocity = -4.6
            spawnSparkles(count: 8, originX: max(22, bounds.width * 0.32), originY: max(18, bounds.height * 0.45))
        } else if stateChanged && snapshot.activityKind.isConfirmedActiveWork {
            bounceVelocity = -2.2
            reactionTicksRemaining = max(reactionTicksRemaining, 16)
        } else if snapshot.activityKind != .completed {
            celebrationTicksRemaining = 0
        }

        updateAccessibility()
        syncAnimationTimer()
        needsDisplay = true
    }

    private func updateAccessibility() {
        setAccessibilityLabel(
            "\(profile.name), \(profile.roleTitle), wearing \(fashion.outfitCollection.label), \(expression.accessibleStateLabel). Click to interact or right-click to customize."
        )
        let timingText = snapshot.timing.compactSummary(phase: snapshot.lifecyclePhase)
        let value = [snapshot.lifecyclePhase.displayLabel, snapshot.narrativeSummary, timingText]
            .filter { !$0.isEmpty }
            .joined(separator: ". ")
        setAccessibilityValue(value)
    }

    var shouldAnimateNow: Bool {
        let reduceMotion = reduceMotionOverride ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard animationsAllowedByMode, !animationsPausedByUser, !reduceMotion else { return false }
        guard !isHiddenOrHasHiddenAncestor else { return false }
        if let window {
            guard window.isVisible, !window.isMiniaturized, window.occlusionState.contains(.visible) else {
                return false
            }
        }
        switch snapshot.activityKind {
        case .disconnected, .unknown:
            return false
        case .completed:
            return celebrationTicksRemaining > 0 || reactionTicksRemaining > 0 || !particles.isEmpty
        case .idle, .cancelled, .failed:
            let hoverTransitioning = (isHovered && hoverAmount < 0.99) || (!isHovered && hoverAmount > 0.01)
            return reactionTicksRemaining > 0 || !particles.isEmpty || abs(bounceOffset) > 0.05 || hoverTransitioning
        default:
            return true
        }
    }

    func syncAnimationTimer() {
        let wantAnimate = shouldAnimateNow
        if wantAnimate && animationTimer == nil {
            isAnimating = true
            animationTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 24.0, repeats: true) { [weak self] _ in
                self?.stepAnimationFrame()
            }
        } else if !wantAnimate {
            animationTimer?.invalidate()
            animationTimer = nil
            isAnimating = false
            bounceOffset = 0
            bounceVelocity = 0
            particles.removeAll()
            hoverAmount = isHovered ? 1.0 : 0.0
        }
    }

    private func stepAnimationFrame() {
        let dt: CGFloat = 1.0 / 24.0
        phaseTick += 0.14
        if phaseTick > 10_000 { phaseTick = 0 }

        // Smooth hover interpolation
        let targetHover: CGFloat = isHovered ? 1.0 : 0.0
        hoverAmount += (targetHover - hoverAmount) * 0.28

        // Damped harmonic spring for tactile bounce
        let stiffness: CGFloat = 140.0
        let damping: CGFloat = 14.0
        let accel = -stiffness * bounceOffset - damping * bounceVelocity
        bounceVelocity += accel * dt
        bounceOffset += bounceVelocity * dt
        if abs(bounceOffset) < 0.03 && abs(bounceVelocity) < 0.05 {
            bounceOffset = 0
            bounceVelocity = 0
        }

        // Advance bounded sparkle particles
        if !particles.isEmpty {
            for i in particles.indices {
                particles[i].x += particles[i].vx
                particles[i].y += particles[i].vy
                particles[i].vy -= 0.025
                particles[i].life -= 0.045
            }
            particles.removeAll { $0.life <= 0 }
        }

        if celebrationTicksRemaining > 0 { celebrationTicksRemaining -= 1 }
        if reactionTicksRemaining > 0 { reactionTicksRemaining -= 1 }

        if !shouldAnimateNow { syncAnimationTimer() }
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let rect = bounds
        guard rect.width > 16, rect.height > 16 else { return }

        drawEnvironmentBackdrop(in: rect, ctx: ctx)
        drawCompanionPortrait(in: rect, ctx: ctx)
        if rect.width >= 72 {
            drawContextualActivityStage(in: rect, ctx: ctx)
        }
        drawSparkleParticles(ctx: ctx)
        drawBorderFrame(in: rect, ctx: ctx)
    }

    private func drawEnvironmentBackdrop(in rect: NSRect, ctx: CGContext) {
        let offline = snapshot.activityKind == .disconnected
        let top = offline ? NSColor(calibratedWhite: 0.13, alpha: 1) : environmentTheme.backdropTop
        let bottom = offline ? NSColor(calibratedWhite: 0.16, alpha: 1) : environmentTheme.backdropBottom
        if let gradient = NSGradient(starting: top, ending: bottom) {
            gradient.draw(in: rect, angle: 90)
        }

        // Subtle desk horizon edge
        let deskH = max(6, rect.height * 0.18)
        let deskY = rect.height - deskH
        ctx.saveGState()
        ctx.setFillColor(NSColor(calibratedRed: 0.05, green: 0.06, blue: 0.10, alpha: 0.72).cgColor)
        ctx.fill(CGRect(x: 0, y: deskY, width: rect.width, height: deskH))
        let accent = statusAccentColor()
        ctx.setFillColor(accent.withAlphaComponent(offline ? 0.18 : (0.34 + hoverAmount * 0.28)).cgColor)
        ctx.fill(CGRect(x: 0, y: deskY, width: rect.width, height: 1.0))

        // Subtle ambient rim glow behind active stage
        if !offline {
            let glowAlpha = 0.08 + hoverAmount * 0.12
            ctx.setFillColor(fashion.paletteTheme.accentColor.withAlphaComponent(glowAlpha).cgColor)
            ctx.fillEllipse(in: CGRect(x: -10, y: -8, width: rect.height * 1.25, height: rect.height * 1.25))
        }
        ctx.restoreGState()
    }

    private func drawCompanionPortrait(in rect: NSRect, ctx: CGContext) {
        let isSquareOnly = rect.width < 72
        let pad: CGFloat = presentationSize == .headerInline ? 3.5 : (presentationSize == .studioPreview ? 10 : 6)
        let maxSide = rect.height - pad * 2
        let side = max(28, min(maxSide, presentationSize == .studioPreview ? 104 : maxSide))

        let ambientBob: CGFloat = {
            guard isAnimating else { return 0 }
            switch snapshot.activityKind {
            case .implementing, .testing, .inspecting, .planning:
                return sin(phaseTick * 1.2) * 1.25
            case .waitingExternal, .queued, .awaitingInput:
                return sin(phaseTick * 0.65) * 0.9
            default:
                return 0
            }
        }()
        let lift = ambientBob + bounceOffset - hoverAmount * 0.8
        let frameX: CGFloat = isSquareOnly ? (rect.width - side) * 0.5 : pad + 1.5
        let frameY: CGFloat = max(2, (rect.height - side) * 0.5 + lift)
        let avatarRect = CGRect(x: frameX, y: frameY, width: side, height: side)
        let corner = min(10, side * 0.22)

        ctx.saveGState()
        // Crisp palette rim glow (no bulky dark bar covering chin!)
        let rimColor = statusAccentColor().withAlphaComponent(snapshot.activityKind == .disconnected ? 0.22 : (0.48 + hoverAmount * 0.40))
        let rimPath = NSBezierPath(roundedRect: avatarRect.insetBy(dx: -1.2, dy: -1.2), xRadius: corner + 1.2, yRadius: corner + 1.2)
        rimColor.setStroke()
        rimPath.lineWidth = 1.4
        rimPath.stroke()

        let clipPath = NSBezierPath(roundedRect: avatarRect, xRadius: corner, yRadius: corner)
        clipPath.addClip()

        if let portrait = assetResolver.portrait(for: profile, expression: expression) {
            let alpha: CGFloat = snapshot.activityKind == .disconnected ? 0.45 : 1.0
            portrait.draw(in: avatarRect, from: .zero, operation: .sourceOver, fraction: alpha, respectFlipped: true, hints: nil)
        } else {
            drawProgrammaticNekomimiFallback(in: avatarRect, ctx: ctx)
        }
        ctx.restoreGState()

        drawEarAccessoryGem(near: avatarRect, ctx: ctx)
    }

    private func drawEarAccessoryGem(near avatarRect: CGRect, ctx: CGContext) {
        guard fashion.earAccessory != .none else { return }
        ctx.saveGState()
        let size: CGFloat = max(6.5, min(9.5, avatarRect.width * 0.16))
        let cx = avatarRect.maxX - size * 0.35
        let cy = avatarRect.minY + size * 0.42
        let fill: NSColor
        switch fashion.earAccessory {
        case .none: fill = .clear
        case .cyberCuff: fill = NSColor(calibratedRed: 0.30, green: 0.88, blue: 0.98, alpha: 1)
        case .pearlClip: fill = NSColor(calibratedRed: 0.95, green: 0.97, blue: 1.0, alpha: 1)
        case .starlightStud: fill = NSColor(calibratedRed: 0.78, green: 0.66, blue: 1.0, alpha: 1)
        case .diagnosticClip: fill = NSColor(calibratedRed: 0.28, green: 0.88, blue: 0.64, alpha: 1)
        case .silkRibbon: fill = NSColor(calibratedRed: 0.94, green: 0.56, blue: 0.72, alpha: 1)
        case .compassPin: fill = NSColor(calibratedRed: 0.96, green: 0.72, blue: 0.34, alpha: 1)
        }
        // Subtle diamond jewel charm instead of a heavy circle
        let path = CGMutablePath()
        let r = size * 0.5
        path.move(to: CGPoint(x: cx, y: cy - r))
        path.addLine(to: CGPoint(x: cx + r, y: cy))
        path.addLine(to: CGPoint(x: cx, y: cy + r))
        path.addLine(to: CGPoint(x: cx - r, y: cy))
        path.closeSubpath()
        ctx.setFillColor(NSColor(calibratedRed: 0.07, green: 0.09, blue: 0.14, alpha: 0.92).cgColor)
        ctx.addPath(path)
        ctx.setLineWidth(2.0)
        ctx.setStrokeColor(NSColor(calibratedRed: 0.07, green: 0.09, blue: 0.14, alpha: 0.92).cgColor)
        ctx.strokePath()
        ctx.setFillColor(fill.cgColor)
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()
    }

    private func drawProgrammaticNekomimiFallback(in rect: CGRect, ctx: CGContext) {
        ctx.saveGState()
        ctx.setFillColor(NSColor(calibratedRed: 0.10, green: 0.12, blue: 0.18, alpha: 1).cgColor)
        ctx.fill(rect)
        let accent = fashion.paletteTheme.accentColor
        let headRect = rect.insetBy(dx: rect.width * 0.22, dy: rect.height * 0.24)
        let earPath = NSBezierPath()
        let earDrop: CGFloat = fashion.earStyle == .foldedVelvet ? 0.08 : 0.0
        earPath.move(to: NSPoint(x: headRect.minX + 2, y: headRect.minY + 6))
        earPath.line(to: NSPoint(x: headRect.minX + 3, y: rect.minY + rect.height * (0.08 + earDrop)))
        earPath.line(to: NSPoint(x: headRect.midX - 2, y: headRect.minY + 2))
        earPath.close()
        earPath.move(to: NSPoint(x: headRect.maxX - 2, y: headRect.minY + 6))
        earPath.line(to: NSPoint(x: headRect.maxX - 3, y: rect.minY + rect.height * (0.08 + earDrop)))
        earPath.line(to: NSPoint(x: headRect.midX + 2, y: headRect.minY + 2))
        earPath.close()
        accent.withAlphaComponent(0.75).setFill()
        earPath.fill()
        ctx.setFillColor(NSColor(calibratedRed: 0.94, green: 0.90, blue: 0.92, alpha: 1).cgColor)
        ctx.fillEllipse(in: headRect)
        let eyeY = headRect.midY - 1
        let eyeSize = max(2.5, headRect.width * 0.14)
        ctx.setFillColor(accent.cgColor)
        ctx.fillEllipse(in: CGRect(x: headRect.midX - headRect.width * 0.24, y: eyeY, width: eyeSize, height: eyeSize))
        ctx.fillEllipse(in: CGRect(x: headRect.midX + headRect.width * 0.10, y: eyeY, width: eyeSize, height: eyeSize))
        ctx.restoreGState()
    }

    private func drawContextualActivityStage(in rect: NSRect, ctx: CGContext) {
        let startX = min(rect.height + 6, rect.width * 0.52)
        let stage = CGRect(x: startX, y: 5, width: rect.width - startX - 6, height: rect.height - 10)
        guard stage.width >= 22 else { return }

        ctx.saveGState()
        let accent = statusAccentColor()
        let pulse = isAnimating ? (0.62 + 0.38 * sin(phaseTick * 1.1)) : 0.80

        switch snapshot.activityKind {
        case .implementing:
            let screen = CGRect(x: stage.minX, y: stage.midY - 11, width: min(stage.width, 32), height: 22)
            drawGlassPanel(screen, accent: accent, alpha: 0.20, ctx: ctx)
            let ratios: [CGFloat] = [0.75, 0.50, 0.85]
            for (idx, r) in ratios.enumerated() {
                let wave = isAnimating ? (0.78 + 0.22 * sin(phaseTick * 1.6 + CGFloat(idx) * 1.4)) : 1.0
                let w = max(4, (screen.width - 8) * r * wave)
                ctx.setFillColor(accent.withAlphaComponent(0.75).cgColor)
                ctx.fill(CGRect(x: screen.minX + 4, y: screen.minY + 4.5 + CGFloat(idx) * 5.2, width: w, height: 2.0))
            }

        case .testing:
            let board = CGRect(x: stage.minX, y: stage.midY - 12, width: min(stage.width, 32), height: 24)
            drawGlassPanel(board, accent: .systemGreen, alpha: 0.18, ctx: ctx)
            let rows = 3
            for i in 0..<rows {
                let c: NSColor = i < snapshot.completedChecksCount ? .systemGreen : (i < snapshot.completedChecksCount + snapshot.failedChecksCount ? .systemOrange : accent.withAlphaComponent(pulse))
                let y = board.minY + 4.5 + CGFloat(i) * 6.0
                ctx.setFillColor(c.cgColor)
                ctx.fillEllipse(in: CGRect(x: board.minX + 4, y: y, width: 3.5, height: 3.5))
                ctx.setFillColor(NSColor.white.withAlphaComponent(0.38).cgColor)
                ctx.fill(CGRect(x: board.minX + 10, y: y + 0.8, width: max(6, board.width - 14), height: 1.8))
            }

        case .inspecting, .planning:
            let card = CGRect(x: stage.minX + 2, y: stage.midY - 11, width: min(stage.width - 4, 28), height: 22)
            drawGlassPanel(card, accent: accent, alpha: 0.20, ctx: ctx)
            let scanProgress = isAnimating ? (0.5 + 0.5 * sin(phaseTick * 1.25)) : 0.45
            let scanY = card.minY + 3 + (card.height - 6) * scanProgress
            ctx.setFillColor(accent.withAlphaComponent(0.85).cgColor)
            ctx.fill(CGRect(x: card.minX + 3, y: scanY, width: card.width - 6, height: 1.6))

        case .waitingExternal, .queued:
            // Delicate ceramic cup + curved rising steam wisps
            let cupW: CGFloat = min(16, stage.width - 8)
            let cup = CGRect(x: stage.midX - cupW * 0.5, y: stage.maxY - 13, width: cupW, height: 9)
            NSColor.white.withAlphaComponent(0.85).setFill()
            NSBezierPath(roundedRect: cup, xRadius: 3, yRadius: 3).fill()
            for s in 0..<2 {
                let baseX = cup.minX + cup.width * (s == 0 ? 0.34 : 0.68)
                let sway = isAnimating ? sin(phaseTick * 0.85 + CGFloat(s) * 1.6) * 2.4 : 0
                let steam = NSBezierPath()
                steam.move(to: NSPoint(x: baseX, y: cup.minY - 1.5))
                steam.curve(
                    to: NSPoint(x: baseX + sway, y: cup.minY - 10),
                    controlPoint1: NSPoint(x: baseX - 2, y: cup.minY - 4),
                    controlPoint2: NSPoint(x: baseX + sway + 2, y: cup.minY - 7)
                )
                accent.withAlphaComponent(0.55 * pulse).setStroke()
                steam.lineWidth = 1.25
                steam.stroke()
            }

        case .awaitingInput, .blocked:
            // Refined double-ring breathing lantern halo
            let center = CGPoint(x: stage.midX, y: stage.midY)
            let ringR = 7.5 + (isAnimating ? sin(phaseTick * 1.2) * 1.8 : 0)
            ctx.setStrokeColor(NSColor.systemOrange.withAlphaComponent(0.38 * pulse).cgColor)
            ctx.setLineWidth(1.5)
            ctx.strokeEllipse(in: CGRect(x: center.x - ringR, y: center.y - ringR, width: ringR * 2, height: ringR * 2))
            ctx.setFillColor(NSColor.systemOrange.withAlphaComponent(0.92).cgColor)
            ctx.fillEllipse(in: CGRect(x: center.x - 4.0, y: center.y - 4.0, width: 8.0, height: 8.0))

        case .completed:
            drawStar(at: CGPoint(x: stage.midX, y: stage.midY), radius: 5.5, color: .systemGreen.withAlphaComponent(0.9), ctx: ctx)
            drawStar(at: CGPoint(x: stage.midX - 7, y: stage.midY - 6), radius: 2.5, color: fashion.paletteTheme.accentColor.withAlphaComponent(0.8), ctx: ctx)

        case .failed:
            let badge = CGRect(x: stage.midX - 8, y: stage.midY - 8, width: 16, height: 16)
            drawGlassPanel(badge, accent: .systemRed, alpha: 0.22, ctx: ctx)
            ctx.setFillColor(NSColor.systemRed.cgColor)
            ctx.fill(CGRect(x: badge.midX - 1.0, y: badge.minY + 3.5, width: 2.0, height: 5.5))
            ctx.fillEllipse(in: CGRect(x: badge.midX - 1.1, y: badge.maxY - 5.2, width: 2.2, height: 2.2))

        case .disconnected, .unknown:
            let dot = CGRect(x: stage.midX - 4, y: stage.midY - 4, width: 8, height: 8)
            ctx.setStrokeColor(NSColor.white.withAlphaComponent(0.45).cgColor)
            ctx.setLineWidth(1.4)
            ctx.strokeEllipse(in: dot)

        default:
            // Calm desk accessory emblem
            let box = CGRect(x: stage.midX - 10, y: stage.midY - 10, width: 20, height: 20)
            drawGlassPanel(box, accent: fashion.paletteTheme.accentColor, alpha: 0.14 + hoverAmount * 0.10, ctx: ctx)
            if let sym = NSImage(systemSymbolName: fashion.deskAccessory.symbolName, accessibilityDescription: fashion.deskAccessory.label) {
                sym.isTemplate = true
                fashion.paletteTheme.accentColor.withAlphaComponent(0.82).set()
                sym.draw(in: box.insetBy(dx: 4, dy: 4), from: .zero, operation: .sourceOver, fraction: 0.9, respectFlipped: true, hints: nil)
            }
        }
        ctx.restoreGState()
    }

    private func drawSparkleParticles(ctx: CGContext) {
        guard !particles.isEmpty else { return }
        ctx.saveGState()
        let tint = snapshot.activityKind == .completed ? NSColor.systemGreen : fashion.paletteTheme.accentColor
        for p in particles {
            let alpha = max(0, min(1, p.life))
            if p.isStar {
                drawStar(at: CGPoint(x: p.x, y: p.y), radius: p.radius * (0.6 + 0.4 * alpha), color: tint.withAlphaComponent(alpha * 0.9), ctx: ctx)
            } else {
                ctx.setFillColor(fashion.paletteTheme.secondaryColor.withAlphaComponent(alpha * 0.85).cgColor)
                let r = p.radius * alpha
                ctx.fillEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2))
            }
        }
        ctx.restoreGState()
    }

    private func drawGlassPanel(_ rect: CGRect, accent: NSColor, alpha: CGFloat, ctx: CGContext) {
        let path = NSBezierPath(roundedRect: rect, xRadius: 5, yRadius: 5)
        accent.withAlphaComponent(alpha).setFill()
        path.fill()
        accent.withAlphaComponent(min(0.85, alpha + 0.35)).setStroke()
        path.lineWidth = 0.9
        path.stroke()
    }

    private func drawStar(at center: CGPoint, radius: CGFloat, color: NSColor, ctx: CGContext) {
        ctx.saveGState()
        ctx.setFillColor(color.cgColor)
        let path = CGMutablePath()
        path.move(to: CGPoint(x: center.x, y: center.y - radius))
        path.addLine(to: CGPoint(x: center.x + radius * 0.32, y: center.y - radius * 0.32))
        path.addLine(to: CGPoint(x: center.x + radius, y: center.y))
        path.addLine(to: CGPoint(x: center.x + radius * 0.32, y: center.y + radius * 0.32))
        path.addLine(to: CGPoint(x: center.x, y: center.y + radius))
        path.addLine(to: CGPoint(x: center.x - radius * 0.32, y: center.y + radius * 0.32))
        path.addLine(to: CGPoint(x: center.x - radius, y: center.y))
        path.addLine(to: CGPoint(x: center.x - radius * 0.32, y: center.y - radius * 0.32))
        path.closeSubpath()
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()
    }

    private func drawBorderFrame(in rect: NSRect, ctx: CGContext) {
        let borderPath = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 10, yRadius: 10)
        let alpha = 0.28 + hoverAmount * 0.42
        statusAccentColor().withAlphaComponent(alpha).setStroke()
        borderPath.lineWidth = 1.0
        borderPath.stroke()
    }

    private func statusAccentColor() -> NSColor {
        switch snapshot.activityKind {
        case .awaitingInput, .blocked: return .systemOrange
        case .failed: return .systemRed
        case .completed: return .systemGreen
        case .disconnected, .unknown: return .secondaryLabelColor
        default: return fashion.paletteTheme.accentColor
        }
    }
}
