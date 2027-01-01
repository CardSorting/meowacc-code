// [LAYER: UI]
import AppKit
import Foundation

enum OverlayControlMode: Int, CaseIterable {
    case act = 0
    case guide = 1
    case confirm = 2

    var title: String {
        switch self {
        case .act: return "Act"
        case .guide: return "Guide"
        case .confirm: return "Confirm"
        }
    }

    var postureSlug: String {
        switch self {
        case .act: return "accept_edits"
        case .guide: return "plan"
        case .confirm: return "ask"
        }
    }

    var profileId: String {
        switch self {
        case .act: return "computer-use-operator"
        case .guide: return "guarded-observer"
        case .confirm: return "computer-use-operator"
        }
    }
}

enum OverlaySpeedTierOption: String, CaseIterable {
    case fastest = "fastest"
    case balanced = "balanced"
    case deepAstra = "deep_astra"

    var title: String {
        switch self {
        case .fastest: return "Fastest"
        case .balanced: return "Balanced"
        case .deepAstra: return "Deep Astra"
        }
    }

    var reasoningEffort: String {
        switch self {
        case .fastest: return "low"
        case .balanced: return "medium"
        case .deepAstra: return "xhigh"
        }
    }

    var visionDetail: String {
        switch self {
        case .fastest: return "high"
        case .balanced, .deepAstra: return "original"
        }
    }

    var streamFps: Int {
        switch self {
        case .fastest: return 4
        case .balanced: return 2
        case .deepAstra: return 1
        }
    }
}

enum OverlayTab: Int, CaseIterable {
    case operate = 0
    case vision = 1
    case safety = 2
    case settings = 3

    var title: String {
        switch self {
        case .operate: return "Operate"
        case .vision: return "Vision"
        case .safety: return "Safety"
        case .settings: return "Settings"
        }
    }

    var symbolName: String {
        switch self {
        case .operate: return "sparkles"
        case .vision: return "eye"
        case .safety: return "shield.lefthalf.filled"
        case .settings: return "slider.horizontal.3"
        }
    }
}

enum OverlayAnchorEdge: String, CaseIterable {
    case topCenter = "top_center"
    case topRight = "top_right"
    case bottomCenter = "bottom_center"
    case topLeft = "top_left"

    var label: String {
        switch self {
        case .topCenter: return "Top Center"
        case .topRight: return "Top Right"
        case .bottomCenter: return "Bottom Center"
        case .topLeft: return "Top Left"
        }
    }

    func frame(for size: NSSize, in visibleFrame: NSRect, margin: CGFloat = 14) -> NSRect {
        let x: CGFloat
        let y: CGFloat
        switch self {
        case .topCenter:
            x = visibleFrame.midX - size.width / 2
            y = visibleFrame.maxY - size.height - margin
        case .topRight:
            x = visibleFrame.maxX - size.width - margin
            y = visibleFrame.maxY - size.height - margin
        case .bottomCenter:
            x = visibleFrame.midX - size.width / 2
            y = visibleFrame.minY + margin
        case .topLeft:
            x = visibleFrame.minX + margin
            y = visibleFrame.maxY - size.height - margin
        }
        return NSRect(x: x.rounded(), y: y.rounded(), width: size.width, height: size.height)
    }
}

/// Visual focus-screen presentation styles when an agent has active control of the Mac.
enum OverlayFocusScreenMode: String, CaseIterable {
    case edgeGlow = "edge_glow"
    case spotlight = "spotlight"
    case minimal = "minimal"

    var title: String {
        switch self {
        case .edgeGlow: return "Edge Glow"
        case .spotlight: return "Spotlight"
        case .minimal: return "Minimal"
        }
    }

    var symbolName: String {
        switch self {
        case .edgeGlow: return "viewfinder"
        case .spotlight: return "scope"
        case .minimal: return "cursorarrow"
        }
    }

    var shortDescription: String {
        switch self {
        case .edgeGlow: return "Luminous screen border + controlled window frame + live agent cursor"
        case .spotlight: return "Softly dims desktop outside the controlled window so focus is unmistakable"
        case .minimal: return "Compact control pill + agent cursor without border glow"
        }
    }

    static func parse(_ raw: String?) -> OverlayFocusScreenMode {
        guard let raw, let m = OverlayFocusScreenMode(rawValue: raw) else { return .edgeGlow }
        return m
    }
}

extension OverlayStateStore {
    static func formatResilienceSummary(from payload: [String: Any]) -> String {
        let eq = payload["equilibrium"] as? [String: Any] ?? [:]
        let lc = payload["lifecycle"] as? [String: Any] ?? [:]
        let bus = payload["sessionBus"] as? [String: Any] ?? [:]
        let guardStats = payload["sequenceGuard"] as? [String: Any] ?? [:]
        let journal = payload["journal"] as? [String: Any] ?? [:]
        let dr = payload["storageDr"] as? [String: Any] ?? [:]
        let budget = payload["actionBudget"] as? [String: Any] ?? [:]
        let liveness = payload["liveness"] as? [String: Any] ?? [:]
        let obs = payload["observability"] as? [String: Any] ?? [:]

        let eqState = (eq["state"] as? String ?? "NORMAL").uppercased()
        let p99 = (eq["classAP99Us"] as? NSNumber)?.intValue ?? 0
        let shed = (eq["shedCount"] as? NSNumber)?.intValue ?? 0
        let mode = (lc["mode"] as? String ?? "active").uppercased()
        let shards = (bus["shardCount"] as? NSNumber)?.intValue ?? 64
        let frames = (journal["validEventFrames"] as? NSNumber)?.intValue ?? 0
        let snaps = (dr["snapshotCount"] as? NSNumber)?.intValue ?? 0
        let tripped = (budget["manualCircuitTripped"] as? Bool) ?? false
        let cycles = (liveness["cyclesDetected"] as? NSNumber)?.intValue ?? 0
        let obsWarn = ((obs["warnCount"] as? NSNumber)?.intValue ?? 0)
            + ((obs["errorCount"] as? NSNumber)?.intValue ?? 0)
            + ((obs["criticalCount"] as? NSNumber)?.intValue ?? 0)
        let blocked = ((guardStats["staleReplaysBlocked"] as? NSNumber)?.intValue ?? 0)
            + ((guardStats["outOfOrderBlocked"] as? NSNumber)?.intValue ?? 0)
            + ((guardStats["invalidCoordsBlocked"] as? NSNumber)?.intValue ?? 0)
            + ((guardStats["burstOrCooldownBlocked"] as? NSNumber)?.intValue ?? 0)
        let circuitLabel = tripped ? "TRIP" : "OK"
        return "Eq:\(eqState) · p99:\(p99)µs · Shed:\(shed) · Mode:\(mode) · Bus:\(shards)sh · WAL:\(frames)f · DR:\(snaps) · Ckt:\(circuitLabel) · Cyc:\(cycles) · ObsW:\(obsWarn) · Grd:\(blocked)"
    }

    static func formatCuaSessionSummary(from payload: [String: Any]) -> String {
        let scope = (payload["scopeKey"] as? String) ?? "workspace:global"
        let bridge = (payload["sessionBridge"] as? [String: Any]) ?? payload
        let chainValid = (bridge["chainValid"] as? Bool) ?? true
        let dedup = (bridge["dedupHitsSaved"] as? NSNumber)?.intValue ?? 0
        let facts = (bridge["activeFactsCount"] as? NSNumber)?.intValue ?? 0
        let finalized = (bridge["finalizedClaimsCount"] as? NSNumber)?.intValue
            ?? (bridge["finalizedClaims"] as? NSNumber)?.intValue ?? 0
        let settled = (bridge["settledClaimsCount"] as? NSNumber)?.intValue
            ?? (bridge["settledClaims"] as? NSNumber)?.intValue ?? 0
        let chainTag = chainValid ? "Chain ✓" : "Chain ⚠"
        if let seal = bridge["finalitySealHash"] as? String, !seal.isEmpty {
            return "CUA [\(scope)] · \(chainTag) · Dedup:\(dedup) · Facts:\(facts) · Settled:\(settled) · Seal:\(seal.prefix(10))"
        }
        return "CUA [\(scope)] · \(chainTag) · Dedup:\(dedup) · Facts:\(facts) · Settled:\(settled) · Final:\(finalized)"
    }

    var cuaFooterBadge: String {
        if let sealRange = cuaSessionSummary.range(of: "Seal:") {
            let tail = String(cuaSessionSummary[sealRange.lowerBound...].prefix(13))
            return "CUA \(tail)"
        }
        if cuaSessionSummary.contains("Chain ⚠") {
            return "CUA Chain ⚠"
        }
        if let dedupRange = cuaSessionSummary.range(of: "Dedup:") {
            let after = cuaSessionSummary[dedupRange.lowerBound...]
            let token = after.split(separator: " ").first.map(String.init) ?? "Dedup:0"
            return "CUA ✓ · \(token)"
        }
        return "CUA ✓"
    }

    var hs27SelfClickGuardSummary: String {
        let boundsTag: String
        if let b = overlayCGBounds {
            boundsTag = "Bounds Synced [\(Int(b.origin.x)),\(Int(b.origin.y)) \(Int(b.width))×\(Int(b.height))]"
        } else {
            boundsTag = "HUD Hidden"
        }
        let modalTag = pendingApproval != nil ? "Modal Lock ON" : "Modal Idle"
        return "HS-27 Guard: \(boundsTag) · \(modalTag) · \(deliveryMode.label)"
    }

    /// True whenever EITHER the local Studio overlay agent OR an external MCP/CLI agent currently has control.
    var isAnyAgentControlling: Bool {
        !humanOverrideActive && (isAgentRunning || externalPresence?.active == true)
    }

    /// True whenever the agent is actively paused waiting on the user for missing form context.
    var isAwaitingUserFieldInput: Bool {
        pendingFieldPrompt != nil || externalPresence?.phase == "awaiting_user_input"
    }

    /// Always keep the concise secondary status/purpose strip visible in the collapsed banner so
    /// the floating pill never looks ambiguous when minimized or idling on screen.
    var shouldShowReassuranceStrip: Bool {
        true
    }

    var effectiveDisplayAlert: OverlayRuntimeAlert? {
        if let runtimeAlert { return runtimeAlert }
        if !isRuntimeConnected && runtimeWaitSeconds >= 4 {
            return OverlayRuntimeAlert(
                kind: .runtimeStarting,
                severity: .starting,
                title: "Still starting runtime (\(runtimeWaitSeconds)s)…",
                detail: connectionStatus,
                remediation: "Click Restart Runtime if startup has stalled, or Copy Diagnostics to inspect runtime logs.",
                providerId: nil,
                providerLabel: nil,
                modelId: nil,
                recommendedFallbackProvider: nil,
                recommendedFallbackLabel: nil,
                recommendedFallbackModel: nil,
                failedPrompt: nil,
                canRetry: false
            )
        }
        return nil
    }

    /// True whenever an active Focus Trap (modal, ARIA dialog, sheet, or security fence) constrains the agent.
    var isFocusTrapped: Bool {
        externalPresence?.focusTrap?.active == true
    }

    /// Crisp semantic ownership badge shown at the leading edge of the collapsed Dynamic Island banner.
    var pillRoleBadgeText: String {
        if humanOverrideActive { return "YOU HAVE CONTROL" }
        if isAwaitingUserFieldInput { return "PAUSED · INPUT" }
        if pendingApproval != nil { return "APPROVAL" }
        if isFocusTrapped { return "FOCUS TRAPPED" }
        if isAnyAgentControlling { return "AGENT DRIVING" }
        if let ext = externalPresence, !ext.active { return "COMPLETE" }
        if isRecordingScreen { return "RECORDING" }
        if voiceState.isListening { return "LISTENING" }
        if let alert = effectiveDisplayAlert { return alert.pillRoleBadge }
        return "AGENT OVERLAY"
    }

    var activeAgentDisplayName: String {
        if let ext = externalPresence, !ext.agentName.isEmpty {
            return ext.agentName
        }
        return "HEAV3NS-OVER"
    }

    var activeControlSourceBadge: String? {
        guard let ext = externalPresence else { return nil }
        if !ext.active { return nil }
        return ext.source.uppercased()
    }

    var activeTargetAppName: String {
        if let ext = externalPresence, !ext.targetApp.isEmpty {
            return ext.targetApp
        }
        if let app = latestScene?.appName, !app.isEmpty {
            return app
        }
        return "Desktop"
    }

    var activeTargetWindowTitle: String {
        if let ext = externalPresence, !ext.targetWindow.isEmpty {
            return ext.targetWindow
        }
        return latestScene?.windowTitle ?? ""
    }

    var activeStepBadgeText: String? {
        guard isAnyAgentControlling else { return nil }
        var parts = [String]()
        if let src = activeControlSourceBadge {
            parts.append(src)
        }
        if let ext = externalPresence, ext.stepIndex > 0 {
            parts.append("Step \(ext.stepIndex)")
        }
        if let started = activeControlStartedAt {
            let secs = max(0, Int(Date().timeIntervalSince(started)))
            parts.append("\(secs)s")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// Secondary reassurance & purpose line shown inside the Dynamic Island banner across ALL states
    /// (Active, Paused for Input, Human Control, Complete, and Standby) so its role is never ambiguous.
    var reassuranceSecondaryLine: String {
        if humanOverrideActive {
            let reason = humanOverrideReason?.replacingOccurrences(of: "_", with: " ") ?? "manual pause"
            return "You have control (\(reason)) · Mouse & keyboard are yours · Click Resume when ready"
        }
        if isAwaitingUserFieldInput {
            return "Agent paused cleanly — answer below (typing extends timer) · Esc skips"
        }
        if pendingApproval != nil {
            return "Agent paused before sensitive action · Allow or Deny below"
        }
        if let ext = externalPresence, !ext.active {
            return "\(activeTargetAppName) · Agent finished cleanly · You have control"
        }
        if isAnyAgentControlling {
            var segments = [String]()
            let app = activeTargetAppName
            let win = activeTargetWindowTitle
            if !win.isEmpty && win != app {
                segments.append("\(app) · \(String(win.prefix(28)))")
            } else {
                segments.append(app)
            }
            if let trap = externalPresence?.focusTrap, trap.active {
                let lbl = trap.label.isEmpty ? trap.displayKindTitle : "\(trap.displayKindTitle): \(String(trap.label.prefix(24)))"
                segments.append(lbl)
            } else if let focus = externalPresence?.activeFocus, !focus.label.isEmpty {
                segments.append("Focus: \(String(focus.label.prefix(22)))")
            }
            if let ext = externalPresence, ext.recentSteps.count >= 2 {
                let prev = ext.recentSteps[ext.recentSteps.count - 2]
                segments.append("Prev: \(String(prev.title.prefix(24)))")
            } else if let ext = externalPresence, !ext.actionDetail.isEmpty {
                segments.append(String(ext.actionDetail.prefix(28)))
            }
            segments.append("Esc×2 to take over")
            return segments.joined(separator: " · ")
        }
        if !isRuntimeConnected {
            if let alert = effectiveDisplayAlert {
                return "\(alert.detail) · Click banner to Restart or Copy Diagnostics"
            }
            return "\(connectionStatus) · ⌥Space HUD · Click × to hide"
        }
        if let alert = effectiveDisplayAlert {
            return alert.recommendedFallbackLabel.map { "\(alert.remediation) (Ready: \($0))" } ?? alert.remediation
        }
        let app = activeTargetAppName
        if app != "Desktop" {
            return "Standby on \(app) · Click banner for HUD (⌥Space) · ⌥V Voice"
        }
        return "Desktop agent standby · Click banner for HUD (⌥Space) · ⌥V Voice"
    }

    /// Unified step timeline across external MCP runs and local Overlay audit events.
    var unifiedLiveSteps: [ExternalCuaPresenceStep] {
        if let ext = externalPresence, !ext.recentSteps.isEmpty {
            return ext.recentSteps
        }
        return auditTrail.suffix(8).enumerated().map { idx, ev in
            ExternalCuaPresenceStep(
                seq: UInt64(idx + 1),
                kind: ev.category,
                title: ev.message,
                detail: "",
                targetApp: latestScene?.appName ?? "Desktop",
                atMs: UInt64(max(0, ev.timestamp.timeIntervalSince1970 * 1000.0))
            )
        }
    }

    private static let auditTraceISOFormatter = ISO8601DateFormatter()

    func formattedAuditTrace() -> String {
        let fmt = Self.auditTraceISOFormatter
        var lines = [
            "HEAV3NS-OVER Diagnostic Audit Trace",
            "Model: \(activeModel) | Mode: \(controlMode.title) | Focus: \(focusScreenMode.title) | Speed: \(speedTier.title) (\(reasoningEffort)) | Delivery: \(deliveryMode.label) | Cursor: \(cursorMotionStyle.label) | Shield: \(privacyShieldEnabled ? "ON (\(shieldedApps.count) apps)" : "OFF")",
            "Session Bridge: \(cuaSessionSummary)"
        ]
        if let plan = activePhasePlan {
            lines.append("Phase Plan: \(plan.goal) (\(plan.passedCount)/\(plan.phases.count) passed, \(plan.totalPassesExecuted) passes)")
        }
        for ev in auditTrail {
            lines.append("[\(fmt.string(from: ev.timestamp))] [\(ev.category.uppercased())] \(ev.message)")
        }
        return lines.joined(separator: "\n")
    }

    /// Concise status headline rendered in the collapsed Ambient / Dynamic Island Pill.
    var pillHeadline: String {
        if humanOverrideActive { return "Paused · You have control" }
        if let fp = pendingFieldPrompt {
            let lbl = String(fp.label.prefix(34))
            return "Needs input: \(lbl)"
        }
        if pendingApproval != nil { return "Approval required" }
        if let ext = externalPresence {
            if ext.active {
                let action = ext.actionTitle.isEmpty ? "Operating \(activeTargetAppName)" : ext.actionTitle
                return "\(ext.agentName) · \(action)"
            }
            return ext.actionTitle.isEmpty ? "Finished · You have control" : ext.actionTitle
        }
        if isRecordingScreen && !isAgentRunning && !voiceState.isListening {
            return "REC · \(latestScene?.appName ?? "Screen")"
        }
        if voiceState.isListening {
            if !partialTranscript.isEmpty {
                let snippet = String(partialTranscript.suffix(34))
                return "“\(snippet)”"
            }
            return handsFreeEnabled ? "Hands-Free Listening…" : "Listening…"
        }
        if isAgentRunning {
            if let plan = activePhasePlan, let idx = plan.activeIndex {
                let p = plan.phases[idx]
                return "Phase \(idx + 1)/\(plan.phases.count) · Pass \(max(1, p.passNumber)) · \(p.title)"
            }
            return liveActionSummary
        }
        if let plan = activePhasePlan, let idx = plan.activeIndex {
            let p = plan.phases[idx]
            return "Phase \(idx + 1)/\(plan.phases.count) · \(p.title)"
        }
        if !isRuntimeConnected { return runtimeWaitSeconds >= 4 ? "Starting runtime (\(runtimeWaitSeconds)s)…" : connectionStatus }
        if let alert = effectiveDisplayAlert { return alert.pillHeadline }
        if let app = latestScene?.appName, !app.isEmpty, app != "Desktop" {
            return handsFreeEnabled ? "Hands-Free · \(app)" : "Ready · \(app)"
        }
        return handsFreeEnabled ? "Hands-Free Ready" : "Ready · Idle"
    }
}
