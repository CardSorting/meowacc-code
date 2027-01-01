// [LAYER: UI]
import AppKit
import Foundation

struct ScreenVisualAnnotation: Equatable {
    let id: String
    let kind: String // circle | box | arrow | callout | spotlight | step_badge
    let cgBounds: CGRect
    let fromCGPoint: CGPoint?
    let label: String?
    let stepNumber: Int?
    let colorName: String
    let expiresAt: Date?

    static func parse(from dict: [String: Any]) -> ScreenVisualAnnotation? {
        let id = dict["id"] as? String ?? UUID().uuidString
        let kind = (dict["kind"] as? String ?? "circle").lowercased()
        guard let b = dict["bounds"] as? [NSNumber], b.count >= 4 else { return nil }
        let rect = CGRect(
            x: b[0].doubleValue,
            y: b[1].doubleValue,
            width: max(12, b[2].doubleValue),
            height: max(12, b[3].doubleValue)
        )
        var fromPt: CGPoint?
        if let f = dict["fromPoint"] as? [NSNumber], f.count >= 2 {
            fromPt = CGPoint(x: f[0].doubleValue, y: f[1].doubleValue)
        }
        let ttlMs = (dict["ttlMs"] as? NSNumber)?.doubleValue ?? 6000
        let expires = ttlMs > 0 ? Date().addingTimeInterval(ttlMs / 1000.0) : nil
        return ScreenVisualAnnotation(
            id: id,
            kind: kind,
            cgBounds: rect,
            fromCGPoint: fromPt,
            label: dict["label"] as? String,
            stepNumber: (dict["stepNumber"] as? NSNumber)?.intValue,
            colorName: (dict["color"] as? String ?? "accent").lowercased(),
            expiresAt: expires
        )
    }
}

/// Full-screen, click-through (`ignoresMouseEvents = true`), screenshot-excluded (`sharingType = .none`)
/// top-layer Live Presence & Focus Screen canvas rendering:
/// 1. Breathing multi-layer active-control screen edge glow (Apple Intelligence / Screen Sharing pattern).
/// 2. Controlled target window focus frame + optional Spotlight desktop cutout dimming (`OverlayFocusScreenMode`).
/// 3. Always-visible Figma/Operator-style AI Agent Cursor with smooth 60Hz flight, glowing trail,
///    animated expanding click ripples, action-specific indicators (typing / scroll / upload / observing),
///    and persistent agent nametag while actively controlling the Mac.
/// 4. Visual tutor annotations (circles, boxes, arrows, callouts, numbered step badges) & Set-of-Marks.
final class OverlayReticleWindow {
    private let window: NSWindow
    private let canvasView: ReticleCanvasView
    private var fadeTimer: Timer?
    private var cleanupTimer: Timer?
    private var cursorFadeTimer: Timer?
    private var cursorFlightTimer: Timer?
    private var pulseTimer: Timer?
    private var lastCursorCGPoint: CGPoint?
    private var currentFlightCGPoint: CGPoint?
    private var isAgentActivelyControlling: Bool = false
    private var activeScreen: NSScreen?
    var cursorMotionStyle: CuaMotionStyle = .signatureArc

    init(screen: NSScreen? = DisplayTopology.primaryScreen()) {
        let targetScreen = screen ?? DisplayTopology.primaryScreen()
        activeScreen = targetScreen
        let frame = targetScreen?.frame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        canvasView = ReticleCanvasView(frame: NSRect(origin: .zero, size: frame.size))
        let win = NSWindow(
            contentRect: frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        win.title = "HEAV3NS-OVER Reticle"
        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = false
        win.ignoresMouseEvents = true
        win.level = .statusBar
        win.sharingType = .none
        win.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        win.contentView = canvasView
        window = win
    }

    deinit { dispose() }

    func syncScreenGeometry(preferringCGPoint cgPoint: CGPoint? = nil) {
        let targetScreen: NSScreen?
        if let pt = cgPoint {
            targetScreen = DisplayTopology.screen(containingCGPoint: pt)
        } else if let wb = canvasView.targetWindowCGRect {
            targetScreen = DisplayTopology.screen(containingCGRect: wb)
        } else {
            targetScreen = activeScreen ?? DisplayTopology.primaryScreen()
        }
        activeScreen = targetScreen
        let primaryH = DisplayTopology.primaryLogicalMetrics().size.height
        if let frame = targetScreen?.frame, window.frame != frame {
            window.setFrame(frame, display: false)
            canvasView.frame = NSRect(origin: .zero, size: frame.size)
        }
        canvasView.windowGlobalFrame = window.frame
        canvasView.primaryDisplayHeight = primaryH
    }

    func setActiveControlAura(_ active: Bool) {
        isAgentActivelyControlling = active
        syncScreenGeometry()
        canvasView.activeAura = active
        if active {
            cursorFadeTimer?.invalidate()
            cursorFadeTimer = nil
            startPulseLoopIfNeeded()
        } else {
            stopPulseLoopIfIdle()
            scheduleCursorFadeAfterControlEnds()
        }
        updateWindowVisibility()
    }

    /// Configures the controlled window Focus Screen frame, optional Spotlight dimming, and corner badge.
    func setFocusScreen(
        targetWindowCGRect: CGRect?,
        agentName: String,
        targetApp: String,
        mode: OverlayFocusScreenMode,
        humanOverridePaused: Bool
    ) {
        canvasView.targetWindowCGRect = targetWindowCGRect
        canvasView.focusAgentName = agentName
        canvasView.focusTargetApp = targetApp
        canvasView.focusMode = mode
        canvasView.humanOverridePaused = humanOverridePaused
        syncScreenGeometry(preferringCGPoint: targetWindowCGRect.map { CGPoint(x: $0.midX, y: $0.midY) })
        if canvasView.activeAura || canvasView.clickRippleProgress < 1.0 || canvasView.focusTrap?.active == true {
            startPulseLoopIfNeeded()
        } else {
            stopPulseLoopIfIdle()
        }
        updateWindowVisibility()
    }

    /// Updates live Focus-Trap containment fence, active keyboard focus ring, session cursor
    /// waypoints, and simulated cursor mode rendered on the full-screen reticle canvas.
    func setSessionFocusAndCursorTelemetry(
        focusTrap: ExternalCuaFocusTrapState?,
        activeFocus: ExternalCuaActiveFocusRing?,
        waypoints: [ExternalCuaCursorWaypoint],
        cursorMode: String,
        fromCGPoint: CGPoint?
    ) {
        canvasView.focusTrap = focusTrap
        canvasView.activeKeyboardFocus = activeFocus
        canvasView.sessionWaypoints = waypoints
        canvasView.agentCursorMode = cursorMode
        canvasView.agentCursorFromCGPoint = fromCGPoint
        syncScreenGeometry(preferringCGPoint: focusTrap?.cgContainerBounds.map { CGPoint(x: $0.midX, y: $0.midY) })
        if focusTrap?.active == true || activeFocus != nil || !waypoints.isEmpty {
            startPulseLoopIfNeeded()
        }
        updateWindowVisibility()
    }

    func setSomElements(_ elements: [ObservedUIElement], visible: Bool) {
        syncScreenGeometry()
        canvasView.somElements = visible ? elements : []
        updateWindowVisibility()
    }

    func showAnnotations(_ items: [ScreenVisualAnnotation], append: Bool = false) {
        syncScreenGeometry()
        if append {
            canvasView.annotations.append(contentsOf: items)
            if canvasView.annotations.count > 24 {
                canvasView.annotations.removeFirst(canvasView.annotations.count - 24)
            }
        } else {
            canvasView.annotations = items
        }
        scheduleAnnotationCleanup()
        updateWindowVisibility()
    }

    func clearAnnotations() {
        canvasView.annotations.removeAll()
        cleanupTimer?.invalidate()
        cleanupTimer = nil
        updateWindowVisibility()
    }

    /// Shows the distinct visible AI Agent Cursor pointer flying along a smooth 60Hz minimum-jerk
    /// kinematic arc (`CuaCursorMotion`) with a glowing trail, animated click ripple, action cue,
    /// and persistent Figma/Operator-style nametag while the agent has control.
    func showAgentCursor(
        at cgPoint: CGPoint,
        label: String?,
        isClick: Bool,
        actionKind: String = "click",
        agentName: String? = nil,
        cursorMode: String? = nil,
        fromCGPoint: CGPoint? = nil
    ) {
        syncScreenGeometry(preferringCGPoint: cgPoint)
        cursorFlightTimer?.invalidate()
        cursorFlightTimer = nil
        cursorFadeTimer?.invalidate()

        let primaryH = DisplayTopology.primaryLogicalMetrics().size.height
        let winFrame = window.frame
        // Prefer live mid-flight position when interrupted; otherwise honor explicit Rust flight origin.
        let startCG = currentFlightCGPoint ?? fromCGPoint ?? lastCursorCGPoint ?? cgPoint
        lastCursorCGPoint = cgPoint
        if let cm = cursorMode, !cm.isEmpty {
            canvasView.agentCursorMode = cm
        }
        canvasView.agentCursorFromCGPoint = fromCGPoint ?? startCG
        let distPx = hypot(Double(cgPoint.x - startCG.x), Double(cgPoint.y - startCG.y))
        let naturalMs = CuaCursorMotion.naturalFlightDurationMs(distancePx: distPx)

        let traj = CuaCursorMotion.planTrajectory(
            from: startCG,
            to: cgPoint,
            style: cursorMotionStyle,
            timing: .fitts,
            customMs: naturalMs,
            displayBounds: CGRect(origin: .zero, size: DisplayTopology.primaryLogicalMetrics().size)
        )

        let finishLanding = { [weak self] in
            guard let self else { return }
            self.currentFlightCGPoint = cgPoint
            let endPt = DisplayTopology.cgPointToWindowLocal(cgPoint, windowFrame: winFrame, primaryHeight: primaryH)
            self.canvasView.agentCursorPoint = endPt
            self.canvasView.agentCursorLabel = label
            self.canvasView.agentCursorActionKind = actionKind
            if let agentName, !agentName.isEmpty {
                self.canvasView.focusAgentName = agentName
            }
            self.canvasView.agentCursorClickRipple = isClick
            self.canvasView.clickRippleProgress = isClick ? 0.0 : 1.0
            self.canvasView.agentCursorSquish = isClick ? 0.90 : 1.0
            self.canvasView.agentCursorTrail = traj.samples.suffix(12).map {
                DisplayTopology.cgPointToWindowLocal($0.point, windowFrame: winFrame, primaryHeight: primaryH)
            }
            if isClick || self.isAgentActivelyControlling {
                self.startPulseLoopIfNeeded()
            }
            self.updateWindowVisibility()
            if !self.isAgentActivelyControlling {
                self.scheduleCursorFadeAfterControlEnds()
            }
        }

        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if NSClassFromString("XCTestCase") != nil || traj.samples.count <= 2 || reduceMotion || distPx < 4.0 {
            finishLanding()
            return
        }

        let startTime = CFAbsoluteTimeGetCurrent()
        let totalSecs = max(0.04, traj.durationMs / 1000.0)
        canvasView.agentCursorLabel = label
        canvasView.agentCursorActionKind = actionKind
        canvasView.agentCursorClickRipple = false
        cursorFlightTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 120.0, repeats: true) { [weak self] timer in
            guard let self else { timer.invalidate(); return }
            let elapsed = CFAbsoluteTimeGetCurrent() - startTime
            let progress = min(1.0, elapsed / totalSecs)
            let idx = min(traj.samples.count - 1, Int(progress * Double(traj.samples.count - 1)))
            let sample = traj.samples[idx]
            self.currentFlightCGPoint = sample.point
            let localPt = DisplayTopology.cgPointToWindowLocal(sample.point, windowFrame: winFrame, primaryHeight: primaryH)
            self.canvasView.agentCursorPoint = localPt
            self.canvasView.agentCursorSquish = sample.squish
            self.canvasView.agentCursorTrail.append(localPt)
            if self.canvasView.agentCursorTrail.count > 14 {
                self.canvasView.agentCursorTrail.removeFirst(self.canvasView.agentCursorTrail.count - 14)
            }
            self.updateWindowVisibility()
            if progress >= 1.0 {
                timer.invalidate()
                self.cursorFlightTimer = nil
                finishLanding()
            }
        }
    }

    /// Updates the floating cursor nametag/action state without moving the pointer (e.g. while thinking/observing).
    func updateCursorStatus(label: String?, actionKind: String) {
        canvasView.agentCursorLabel = label
        canvasView.agentCursorActionKind = actionKind
        if canvasView.agentCursorPoint != nil {
            updateWindowVisibility()
        }
    }

    func highlightTarget(cgRect: CGRect, label: String, duration: TimeInterval = 1.6) {
        syncScreenGeometry(preferringCGPoint: CGPoint(x: cgRect.midX, y: cgRect.midY))
        let appKitRect = DisplayTopology.cgRectToWindowLocal(
            cgRect,
            windowFrame: window.frame,
            primaryHeight: DisplayTopology.primaryLogicalMetrics().size.height
        )
        canvasView.highlightRect = appKitRect
        canvasView.highlightLabel = label
        updateWindowVisibility()

        fadeTimer?.invalidate()
        fadeTimer = Timer.scheduledTimer(withTimeInterval: duration, repeats: false) { [weak self] _ in
            self?.canvasView.highlightRect = nil
            self?.canvasView.highlightLabel = nil
            self?.updateWindowVisibility()
        }
    }

    private func scheduleCursorFadeAfterControlEnds() {
        cursorFadeTimer?.invalidate()
        cursorFadeTimer = Timer.scheduledTimer(withTimeInterval: 1.6, repeats: false) { [weak self] _ in
            guard let self, !self.isAgentActivelyControlling else { return }
            self.canvasView.agentCursorPoint = nil
            self.canvasView.agentCursorLabel = nil
            self.canvasView.agentCursorClickRipple = false
            self.canvasView.agentCursorTrail = []
            self.stopPulseLoopIfIdle()
            self.updateWindowVisibility()
        }
    }

    private func startPulseLoopIfNeeded() {
        guard NSClassFromString("XCTestCase") == nil else { return }
        guard pulseTimer == nil else { return }
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let interval: TimeInterval = reduceMotion ? 0.25 : (1.0 / 60.0)
        pulseTimer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            guard let self else { return }
            if !reduceMotion {
                self.canvasView.pulsePhase = (self.canvasView.pulsePhase + 0.042).truncatingRemainder(dividingBy: .pi * 2)
            }
            if self.canvasView.clickRippleProgress < 1.0 {
                self.canvasView.clickRippleProgress = min(1.0, self.canvasView.clickRippleProgress + 0.036)
                if self.canvasView.clickRippleProgress >= 1.0 {
                    self.canvasView.agentCursorClickRipple = false
                }
            }
            if self.canvasView.agentCursorSquish < 1.0 {
                self.canvasView.agentCursorSquish = min(1.0, self.canvasView.agentCursorSquish + 0.025)
            }
            self.canvasView.needsDisplay = true
            self.stopPulseLoopIfIdle()
        }
    }

    private func stopPulseLoopIfIdle() {
        let needsLoop = canvasView.activeAura || canvasView.clickRippleProgress < 1.0
        if !needsLoop {
            pulseTimer?.invalidate()
            pulseTimer = nil
        }
    }

    private func scheduleAnnotationCleanup() {
        cleanupTimer?.invalidate()
        guard canvasView.annotations.contains(where: { $0.expiresAt != nil }) else { return }
        cleanupTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            guard let self else { return }
            let now = Date()
            let before = self.canvasView.annotations.count
            self.canvasView.annotations.removeAll { ann in
                if let exp = ann.expiresAt { return exp <= now }
                return false
            }
            if self.canvasView.annotations.count != before {
                self.updateWindowVisibility()
            }
            if !self.canvasView.annotations.contains(where: { $0.expiresAt != nil }) {
                self.cleanupTimer?.invalidate()
                self.cleanupTimer = nil
            }
        }
    }

    private func updateWindowVisibility() {
        let hasFocusBorder = canvasView.activeAura && canvasView.focusMode != .minimal
        let hasFocusTrapOrRing = (canvasView.focusTrap?.active == true) || (canvasView.activeKeyboardFocus?.cgBounds != nil)
        let shouldShow = hasFocusBorder
            || hasFocusTrapOrRing
            || canvasView.highlightRect != nil
            || !canvasView.somElements.isEmpty
            || !canvasView.annotations.isEmpty
            || canvasView.agentCursorPoint != nil
        canvasView.needsDisplay = true
        if shouldShow {
            window.orderFrontRegardless()
        } else {
            window.orderOut(nil)
        }
    }

    func dispose() {
        fadeTimer?.invalidate(); fadeTimer = nil
        cleanupTimer?.invalidate(); cleanupTimer = nil
        cursorFadeTimer?.invalidate(); cursorFadeTimer = nil
        cursorFlightTimer?.invalidate(); cursorFlightTimer = nil
        pulseTimer?.invalidate(); pulseTimer = nil
        window.orderOut(nil)
    }

    /// Exposed for multi-display coordinate verification in unit tests.
    static func convertCGRectForReticle(_ cgRect: CGRect, windowFrame: CGRect, primaryHeight: CGFloat) -> NSRect {
        DisplayTopology.cgRectToWindowLocal(cgRect, windowFrame: windowFrame, primaryHeight: primaryHeight)
    }
}

private final class ReticleCanvasView: NSView {
    private static let somAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .semibold),
        .foregroundColor: NSColor.white
    ]
    private static let pillParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineBreakMode = .byTruncatingTail
        return p
    }()
    private static let pillAttrsWhite: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 11.5, weight: .semibold),
        .foregroundColor: NSColor.white,
        .paragraphStyle: pillParagraph
    ]
    private static let pillAttrsLabel: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 11.5, weight: .semibold),
        .foregroundColor: NSColor.labelColor,
        .paragraphStyle: pillParagraph
    ]
    private static let cursorShadow: NSShadow = {
        let s = NSShadow()
        s.shadowColor = NSColor.black.withAlphaComponent(0.35)
        s.shadowOffset = NSSize(width: 0, height: -2)
        s.shadowBlurRadius = 4
        return s
    }()
    private static let pillShadow: NSShadow = {
        let s = NSShadow()
        s.shadowColor = NSColor.black.withAlphaComponent(0.28)
        s.shadowOffset = NSSize(width: 0, height: -2)
        s.shadowBlurRadius = 6
        return s
    }()
    var activeAura: Bool = false
    var humanOverridePaused: Bool = false
    var focusMode: OverlayFocusScreenMode = .edgeGlow
    var targetWindowCGRect: CGRect? = nil
    var focusAgentName: String = "Desktop Automator"
    var focusTargetApp: String = ""
    var pulsePhase: CGFloat = 0.0
    var highlightRect: NSRect?
    var highlightLabel: String?
    var somElements: [ObservedUIElement] = []
    var annotations: [ScreenVisualAnnotation] = []
    var agentCursorPoint: NSPoint?
    var agentCursorFromCGPoint: CGPoint?
    var agentCursorLabel: String?
    var agentCursorActionKind: String = "click"
    var agentCursorMode: String = ""
    var agentCursorClickRipple: Bool = false
    var clickRippleProgress: CGFloat = 1.0
    var agentCursorSquish: CGFloat = 1.0
    var agentCursorTrail: [NSPoint] = []
    var sessionWaypoints: [ExternalCuaCursorWaypoint] = []
    var focusTrap: ExternalCuaFocusTrapState? = nil
    var activeKeyboardFocus: ExternalCuaActiveFocusRing? = nil
    var windowGlobalFrame: CGRect = .zero
    var primaryDisplayHeight: CGFloat = 900

    private func toAppKitRect(_ cgRect: CGRect) -> NSRect {
        let frame = windowGlobalFrame.width > 0 ? windowGlobalFrame : NSRect(origin: .zero, size: bounds.size)
        let ph = primaryDisplayHeight > 0 ? primaryDisplayHeight : bounds.height
        return DisplayTopology.cgRectToWindowLocal(cgRect, windowFrame: frame, primaryHeight: ph)
    }

    private func toAppKitPoint(_ cgPoint: CGPoint) -> NSPoint {
        let frame = windowGlobalFrame.width > 0 ? windowGlobalFrame : NSRect(origin: .zero, size: bounds.size)
        let ph = primaryDisplayHeight > 0 ? primaryDisplayHeight : bounds.height
        return DisplayTopology.cgPointToWindowLocal(cgPoint, windowFrame: frame, primaryHeight: ph)
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.clear.setFill()
        dirtyRect.fill()

        let breathe = 0.5 + 0.5 * sin(pulsePhase)
        let accent: NSColor = humanOverridePaused ? .systemIndigo : .controlAccentColor

        // 0. Spotlight Focus Screen (dim everything outside the controlled window or spotlight annotations)
        let hasSpotlightAnn = !annotations.isEmpty && annotations.contains { $0.kind == "spotlight" }
        if hasSpotlightAnn || (activeAura && focusMode == .spotlight && targetWindowCGRect != nil) {
            let maskPath = NSBezierPath(rect: bounds)
            maskPath.windingRule = .evenOdd
            if activeAura, focusMode == .spotlight, let tw = targetWindowCGRect {
                let winHole = toAppKitRect(tw).insetBy(dx: -4, dy: -4)
                maskPath.appendRoundedRect(winHole, xRadius: 14, yRadius: 14)
            }
            if hasSpotlightAnn {
                for sp in annotations where sp.kind == "spotlight" {
                    let hole = toAppKitRect(sp.cgBounds).insetBy(dx: -8, dy: -8)
                    maskPath.appendRoundedRect(hole, xRadius: 12, yRadius: 12)
                }
            }
            NSColor.black.withAlphaComponent(hasSpotlightAnn ? 0.36 : 0.28).setFill()
            maskPath.fill()
        }

        // 1. Multi-layer breathing active-control screen perimeter glow (Edge Glow & Spotlight modes)
        if activeAura && focusMode != .minimal {
            let haloAlpha = 0.14 + 0.12 * breathe
            let halo = NSBezierPath(roundedRect: bounds.insetBy(dx: 4.5, dy: 4.5), xRadius: 14, yRadius: 14)
            halo.lineWidth = 7.0
            accent.withAlphaComponent(haloAlpha).setStroke()
            halo.stroke()

            let rimAlpha = 0.52 + 0.30 * breathe
            let rim = NSBezierPath(roundedRect: bounds.insetBy(dx: 2, dy: 2), xRadius: 12, yRadius: 12)
            rim.lineWidth = 2.5
            accent.withAlphaComponent(rimAlpha).setStroke()
            rim.stroke()

            // Controlled target window frame + corner ownership pill
            if let tw = targetWindowCGRect {
                let r = toAppKitRect(tw).insetBy(dx: -2, dy: -2)
                let framePath = NSBezierPath(roundedRect: r, xRadius: 12, yRadius: 12)
                framePath.lineWidth = 2.2
                accent.withAlphaComponent(0.72 + 0.20 * breathe).setStroke()
                framePath.stroke()

                let cornerLabel = focusTargetApp.isEmpty
                    ? "\(focusAgentName) in control"
                    : "\(focusAgentName) · \(focusTargetApp)"
                drawCalloutPill(
                    text: cornerLabel,
                    anchor: NSPoint(x: max(12, r.minX + 10), y: min(bounds.height - 34, r.maxY - 26)),
                    accent: accent,
                    badgeFill: accent
                )
            }
        }

        // 2. Optional Set-of-Marks badges
        if !somElements.isEmpty {
            let attrs = Self.somAttrs
            for el in somElements.prefix(48) {
                let r = toAppKitRect(el.bounds)
                let box = NSBezierPath(roundedRect: r, xRadius: 4, yRadius: 4)
                box.lineWidth = 1.0
                NSColor.systemTeal.withAlphaComponent(0.45).setStroke()
                box.stroke()

                let badgeText = "#\(el.somId)" as NSString
                let badgeSize = badgeText.size(withAttributes: attrs)
                let badgeRect = NSRect(
                    x: max(2, r.minX),
                    y: min(bounds.height - badgeSize.height - 4, r.maxY - badgeSize.height - 2),
                    width: badgeSize.width + 8,
                    height: badgeSize.height + 2
                )
                NSColor.black.withAlphaComponent(0.78).setFill()
                NSBezierPath(roundedRect: badgeRect, xRadius: 4, yRadius: 4).fill()
                badgeText.draw(at: NSPoint(x: badgeRect.minX + 4, y: badgeRect.minY + 1), withAttributes: attrs)
            }
        }

        // 3. Rich visual tutor annotations
        for ann in annotations {
            OverlayReticleRenderer.drawAnnotation(
                ann,
                in: bounds,
                toAppKitRect: toAppKitRect,
                toAppKitPoint: toAppKitPoint,
                drawPill: drawCalloutPill
            )
        }

        // 4. Target element highlight reticle
        if let rect = highlightRect {
            let expanded = rect.insetBy(dx: -3, dy: -3)
            let path = NSBezierPath(roundedRect: expanded, xRadius: 8, yRadius: 8)
            accent.withAlphaComponent(0.14).setFill()
            path.fill()
            path.lineWidth = 2.0
            accent.withAlphaComponent(0.92).setStroke()
            path.stroke()
            if let label = highlightLabel, !label.isEmpty {
                drawCalloutPill(text: label, anchor: NSPoint(x: expanded.minX, y: expanded.maxY + 6), accent: accent)
            }
        }

        // 4b. Live Focus-Trap Containment Fence & Active Keyboard Focus Ring
        if let trap = focusTrap, trap.active {
            OverlayReticleRenderer.drawFocusTrapFence(
                trap,
                in: bounds,
                toAppKitRect: toAppKitRect,
                breathe: breathe,
                drawPill: drawCalloutPill
            )
        }
        if let focusRing = activeKeyboardFocus {
            OverlayReticleRenderer.drawActiveKeyboardFocusRing(
                focusRing,
                in: bounds,
                toAppKitRect: toAppKitRect,
                breathe: breathe,
                drawPill: drawCalloutPill
            )
            if let trap = focusTrap, trap.active, trap.focusEscaped {
                OverlayReticleRenderer.drawFocusEscapeVector(
                    trap: trap,
                    focus: focusRing,
                    toAppKitRect: toAppKitRect,
                    breathe: breathe,
                    drawPill: drawCalloutPill
                )
            }
        }

        // 4c. Numbered Session Cursor Waypoint Breadcrumb Trail
        if activeAura && !sessionWaypoints.isEmpty {
            OverlayReticleRenderer.drawCursorWaypoints(sessionWaypoints, toAppKitPoint: toAppKitPoint, accent: accent)
        }

        // 5. Always-visible multiplayer AI Agent Cursor + animated ripple + mode cue
        if let pt = agentCursorPoint {
            OverlayReticleRenderer.drawCursorModeCue(
                at: pt,
                fromPoint: agentCursorFromCGPoint.map(toAppKitPoint),
                mode: agentCursorMode,
                breathe: breathe,
                accent: accent
            )
            drawAgentCursor(at: pt, label: agentCursorLabel, actionKind: agentCursorActionKind, breathe: breathe, accent: accent)
        }
    }

    private func drawAgentCursor(at pt: NSPoint, label: String?, actionKind: String, breathe: CGFloat, accent: NSColor) {
        // 1. Translucent kinematic comet trail behind the flying AI cursor
        if agentCursorTrail.count >= 2 {
            for idx in 1..<agentCursorTrail.count {
                let frac = CGFloat(idx) / CGFloat(agentCursorTrail.count)
                let seg = NSBezierPath()
                seg.move(to: agentCursorTrail[idx - 1])
                seg.line(to: agentCursorTrail[idx])
                seg.lineWidth = 1.5 + 2.6 * frac
                seg.lineCapStyle = .round
                accent.withAlphaComponent(0.08 + 0.34 * frac).setStroke()
                seg.stroke()
            }
        }

        // 2. Soft living presence halo while actively operating so cursor is always locatable
        if activeAura {
            let r = 10.0 + 4.0 * breathe
            let halo = NSBezierPath(ovalIn: NSRect(x: pt.x - r, y: pt.y - r, width: r * 2, height: r * 2))
            accent.withAlphaComponent(0.14 + 0.10 * breathe).setFill()
            halo.fill()
        }

        // 3. Expanding dual-ring animated click ripple
        if agentCursorClickRipple || clickRippleProgress < 1.0 {
            let p = max(0.0, min(1.0, clickRippleProgress))
            let outerR = 12.0 + 26.0 * p
            let outer = NSBezierPath(ovalIn: NSRect(x: pt.x - outerR, y: pt.y - outerR, width: outerR * 2, height: outerR * 2))
            outer.lineWidth = 1.8 * (1.0 - 0.5 * p)
            accent.withAlphaComponent(0.65 * (1.0 - p)).setStroke()
            outer.stroke()

            let innerR = 7.0 + 14.0 * p
            let inner = NSBezierPath(ovalIn: NSRect(x: pt.x - innerR, y: pt.y - innerR, width: innerR * 2, height: innerR * 2))
            accent.withAlphaComponent(0.26 * (1.0 - p)).setFill()
            inner.fill()
            inner.lineWidth = 2.0
            accent.withAlphaComponent(0.92 * (1.0 - p * 0.7)).setStroke()
            inner.stroke()
        }

        // 4. Action-specific vector glyph near cursor (scroll chevrons / typing badge)
        if actionKind == "scroll_down" || actionKind == "scroll_up" {
            let dir: CGFloat = actionKind == "scroll_down" ? -1.0 : 1.0
            for i in 0..<2 {
                let offset = CGFloat(i) * 7.0 * dir + 18.0 * dir
                let chev = NSBezierPath()
                chev.move(to: NSPoint(x: pt.x - 6, y: pt.y + offset - 3 * dir))
                chev.line(to: NSPoint(x: pt.x, y: pt.y + offset + 3 * dir))
                chev.line(to: NSPoint(x: pt.x + 6, y: pt.y + offset - 3 * dir))
                chev.lineWidth = 2.2
                chev.lineCapStyle = .round
                accent.withAlphaComponent(0.85 - CGFloat(i) * 0.3).setStroke()
                chev.stroke()
            }
        }

        // 5. Crisp directional vector pointer anchored at tip `pt` with subtle impact squish + drop shadow
        let scale = max(0.85, min(1.0, agentCursorSquish))
        let cursorPath = NSBezierPath()
        cursorPath.move(to: pt)
        cursorPath.line(to: NSPoint(x: pt.x, y: pt.y - 20 * scale))
        cursorPath.line(to: NSPoint(x: pt.x + 5.5 * scale, y: pt.y - 14.5 * scale))
        cursorPath.line(to: NSPoint(x: pt.x + 13.5 * scale, y: pt.y - 15.5 * scale))
        cursorPath.close()

        NSGraphicsContext.saveGraphicsState()
        Self.cursorShadow.set()
        accent.setFill()
        cursorPath.fill()
        NSGraphicsContext.restoreGraphicsState()

        cursorPath.lineWidth = 1.6
        NSColor.white.setStroke()
        cursorPath.stroke()

        // 6. Figma / Operator multiplayer nametag pill next to the pointer
        let tagText: String
        if let label, !label.isEmpty {
            tagText = "\(focusAgentName) · \(label)"
        } else if activeAura {
            tagText = focusAgentName
        } else {
            return
        }
        drawCalloutPill(text: tagText, anchor: NSPoint(x: pt.x + 16, y: pt.y - 30), accent: accent, badgeFill: accent)
    }

    private func drawCalloutPill(text: String, anchor: NSPoint, accent: NSColor, badgeFill: NSColor? = nil) {
        let attrs = badgeFill != nil ? Self.pillAttrsWhite : Self.pillAttrsLabel
        let ns = text as NSString
        let rawSize = ns.size(withAttributes: attrs)
        let maxPillW = max(120, min(320, bounds.width - 32))
        let drawTextW = min(rawSize.width, maxPillW - 18)
        let pillW = drawTextW + 18
        let pillH = rawSize.height + 8
        let pillRect = NSRect(
            x: max(10, min(bounds.width - pillW - 10, anchor.x)),
            y: max(10, min(bounds.height - pillH - 10, anchor.y)),
            width: pillW,
            height: pillH
        )
        NSGraphicsContext.saveGraphicsState()
        Self.pillShadow.set()
        let pill = NSBezierPath(roundedRect: pillRect, xRadius: 8, yRadius: 8)
        if let fill = badgeFill {
            fill.withAlphaComponent(0.93).setFill()
        } else {
            NSColor.windowBackgroundColor.withAlphaComponent(0.95).setFill()
        }
        pill.fill()
        NSGraphicsContext.restoreGraphicsState()

        if badgeFill == nil {
            accent.withAlphaComponent(0.82).setStroke()
            pill.lineWidth = 1.2
            pill.stroke()
        } else {
            NSColor.white.withAlphaComponent(0.22).setStroke()
            pill.lineWidth = 0.8
            pill.stroke()
        }
        ns.draw(
            in: NSRect(x: pillRect.minX + 9, y: pillRect.minY + 4, width: drawTextW, height: rawSize.height),
            withAttributes: attrs
        )
    }
}
