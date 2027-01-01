// [LAYER: UI]
import CoreGraphics
import Foundation

/// Cursor flight style for the visible AI Agent Cursor rendered by `OverlayReticleWindow`.
/// Mirrors Rust `src/plumbing/cua_hardening.rs::CursorMotionStyle` identically.
enum CuaMotionStyle: String, CaseIterable {
    case signatureArc = "signature-arc"
    case springSettle = "spring-settle"
    case magnetic = "magnetic"
    case cometSwoop = "comet-swoop"
    case adaptive = "adaptive"
    case classic = "classic"

    var label: String {
        switch self {
        case .signatureArc: return "Signature Arc"
        case .springSettle: return "Spring Settle"
        case .magnetic: return "Magnetic"
        case .cometSwoop: return "Comet Swoop"
        case .adaptive: return "Adaptive"
        case .classic: return "Classic"
        }
    }

    static func parse(_ raw: String?) -> CuaMotionStyle {
        let norm = (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .replacingOccurrences(of: "_", with: "-")
        return CuaMotionStyle(rawValue: norm) ?? .signatureArc
    }
}

/// Fitts's-Law timing preset for minimum-jerk agent cursor motion.
enum CuaMotionTiming: String, CaseIterable {
    case native = "native"
    case fitts = "fitts"
    case fixed = "fixed"
    case relaxed = "relaxed"
    case steady = "steady"
    case calm = "calm"
    case deliberate = "deliberate"

    func durationMs(distancePx: Double, customMs: Double? = nil) -> Double {
        if let customMs, customMs.isFinite {
            return min(10_000.0, max(16.0, customMs))
        }
        let d = distancePx.isFinite ? max(1.0, distancePx) : 1.0
        let fitts = min(1300.0, 140.0 + 110.0 * max(0.0, log2(d / 20.0)))
        switch self {
        case .native: return 16.0
        case .fitts: return fitts
        case .fixed: return 1430.0
        case .relaxed: return max(450.0, fitts)
        case .steady: return max(600.0, fitts)
        case .calm: return max(750.0, fitts)
        case .deliberate: return min(1300.0, max(450.0, fitts))
        }
    }
}

struct CuaTrajectorySample: Equatable {
    let tMs: Double
    let point: CGPoint
    let glowAlpha: CGFloat
    let squish: CGFloat
}

struct CuaTrajectory: Equatable {
    let style: CuaMotionStyle
    let timing: CuaMotionTiming
    let durationMs: Double
    let samples: [CuaTrajectorySample]
}

/// Pure 120Hz minimum-jerk quintic (`10u^3 - 15u^4 + 6u^5`) cursor trajectory planner.
enum CuaCursorMotion {
    static let dtMs: Double = 1000.0 / 120.0

    static func planTrajectory(
        from: CGPoint,
        to: CGPoint,
        style: CuaMotionStyle = .signatureArc,
        timing: CuaMotionTiming = .fitts,
        customMs: Double? = nil,
        displayBounds: CGRect? = nil
    ) -> CuaTrajectory {
        let sx = from.x.isFinite ? Double(from.x) : 0.0
        let sy = from.y.isFinite ? Double(from.y) : 0.0
        let tx = to.x.isFinite ? Double(to.x) : sx
        let ty = to.y.isFinite ? Double(to.y) : sy
        let dx = tx - sx
        let dy = ty - sy
        let dist = hypot(dx, dy)
        let durationMs = timing.durationMs(distancePx: dist, customMs: customMs)
        let steps = min(360, max(2, Int(ceil(durationMs / dtMs))))

        let arcAmp: Double = {
            switch style {
            case .signatureArc, .adaptive: return min(64.0, dist * 0.14)
            case .cometSwoop: return min(96.0, dist * 0.22)
            case .magnetic: return min(36.0, dist * 0.08)
            case .springSettle, .classic: return 0.0
            }
        }()
        let perpX = dist > 1e-6 ? (-dy / dist) : 0.0
        let perpY = dist > 1e-6 ? (dx / dist) : 0.0

        var samples = [CuaTrajectorySample]()
        samples.reserveCapacity(steps + 1)
        for i in 0...steps {
            let u = Double(i) / Double(steps)
            let ease: Double = {
                switch style {
                case .classic:
                    return u
                case .springSettle:
                    if i == steps { return 1.0 }
                    let u3 = u * u * u
                    let q = u3 * (10.0 + u * (-15.0 + 6.0 * u))
                    return q + 0.03 * sin(u * 2.0 * .pi) * (1.0 - u)
                default:
                    let u3 = u * u * u
                    return u3 * (10.0 + u * (-15.0 + 6.0 * u))
                }
            }()
            let arc = sin(u * .pi) * arcAmp
            var x = sx + dx * ease + perpX * arc
            var y = sy + dy * ease + perpY * arc
            if let bounds = displayBounds, bounds.width > 0, bounds.height > 0 {
                x = min(Double(bounds.maxX), max(Double(bounds.minX), x))
                y = min(Double(bounds.maxY), max(Double(bounds.minY), y))
            }
            let glow = CGFloat(min(1.0, max(0.0, sin(u * .pi))))
            let squish: CGFloat = u > 0.9 ? CGFloat(max(0.85, 1.0 - 0.12 * ((u - 0.9) * 10.0))) : 1.0
            samples.append(CuaTrajectorySample(
                tMs: u * durationMs,
                point: CGPoint(x: x, y: y),
                glowAlpha: glow,
                squish: squish
            ))
        }
        return CuaTrajectory(style: style, timing: timing, durationMs: durationMs, samples: samples)
    }

    /// Distance-adaptive natural flight duration matching Rust's real OS pointer kinematics (`65..220ms`)
    /// so the visual AI Agent Cursor and real macOS pointer arrive in synchronized lockstep.
    static func naturalFlightDurationMs(distancePx: Double) -> Double {
        guard distancePx.isFinite, distancePx >= 6.0 else { return 40.0 }
        return min(220.0, max(65.0, 58.0 + 36.0 * log2(max(1.0, distancePx / 24.0))))
    }

    struct SmoothScrollPulse: Equatable {
        let dx: Int32
        let dy: Int32
        let phase: Int64 // 1 = Began, 2 = Changed, 4 = Ended
    }

    /// Pure 120Hz minimum-jerk continuous trackpad scroll planner with exact integer residual
    /// error diffusion (`sum(pulses) == total`, zero pixel drift, zero jarring jumps).
    static func planSmoothScrollPulses(deltaX: Int32, deltaY: Int32) -> [SmoothScrollPulse] {
        let mag = Double(max(abs(deltaX), abs(deltaY)))
        guard mag >= 1.0 else { return [] }
        let steps = max(12, min(24, Int((10.0 + sqrt(mag / 55.0) * 4.5).rounded())))
        var pulses = [SmoothScrollPulse]()
        pulses.reserveCapacity(steps)
        var emittedX: Int32 = 0
        var emittedY: Int32 = 0
        for i in 1...steps {
            let u = Double(i) / Double(steps)
            let u3 = u * u * u
            let cum = u3 * (10.0 + u * (-15.0 + 6.0 * u))
            let targetX: Int32 = (i == steps) ? deltaX : Int32((Double(deltaX) * cum).rounded())
            let targetY: Int32 = (i == steps) ? deltaY : Int32((Double(deltaY) * cum).rounded())
            let stepDx = targetX - emittedX
            let stepDy = targetY - emittedY
            emittedX = targetX
            emittedY = targetY
            let phase: Int64 = (i == 1) ? 1 : (i == steps ? 4 : 2)
            pulses.append(SmoothScrollPulse(dx: stepDx, dy: stepDy, phase: phase))
        }
        return pulses
    }

    /// Dispatches Apple Magic Trackpad-style continuous smooth pixel scrolling via a private `CGEventSource`,
    /// preserving explicit modifier flags (e.g., `Option+Scroll`, `Cmd+Scroll`) and cleanly emitting a
    /// phase-ended event if Human Override aborts mid-scroll.
    static func postSmoothTrackpadScroll(
        at point: CGPoint?,
        deltaX: Int32,
        deltaY: Int32,
        modifiers: CGEventFlags = [],
        source: CGEventSource? = nil,
        shouldAbort: (() -> Bool)? = nil
    ) {
        let pulses = planSmoothScrollPulses(deltaX: deltaX, deltaY: deltaY)
        let src = source ?? CGEventSource(stateID: .privateState)
        let isContinuousField = CGEventField(rawValue: 88)
        let scrollPhaseField = CGEventField(rawValue: 99)
        for (idx, p) in pulses.enumerated() {
            if shouldAbort?() == true {
                if let endEv = CGEvent(scrollWheelEvent2Source: src, units: .pixel, wheelCount: 2, wheel1: 0, wheel2: 0, wheel3: 0) {
                    endEv.flags = modifiers
                    endEv.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
                    if let f = isContinuousField { endEv.setIntegerValueField(f, value: 1) }
                    if let f = scrollPhaseField { endEv.setIntegerValueField(f, value: 4) }
                    if let pt = point { endEv.location = pt }
                    endEv.post(tap: .cghidEventTap)
                }
                return
            }
            if let ev = CGEvent(scrollWheelEvent2Source: src, units: .pixel, wheelCount: 2, wheel1: p.dy, wheel2: p.dx, wheel3: 0) {
                ev.flags = modifiers
                ev.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
                if let f = isContinuousField { ev.setIntegerValueField(f, value: 1) }
                if let f = scrollPhaseField { ev.setIntegerValueField(f, value: p.phase) }
                if let pt = point { ev.location = pt }
                ev.post(tap: .cghidEventTap)
            }
            if idx + 1 < pulses.count {
                usleep(8_000)
            }
        }
    }
}
