// [LAYER: UI]
import AppKit
import Foundation

/// High-clarity visual renderer for Pass 20 simulated CUA session telemetry on `OverlayReticleWindow`:
/// 1. Pulsing Focus-Trap Containment Fence (amber/coral dashed perimeter + trapped control counter + escape hint).
/// 2. Electric-cyan Active Keyboard Focus Ring (visually distinct from pointer cursor coordinates).
/// 3. Numbered Session Cursor Waypoint Breadcrumb Trail (shows recent session cursor path at a glance).
/// 4. Mode-Aware Simulated Cursor Cues (typing caret, drag vector tether, observing radar, trapped/blocked shield).
enum OverlayReticleRenderer {
    private static let waypointNumAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.monospacedDigitSystemFont(ofSize: 8.5, weight: .bold),
        .foregroundColor: NSColor.white
    ]
    private static let stepBadgeAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .bold),
        .foregroundColor: NSColor.white
    ]
    private static let stepOverlayAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .bold),
        .foregroundColor: NSColor.white
    ]
    private static let fenceDash: [CGFloat] = [8.0, 5.0]
    private static let escapeDash: [CGFloat] = [6.0, 4.0]
    private static let waypointDash: [CGFloat] = [4.0, 4.0]
    private static let tetherDash: [CGFloat] = [5.0, 4.0]
    private static let radarDash: [CGFloat] = [6.0, 6.0]

    static func drawFocusTrapFence(
        _ trap: ExternalCuaFocusTrapState,
        in bounds: NSRect,
        toAppKitRect: (CGRect) -> NSRect,
        breathe: CGFloat,
        drawPill: (String, NSPoint, NSColor, NSColor?) -> Void
    ) {
        guard trap.active else { return }
        let trapColor: NSColor = (trap.kind == "ambiguous_quarantine" || trap.kind == "privacy_shield" || trap.kind == "hs27_overlay_guard")
            ? .systemRed
            : .systemOrange

        if let cgBox = trap.cgContainerBounds {
            let r = toAppKitRect(cgBox).insetBy(dx: -5, dy: -5)
            // Soft outer scrim focusing visual attention strictly inside the trapped modal/popover
            let scrim = NSBezierPath(rect: bounds)
            scrim.windingRule = .evenOdd
            scrim.appendRoundedRect(r, xRadius: 12, yRadius: 12)
            trapColor.withAlphaComponent(0.06 + 0.04 * breathe).setFill()
            scrim.fill()

            // Outer translucent glow
            let glow = NSBezierPath(roundedRect: r.insetBy(dx: -3, dy: -3), xRadius: 14, yRadius: 14)
            glow.lineWidth = 5.0
            trapColor.withAlphaComponent(0.16 + 0.14 * breathe).setStroke()
            glow.stroke()

            // Crisp dashed containment fence
            let fence = NSBezierPath(roundedRect: r, xRadius: 11, yRadius: 11)
            fence.lineWidth = 2.4
            fence.setLineDash(fenceDash, count: 2, phase: breathe * 13.0)
            trapColor.withAlphaComponent(0.82 + 0.16 * breathe).setStroke()
            fence.stroke()

            var parts = [trap.displayKindTitle]
            if !trap.label.isEmpty { parts.append(String(trap.label.prefix(34))) }
            if trap.trappedElementCount > 0 { parts.append("\(trap.trappedElementCount) ctrl") }
            if trap.focusEscaped { parts.append("⚠ FOCUS ESCAPED") }
            if trap.blockedAttempts > 0 { parts.append("×\(trap.blockedAttempts) blocked") }
            drawPill(
                parts.joined(separator: " · "),
                NSPoint(x: max(12, r.minX), y: min(bounds.height - 32, r.maxY + 8)),
                trapColor,
                trapColor
            )
        } else {
            // Screen-level guard trap (e.g. Plan Read-Only Fence, Ambiguous Quarantine, Privacy Shield)
            let banner = "\(trap.displayKindTitle) · \(trap.label.isEmpty ? trap.escapeHint : trap.label)"
            drawPill(
                banner,
                NSPoint(x: max(16, bounds.midX - 150), y: max(20, bounds.minY + 26)),
                trapColor,
                trapColor
            )
        }
    }

    static func drawActiveKeyboardFocusRing(
        _ focus: ExternalCuaActiveFocusRing,
        in bounds: NSRect,
        toAppKitRect: (CGRect) -> NSRect,
        breathe: CGFloat,
        drawPill: (String, NSPoint, NSColor, NSColor?) -> Void
    ) {
        guard let cgRect = focus.cgBounds else { return }
        let r = toAppKitRect(cgRect).insetBy(dx: -3.5, dy: -3.5)
        let focusColor: NSColor = focus.inTrap ? .systemYellow : .systemCyan

        let halo = NSBezierPath(roundedRect: r.insetBy(dx: -2, dy: -2), xRadius: 9, yRadius: 9)
        halo.lineWidth = 4.0
        focusColor.withAlphaComponent(0.20 + 0.12 * breathe).setStroke()
        halo.stroke()

        let ring = NSBezierPath(roundedRect: r, xRadius: 7, yRadius: 7)
        ring.lineWidth = 2.0
        focusColor.withAlphaComponent(0.92).setStroke()
        ring.stroke()

        let roleTag = focus.role.isEmpty ? "control" : focus.role
        let lblTag = focus.label.isEmpty ? focus.elementId : String(focus.label.prefix(28))
        let text = lblTag.isEmpty ? "⌨ FOCUS · \(roleTag)" : "⌨ FOCUS · \(roleTag) · \(lblTag)"
        let anchorY = r.minY >= 34 ? (r.minY - 26) : min(bounds.height - 30, r.maxY + 6)
        drawPill(text, NSPoint(x: max(10, r.minX), y: anchorY), focusColor, nil)
    }

    /// Draws a pulsing coral-red focus-escape vector linking an active modal trap perimeter
    /// directly to an escaped `ActiveFocusRing` so operators immediately spot broken focus containment.
    static func drawFocusEscapeVector(
        trap: ExternalCuaFocusTrapState,
        focus: ExternalCuaActiveFocusRing,
        toAppKitRect: (CGRect) -> NSRect,
        breathe: CGFloat,
        drawPill: (String, NSPoint, NSColor, NSColor?) -> Void
    ) {
        guard trap.active, trap.focusEscaped,
              let trapCG = trap.cgContainerBounds,
              let focusCG = focus.cgBounds else { return }
        let tr = toAppKitRect(trapCG)
        let fr = toAppKitRect(focusCG)
        let fromPt = NSPoint(x: tr.midX, y: tr.midY)
        let toPt = NSPoint(x: fr.midX, y: fr.midY)

        let line = NSBezierPath()
        line.move(to: fromPt)
        line.line(to: toPt)
        line.lineWidth = 2.2
        line.setLineDash(escapeDash, count: 2, phase: breathe * 10.0)
        NSColor.systemRed.withAlphaComponent(0.75 + 0.22 * breathe).setStroke()
        line.stroke()

        let midPt = NSPoint(x: (fromPt.x + toPt.x) / 2.0, y: (fromPt.y + toPt.y) / 2.0 + 6.0)
        drawPill("⚠ FOCUS ESCAPED TRAP", midPt, .systemRed, .systemRed)
    }

    static func drawCursorWaypoints(
        _ waypoints: [ExternalCuaCursorWaypoint],
        toAppKitPoint: (CGPoint) -> NSPoint,
        accent: NSColor
    ) {
        let pts: [(Int, NSPoint, String)] = waypoints.enumerated().compactMap { idx, wp in
            guard let cg = wp.cgPoint else { return nil }
            return (idx + 1, toAppKitPoint(cg), wp.kind)
        }
        guard !pts.isEmpty else { return }

        if pts.count >= 2 {
            let connector = NSBezierPath()
            connector.move(to: pts[0].1)
            for item in pts.dropFirst() {
                connector.line(to: item.1)
            }
            connector.lineWidth = 1.5
            connector.setLineDash(waypointDash, count: 2, phase: 0)
            accent.withAlphaComponent(0.32).setStroke()
            connector.stroke()
        }

        for (i, item) in pts.enumerated() {
            let frac = CGFloat(i + 1) / CGFloat(max(1, pts.count))
            let radius: CGFloat = 6.5 + 1.5 * frac
            let dotRect = NSRect(x: item.1.x - radius, y: item.1.y - radius, width: radius * 2, height: radius * 2)
            accent.withAlphaComponent(0.28 + 0.55 * frac).setFill()
            NSBezierPath(ovalIn: dotRect).fill()
            NSColor.white.withAlphaComponent(0.65 * frac).setStroke()
            let outline = NSBezierPath(ovalIn: dotRect)
            outline.lineWidth = 1.0
            outline.stroke()

            let s = "\(item.0)" as NSString
            let sz = s.size(withAttributes: waypointNumAttrs)
            s.draw(at: NSPoint(x: dotRect.midX - sz.width / 2, y: dotRect.midY - sz.height / 2), withAttributes: waypointNumAttrs)
        }
    }

    static func drawCursorModeCue(
        at pt: NSPoint,
        fromPoint: NSPoint?,
        mode: String,
        breathe: CGFloat,
        accent: NSColor
    ) {
        switch mode {
        case "typing":
            // Animated blinking I-beam caret next to cursor tip
            let alpha = 0.35 + 0.65 * breathe
            let caret = NSBezierPath()
            caret.move(to: NSPoint(x: pt.x + 15, y: pt.y + 4))
            caret.line(to: NSPoint(x: pt.x + 15, y: pt.y - 12))
            caret.lineWidth = 2.0
            caret.lineCapStyle = .round
            NSColor.systemCyan.withAlphaComponent(alpha).setStroke()
            caret.stroke()
        case "dragging":
            if let origin = fromPoint {
                let tether = NSBezierPath()
                tether.move(to: origin)
                tether.line(to: pt)
                tether.lineWidth = 2.2
                tether.setLineDash(tetherDash, count: 2, phase: breathe * 9.0)
                accent.withAlphaComponent(0.75).setStroke()
                tether.stroke()
            }
        case "observing":
            let r: CGFloat = 14.0 + 6.0 * breathe
            let radar = NSBezierPath(ovalIn: NSRect(x: pt.x - r, y: pt.y - r, width: r * 2, height: r * 2))
            radar.lineWidth = 1.4
            radar.setLineDash(radarDash, count: 2, phase: breathe * 12.0)
            NSColor.systemTeal.withAlphaComponent(0.60).setStroke()
            radar.stroke()
        case "trapped", "blocked":
            let r: CGFloat = 15.0 + 3.0 * breathe
            let ring = NSBezierPath(ovalIn: NSRect(x: pt.x - r, y: pt.y - r, width: r * 2, height: r * 2))
            ring.lineWidth = 2.4
            NSColor.systemOrange.withAlphaComponent(0.88).setStroke()
            ring.stroke()
        case "waiting_human":
            let r: CGFloat = 14.0 + 4.0 * breathe
            let ring = NSBezierPath(ovalIn: NSRect(x: pt.x - r, y: pt.y - r, width: r * 2, height: r * 2))
            ring.lineWidth = 2.0
            NSColor.systemIndigo.withAlphaComponent(0.80).setStroke()
            ring.stroke()
        default:
            break
        }
    }

    static func resolveColor(_ name: String) -> NSColor {
        switch name {
        case "green": return .systemGreen
        case "orange": return .systemOrange
        case "red": return .systemRed
        case "indigo": return .systemIndigo
        default: return .controlAccentColor
        }
    }

    static func drawAnnotation(
        _ ann: ScreenVisualAnnotation,
        in bounds: NSRect,
        toAppKitRect: (CGRect) -> NSRect,
        toAppKitPoint: (CGPoint) -> NSPoint,
        drawPill: (String, NSPoint, NSColor, NSColor?) -> Void
    ) {
        let rect = toAppKitRect(ann.cgBounds)
        let color = resolveColor(ann.colorName)
        switch ann.kind {
        case "circle":
            let oval = NSBezierPath(ovalIn: rect.insetBy(dx: -6, dy: -6))
            color.withAlphaComponent(0.12).setFill()
            oval.fill()
            oval.lineWidth = 3.0
            color.withAlphaComponent(0.95).setStroke()
            oval.stroke()
        case "arrow":
            let endPt = NSPoint(x: rect.midX, y: rect.midY)
            let startPt = ann.fromCGPoint.map(toAppKitPoint)
                ?? NSPoint(x: max(24, endPt.x - 84), y: min(bounds.height - 24, endPt.y + 64))
            drawArrow(from: startPt, to: endPt, color: color)
        case "step_badge":
            let badgeSize: CGFloat = 26
            let bx = max(4, min(bounds.width - badgeSize - 4, rect.minX - 6))
            let by = max(4, min(bounds.height - badgeSize - 4, rect.maxY - badgeSize / 2))
            let circleRect = NSRect(x: bx, y: by, width: badgeSize, height: badgeSize)
            color.setFill()
            NSBezierPath(ovalIn: circleRect).fill()
            let numStr = "\(ann.stepNumber ?? 1)" as NSString
            let sz = numStr.size(withAttributes: stepBadgeAttrs)
            numStr.draw(at: NSPoint(x: circleRect.midX - sz.width / 2, y: circleRect.midY - sz.height / 2), withAttributes: stepBadgeAttrs)
        case "callout":
            break
        default:
            let box = NSBezierPath(roundedRect: rect.insetBy(dx: -4, dy: -4), xRadius: 10, yRadius: 10)
            color.withAlphaComponent(0.10).setFill()
            box.fill()
            box.lineWidth = 2.5
            color.withAlphaComponent(0.95).setStroke()
            box.stroke()
        }
        if let step = ann.stepNumber, ann.kind != "step_badge" {
            let bx = max(4, min(bounds.width - 26, rect.minX - 12))
            let by = max(4, min(bounds.height - 26, rect.maxY - 12))
            let badgeRect = NSRect(x: bx, y: by, width: 22, height: 22)
            color.setFill()
            NSBezierPath(ovalIn: badgeRect).fill()
            let s = "\(step)" as NSString
            let sz = s.size(withAttributes: stepOverlayAttrs)
            s.draw(at: NSPoint(x: badgeRect.midX - sz.width / 2, y: badgeRect.midY - sz.height / 2), withAttributes: stepOverlayAttrs)
        }
        if let label = ann.label, !label.isEmpty {
            drawPill(label, NSPoint(x: rect.minX, y: rect.maxY + 8), color, nil)
        }
    }

    private static func drawArrow(from start: NSPoint, to end: NSPoint, color: NSColor) {
        let shaft = NSBezierPath()
        shaft.move(to: start)
        shaft.line(to: end)
        shaft.lineWidth = 3.0
        shaft.lineCapStyle = .round
        color.withAlphaComponent(0.95).setStroke()
        shaft.stroke()

        let angle = atan2(end.y - start.y, end.x - start.x)
        let headLen: CGFloat = 14
        let spread: CGFloat = 0.45
        let head = NSBezierPath()
        head.move(to: end)
        head.line(to: NSPoint(x: end.x - headLen * cos(angle - spread), y: end.y - headLen * sin(angle - spread)))
        head.line(to: NSPoint(x: end.x - headLen * cos(angle + spread), y: end.y - headLen * sin(angle + spread)))
        head.close()
        color.setFill()
        head.fill()
    }
}
