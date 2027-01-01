// [LAYER: UI]
import AppKit
import Foundation

extension OverlayCoordinator {

    // MARK: - Operations

    /// Handles Raycast/Linear-style local slash commands in 0ms without burning an LLM round-trip.
    /// Returns `true` if handled locally.
    @discardableResult
    func handleLocalSlashCommand(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("/") else { return false }
        let cmd = trimmed.lowercased()
        switch cmd {
        case "/observe", "/o":
            observeScreenNow(syncToRuntime: true)
            state.setActiveTab(.vision)
            return true
        case "/plan":
            executeQuickAction("auto_roll_plan")
            return true
        case "/verify":
            executePhaseAction("verify")
            return true
        case "/bg", "/background":
            desktopDriver.defaultDeliveryMode = .backgroundPreferred
            state.setDeliveryMode(.backgroundPreferred)
            persistPreferences()
            syncOverlayStateToRuntime()
            state.appendTranscript(isUser: false, text: "Switched delivery mode to Background-First.")
            return true
        case "/fg", "/foreground":
            desktopDriver.defaultDeliveryMode = .foreground
            state.setDeliveryMode(.foreground)
            persistPreferences()
            syncOverlayStateToRuntime()
            state.appendTranscript(isUser: false, text: "Switched delivery mode to Foreground.")
            return true
        case "/vision":
            state.setActiveTab(.vision); return true
        case "/safety":
            state.setActiveTab(.safety); return true
        case "/permissions", "/perms":
            refreshPermissions()
            state.setActiveTab(.safety)
            let p = state.permissions
            let summary = "Permissions — Accessibility: \(p.accessibility.displayLabel) · Input Monitoring: \(p.inputMonitoring.displayLabel) · Screen Recording: \(p.screenRecording.displayLabel). Click 'Enable Desktop Permissions' in Safety to opt in (Chrome CDP web tasks work with 0 macOS permissions)."
            state.appendTranscript(isUser: false, text: summary)
            return true
        case "/settings":
            state.setActiveTab(.settings); return true
        case "/clear":
            reticleWindow.clearAnnotations()
            state.clearTranscript()
            return true
        case "/stop":
            emergencyStop(reason: "slash_stop"); return true
        case "/resume":
            releaseHumanOverride(); return true
        case "/context", "/ctx", "/dedup":
            runQueueAction("cuaContext")
            state.setActiveTab(.safety)
            state.appendTranscript(isUser: false, text: "Refreshing unified CUA Session Context & Settlement Bridge…")
            return true
        case "/reconcile":
            runQueueAction("cuaReconcile")
            state.appendTranscript(isUser: false, text: "Reconciling CUA knowledge facts & settlement ledger…")
            return true
        case "/finalize":
            runQueueAction("cuaFinalize")
            state.appendTranscript(isUser: false, text: "Sealing CUA session finality…")
            return true
        case "/help", "/?":
            state.appendTranscript(
                isUser: false,
                text: "Commands: /observe · /plan · /verify · /permissions · /context · /reconcile · /finalize · /bg · /fg · /vision · /safety · /settings · /stop · /resume · /clear"
            )
            return true
        default:
            return false
        }
    }

    func submitInstruction(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if handleLocalSlashCommand(trimmed) { return }
        // Zero-LLM-call deterministic HUD direct-command fast path (with denial/correction safety guard)
        switch HandsFreeVoiceController.classifyDirectHudCommand(trimmed) {
        case .refusedSafetyGuard(let reason):
            let low = trimmed.lowercased()
            let navSignals = ["tab", "page", "reload", "refresh", "scroll", "stay", "back", "forward", "switch", "navigate", "chrome", "safari", "arc", "browser", "window"]
            if navSignals.contains(where: { low.contains($0) }) {
                state.appendTranscript(isUser: true, text: trimmed)
                state.appendTranscript(isUser: false, text: "No navigation action performed (safety guard preserved: \(reason)).")
                return
            }
        case .eligible(let cmdLabel):
            if state.humanOverrideActive { releaseHumanOverride() }
            state.appendTranscript(isUser: true, text: trimmed)
            state.setLiveActionSummary("Executing \(cmdLabel) (0 model calls)…")
            runtime.request("overlay.directCommand", params: ["text": trimmed]) { [weak self] res in
                guard let self else { return }
                if case .success(let payload) = res, (payload["handled"] as? Bool) == true {
                    let msg = (payload["response"] as? String) ?? "Executed \(cmdLabel) locally."
                    self.state.appendTranscript(isUser: false, text: msg)
                    self.state.setLiveActionSummary("Ready")
                    if self.state.handsFreeEnabled { self.voice.speakResponse(msg) }
                    return
                }
                self.submitToModelRuntime(trimmed)
            }
            return
        case .notEligible:
            break
        }
        submitToModelRuntime(trimmed)
    }

    private func submitToModelRuntime(_ trimmed: String) {
        if state.humanOverrideActive {
            releaseHumanOverride()
        }
        autoCollapsedForActiveRun = false
        state.clearTransientFailureAlerts()
        state.setLastSubmittedPrompt(trimmed)
        state.appendTranscript(isUser: true, text: trimmed)
        state.setAgentRunning(true, summary: "Thinking…")
        observeScreenNow(syncToRuntime: true)
        runtime.request("task.submit", params: ["text": trimmed, "interactiveApproval": true]) { [weak self] result in
            guard let self else { return }
            if case .failure(let err) = result {
                self.state.setAgentRunning(false)
                let clean = RuntimeClient.redactSensitiveText(err.localizedDescription)
                self.state.appendTranscript(isUser: false, text: "Could not start task: \(clean)")
                let alert = OverlayRuntimeAlert.classifyFailure(
                    failureObj: nil,
                    rawError: clean,
                    activeProvider: self.state.activeProvider,
                    activeModel: self.state.activeModel,
                    availableModels: self.state.availableModels,
                    failedPrompt: trimmed
                )
                self.state.setRuntimeAlert(alert)
            }
        }
    }

    func steerActiveRun(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        state.appendTranscript(isUser: true, text: "↳ Steer: \(trimmed)")
        state.setLiveActionSummary("Redirecting…")
        runtime.request("task.steer", params: ["text": trimmed]) { _ in }
    }

    func selectControlMode(_ mode: OverlayControlMode) {
        state.setControlMode(mode)
        persistPreferences()
        selectProfile(mode.profileId)
        setPosture(mode.postureSlug)
    }

    func selectSpeedTier(_ tier: OverlaySpeedTierOption) {
        state.setSpeedTier(tier)
        persistPreferences()
        desktopDriver.visionDetail = tier.visionDetail
        screenStream.updateTargetFps(tier.streamFps)
        runtime.request("overlay.speedTier", params: ["tier": tier.rawValue]) { _ in }
    }

    func executeQuickAction(_ id: String) {
        switch id {
        case "guide_me":
            selectControlMode(.guide)
            submitInstruction("Inspect my active window and use overlay_annotate (circles, arrows, and numbered step badges) to guide me through what is on screen without clicking.")
        case "observe":
            observeScreenNow(syncToRuntime: true)
            state.setActiveTab(.vision)
        case "auto_roll_plan":
            let app = state.latestScene?.appName ?? "Desktop"
            let goal = "Auto-rolling workflow on \(app)"
            runtime.request("phase.plan", params: [
                "goal": goal,
                "autoRollEnabled": true,
                "phases": [
                    ["title": "Observe & Ground", "objective": "Capture live AX tree & visual state on \(app)", "verification": "Snapshot token & target elements grounded", "maxPasses": 2],
                    ["title": "Execute Action", "objective": "Perform background-first desktop actions safely", "verification": "Action confirmed with zero stale-revision errors", "maxPasses": 3],
                    ["title": "Verify & Settle", "objective": "Verify post-action desktop invariants on \(app)", "verification": "verify_state predicates satisfied across 2 stable samples", "maxPasses": 2]
                ]
            ]) { [weak self] res in
                switch res {
                case .success(let payload):
                    self?.state.setActivePhasePlan(OverlayPhasePlanState.parse(from: payload))
                    self?.state.recordAudit(category: "phase", message: "Auto-roll plan created for \(app)")
                case .failure(let err):
                    self?.state.appendTranscript(isUser: false, text: "Could not start Auto-Roll Plan: \(err.localizedDescription)")
                }
            }
        default:
            break
        }
    }

    func executePhaseAction(_ op: String) {
        let method: String
        switch op {
        case "verify": method = "phase.verifyPass"
        case "advance": method = "phase.advance"
        case "retry": method = "phase.retry"
        case "skip": method = "phase.skip"
        case "rollback": method = "phase.rollback"
        case "reset": method = "phase.reset"
        default: method = "phase.status"
        }
        state.recordAudit(category: "phase", message: "Requested \(method)")
        runtime.request(method, params: [:]) { [weak self] res in
            switch res {
            case .success(let payload):
                if op == "reset" {
                    self?.state.setActivePhasePlan(nil)
                } else {
                    self?.state.setActivePhasePlan(OverlayPhasePlanState.parse(from: payload))
                }
            case .failure(let err):
                self?.state.recordAudit(category: "phase", message: "\(method) failed: \(err.localizedDescription)")
            }
        }
    }

    func setHandsFreeMode(_ enabled: Bool) {
        state.setHandsFreeEnabled(enabled)
        voice.handsFreeContinuousMode = enabled
        let profile = enabled ? "hands-free-copilot" : state.controlMode.profileId
        selectProfile(profile)
        if enabled {
            screenStream.start(fps: state.speedTier.streamFps)
            voice.startListening()
        } else {
            voice.stopListening()
        }
        syncOverlayStateToRuntime()
    }

    func engageHumanOverride(reason: String) {
        state.setHumanOverride(active: true, reason: reason)
        state.recordAudit(category: "override", message: "Human Override engaged (\(reason))")
        externalPresenceMonitor.writeHumanOverride(active: true, reason: reason)
        voice.synthesis.stop()
        runtime.request("overlay.humanOverride", params: [
            "active": true,
            "reason": reason,
            "cancelActiveRuns": true
        ]) { _ in }
    }

    func releaseHumanOverride() {
        state.setHumanOverride(active: false, reason: nil)
        externalPresenceMonitor.writeHumanOverride(active: false, reason: nil)
        runtime.request("overlay.humanOverride", params: ["active": false]) { _ in }
    }

    func selectFocusScreenMode(_ mode: OverlayFocusScreenMode) {
        state.setFocusScreenMode(mode)
        persistPreferences()
    }

    func cycleFocusScreenMode() {
        state.cycleFocusScreenMode()
        persistPreferences()
    }

    func setAutoShowOnExternalPresence(_ enabled: Bool) {
        state.setAutoShowOnExternalPresence(enabled)
        persistPreferences()
    }

    func startExternalPresenceMonitoring() {
        externalPresenceMonitor.start()
    }

    func syncPresenceElapsedTimer(active: Bool) {
        if active {
            guard NSClassFromString("XCTestCase") == nil, presenceElapsedTimer == nil else { return }
            presenceElapsedTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
                guard let self, self.state.isAnyAgentControlling || self.state.pendingFieldPrompt != nil else {
                    self?.presenceElapsedTimer?.invalidate()
                    self?.presenceElapsedTimer = nil
                    return
                }
                self.panelWindow.apply(state: self.state)
                self.onOverlayActivationChanged?(self.isOverlayActive)
            }
        } else {
            presenceElapsedTimer?.invalidate()
            presenceElapsedTimer = nil
        }
    }

    /// Processes a live cross-process presence snapshot emitted by `heav3ns-micro mcp` or CLI CUA workers.
    func handleExternalPresenceUpdate(_ snap: ExternalCuaPresenceSnapshot?) {
        state.setExternalPresence(snap)
        guard let snap else {
            lastExternalPresenceSeq = 0
            if autoShownForExternalPresence && !isOverlayActive && !state.isExpanded && !state.humanOverrideActive && state.pendingFieldPrompt == nil {
                autoShownForExternalPresence = false
                panelWindow.hideOverlay()
                reticleWindow.setActiveControlAura(false)
            }
            onOverlayActivationChanged?(isOverlayActive)
            return
        }

        // Auto-surface reassuring Dynamic Island pill + Focus Aura + Human Override listener on external MCP runs
        if snap.active && state.autoShowOnExternalPresence && !panelWindow.panel.isVisible {
            autoShownForExternalPresence = true
            panelWindow.showOverlay()
            panelWindow.apply(state: state)
            humanOverride.start()
            hotkeys.registerDefaults()
        }

        let isNewEvent = snap.seq != lastExternalPresenceSeq
        lastExternalPresenceSeq = snap.seq
        if isNewEvent && snap.active && snap.lastSyntheticActionMs > 0 {
            let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
            if nowMs >= snap.lastSyntheticActionMs && (nowMs - snap.lastSyntheticActionMs) < 650 {
                // Prevent synthetic System Events paste/keystroke from falsely triggering physical keyboard override
                humanOverride.beginSyntheticAction()
                humanOverride.endSyntheticAction(cooldownSeconds: 0.45)
            }
        }
        if isNewEvent && state.reticleEnabled && !state.humanOverrideActive {
            let isClick = ["click", "double_click", "fill"].contains(snap.actionKind)
            if let pt = snap.cgCursorPoint {
                reticleWindow.showAgentCursor(
                    at: pt,
                    label: snap.actionTitle,
                    isClick: isClick,
                    actionKind: snap.actionKind,
                    agentName: snap.agentName,
                    cursorMode: snap.cursorMode,
                    fromCGPoint: snap.cgCursorFromPoint
                )
            } else if snap.active {
                reticleWindow.updateCursorStatus(label: snap.actionTitle, actionKind: snap.actionKind)
            }
            if let rect = snap.cgTargetBounds {
                reticleWindow.highlightTarget(cgRect: rect, label: snap.actionTitle, duration: 1.8)
            }
        }
        onOverlayActivationChanged?(isOverlayActive)
    }

    /// Surfaces or clears a live missing-form-field prompt directly in the floating Dynamic Island pill.
    func handleExternalFieldPromptUpdate(_ prompt: ExternalMissingFieldPrompt?) {
        state.setPendingFieldPrompt(prompt)
        if prompt != nil && !panelWindow.panel.isVisible {
            autoShownForExternalPresence = true
            panelWindow.showOverlay()
        }
        panelWindow.apply(state: state)
        onOverlayActivationChanged?(isOverlayActive)
    }

    func submitExternalFieldPromptReply(requestId: String, value: String) {
        let scope = state.pendingFieldPrompt?.scope ?? "workspace"
        externalPresenceMonitor.writeMissingFieldReply(
            requestId: requestId,
            provided: true,
            skipped: false,
            value: value,
            scope: scope
        )
        state.setPendingFieldPrompt(nil)
        state.recordAudit(category: "vault", message: "Provided missing form field (saved securely)")
    }

    func skipExternalFieldPrompt(requestId: String) {
        let scope = state.pendingFieldPrompt?.scope ?? "workspace"
        externalPresenceMonitor.writeMissingFieldReply(
            requestId: requestId,
            provided: false,
            skipped: true,
            value: "",
            scope: scope
        )
        state.setPendingFieldPrompt(nil)
        state.recordAudit(category: "vault", message: "Skipped missing form field")
    }

    func extendExternalFieldPrompt(requestId: String) {
        externalPresenceMonitor.writeMissingFieldActivity(
            requestId: requestId,
            userTyping: true,
            extendMs: 120_000
        )
        state.recordAudit(category: "vault", message: "Extended answer timer by +2m")
    }

    func notifyExternalFieldPromptTyping(requestId: String) {
        externalPresenceMonitor.writeMissingFieldActivity(
            requestId: requestId,
            userTyping: true,
            extendMs: 0
        )
    }

    func toggleHumanOverride() {
        if state.humanOverrideActive {
            releaseHumanOverride()
        } else {
            engageHumanOverride(reason: "manual_pause")
        }
    }

    func emergencyStop(reason: String) {
        voice.synthesis.stop()
        state.setPendingApproval(nil)
        syncOverlayStateToRuntime()
        engageHumanOverride(reason: reason)
        runtime.request("task.cancelAll") { _ in }
    }

    func resolveApproval(allow: Bool) {
        guard let pending = state.pendingApproval else { return }
        state.setPendingApproval(nil)
        syncOverlayStateToRuntime()
        runtime.request("approval.resolve", params: [
            "id": pending.id,
            "decision": allow ? "allow_once" : "deny"
        ]) { _ in }
    }

    func observeScreenNow(syncToRuntime: Bool) {
        observationInFlightLock.lock()
        if isObservationInFlight {
            observationInFlightLock.unlock()
            return
        }
        isObservationInFlight = true
        observationInFlightLock.unlock()

        observationQueue.async { [weak self] in
            guard let self else { return }
            defer {
                self.observationInFlightLock.lock()
                self.isObservationInFlight = false
                self.observationInFlightLock.unlock()
            }
            let scene = self.observer.observeActiveScene()
            let stamp = self.desktopDriver.snapshotLedger.record(scene: scene, sinceLatest: false)
            DispatchQueue.main.async {
                self.state.setObservedScene(scene)
                self.state.setSnapshotTelemetry(snapshotId: stamp.snapshotId, revision: stamp.uiTreeRevision)
                // Zero-Trust Privacy Guard: stop active local recording when a shielded vault enters focus.
                if scene.appName.contains("[Privacy Shielded]") {
                    if self.state.isRecordingScreen {
                        self.toggleFfmpegRecording(start: false)
                    }
                }
                if syncToRuntime && self.runtime.isReady {
                    self.runtime.request("desktop.syncObservation", params: scene.toDictionary()) { _ in }
                }
            }
        }
    }

    func undoLastAction() {
        runtime.request("turn.undo") { [weak self] res in
            if case .success = res {
                self?.state.appendTranscript(isUser: false, text: "Reverted the last action.")
            }
        }
    }

    func refreshPermissions() {
        state.setPermissions(permissions.snapshot())
    }

    func requestAndGuidePermission(_ kind: String) {
        permissions.requestAndOpen(kind: kind) { [weak self] snap in
            self?.state.setPermissions(snap)
        }
        state.recordAudit(category: "permissions", message: "Guided macOS permission opt-in requested (\(kind))")
    }

    func refreshStorageStatus() {
        runtime.request("storage.status") { [weak self] res in
            if case .success(let payload) = res {
                self?.state.setStorageStatus(from: payload)
            }
        }
    }

    func runStorageAction(_ op: String) {
        let method = op == "prune" ? "storage.prune" : (op == "doctor" ? "storage.doctor" : "storage.compact")
        runtime.request(method) { [weak self] res in
            if case .success(let payload) = res {
                self?.state.setStorageStatus(from: payload)
                self?.state.recordAudit(category: "storage", message: "\(method) completed")
            }
        }
    }

    func setPosture(_ slug: String) {
        state.setPosture(slug)
        runtime.request("posture.set", params: ["posture": slug]) { _ in }
    }

    func selectProfile(_ profileId: String) {
        state.setProfile(profileId)
        runtime.request("profile.set", params: ["id": profileId]) { [weak self] res in
            if case .success(let payload) = res, let posture = payload["posture"] as? String {
                self?.state.setPosture(posture)
            }
        }
    }

    func selectModel(provider: String, model: String) {
        runtime.request("models.select", params: [
            "provider": provider,
            "model": model,
            "reasoningEffort": state.reasoningEffort
        ]) { [weak self] res in
            if case .success(let payload) = res {
                self?.applyModelsCatalogPayload(payload)
                self?.refreshProviderKeyStatus(provider: provider)
            }
        }
    }

    func selectReasoningEffort(_ effort: String) {
        state.setReasoningEffort(effort)
        runtime.request("models.select", params: [
            "provider": state.activeProvider,
            "model": state.activeModel,
            "reasoningEffort": effort
        ]) { [weak self] res in
            if case .success(let payload) = res {
                self?.applyModelsCatalogPayload(payload)
            }
        }
    }

    func loadModelsCatalog() {
        runtime.request("models.list") { [weak self] res in
            if case .success(let payload) = res {
                self?.applyModelsCatalogPayload(payload)
            }
        }
    }

    func applyModelsCatalogPayload(_ payload: [String: Any]) {
        let activeProv = payload["provider"] as? String ?? state.activeProvider
        let activeMod = payload["model"] as? String ?? state.activeModel
        let activeEffort = payload["reasoningEffort"] as? String
        var options = [OverlayModelOption]()
        if let providers = payload["providers"] as? [[String: Any]] {
            for p in providers {
                let pid = p["id"] as? String ?? ""
                guard !pid.isEmpty, WorkspaceModelSelection.providers.contains(pid) else { continue }
                let plabel = p["label"] as? String ?? WorkspaceModelSelection.displayName(for: pid)
                let models = p["models"] as? [String] ?? []
                let configured = (p["configured"] as? Bool) ?? (WorkspaceModelSelection.defaultAuthKind(for: pid) == .local)
                let category = (p["category"] as? String) ?? "gateway"
                for m in models.prefix(8) {
                    options.append(OverlayModelOption(provider: pid, providerLabel: plabel, model: m, configured: configured, category: category))
                }
            }
        }
        state.setModelCatalog(provider: activeProv, model: activeMod, options: options, reasoning: activeEffort)
    }

    /// Builds the authoritative `overlay.state` RPC payload including live `HS-27` `overlayBounds`
    /// and `approvalModalOpen` (exposed for unit verification of cross-boundary parity).
    func buildOverlayStateParams() -> [String: Any] {
        var params: [String: Any] = [
            "mode": state.pendingApproval != nil
                ? "awaiting_approval"
                : (state.humanOverrideActive
                    ? "human_override_paused"
                    : (state.isExpanded ? "command_hud" : (state.handsFreeEnabled ? "hands_free_voice" : "ambient_pill"))),
            "handsFreeActive": state.handsFreeEnabled,
            "ttsEnabled": state.ttsEnabled,
            "sensitiveSurfaceGuard": state.sensitiveSurfaceGuardEnabled,
            "reticleEnabled": state.reticleEnabled,
            "approvalModalOpen": state.pendingApproval != nil,
            "deliveryMode": state.deliveryMode.rawValue,
            "cursorMotionStyle": state.cursorMotionStyle.rawValue
        ]
        if let bounds = state.overlayCGBounds ?? panelWindow.currentCGOverlayBounds() {
            params["overlayBounds"] = [
                Double(bounds.origin.x),
                Double(bounds.origin.y),
                Double(bounds.size.width),
                Double(bounds.size.height)
            ]
        } else {
            params["overlayBounds"] = NSNull()
        }
        return params
    }

    func syncOverlayStateToRuntime() {
        guard runtime.isReady else { return }
        runtime.request("overlay.state", params: buildOverlayStateParams()) { _ in }
    }

    func executeLocalVoiceCommand(_ cmd: LocalVoiceCommand) {
        switch cmd {
        case .emergencyStop:
            emergencyStop(reason: "voice_emergency_stop")
        case .humanTakeOver:
            engageHumanOverride(reason: "voice_take_over")
        case .resumeAgent:
            releaseHumanOverride()
        case .approvePending:
            resolveApproval(allow: true)
        case .denyPending:
            resolveApproval(allow: false)
        case .undoLast:
            undoLastAction()
        case .expandOverlay:
            state.setExpanded(true)
        case .collapseOverlay:
            state.setExpanded(false)
        case .verifyPhase:
            executePhaseAction("verify")
        }
        voice.speakResponse(cmd.spokenAcknowledgement, rearmAfterwards: cmd != .emergencyStop)
    }

    func handleRuntimeEvent(_ event: [String: Any]) {
        let type = event["type"] as? String ?? ""
        let payload = event["payload"] as? [String: Any] ?? [:]

        switch type {
        case "run.state":
            let st = payload["state"] as? String ?? ""
            if st == "running" || st == "queued" {
                state.clearTransientFailureAlerts()
                state.setAgentRunning(true, summary: "Operating…")
            } else if st == "awaiting_approval", let ap = payload["approval"] as? [String: Any] {
                state.setAgentRunning(false)
                let id = ap["id"] as? String ?? (payload["id"] as? String ?? UUID().uuidString)
                let tool = ap["tool"] as? String ?? "computer_use"
                let reason = ap["reason"] as? String ?? "Action requires your confirmation."
                state.setPendingApproval(OverlayPendingApproval(id: id, tool: tool, reason: reason, ruleKey: ""))
                syncOverlayStateToRuntime()
            } else {
                state.setAgentRunning(false)
                let failureObj = payload["failure"] as? [String: Any]
                if let output = payload["output"] as? String ?? payload["response"] as? String, !output.isEmpty {
                    state.appendTranscript(isUser: false, text: output)
                    voice.speakResponse(output)
                } else if st == "failed" || st == "timed_out" || (payload["error"] as? String)?.isEmpty == false {
                    let rawErr = (payload["error"] as? String) ?? "Run \(st) without details."
                    let clean = RuntimeClient.redactSensitiveText(rawErr)
                    let promptText = (payload["text"] as? String) ?? state.lastSubmittedPrompt
                    let alert = OverlayRuntimeAlert.classifyFailure(
                        failureObj: failureObj,
                        rawError: clean,
                        activeProvider: state.activeProvider,
                        activeModel: state.activeModel,
                        availableModels: state.availableModels,
                        failedPrompt: promptText
                    )
                    state.setRuntimeAlert(alert)
                    state.appendTranscript(isUser: false, text: "\(alert.title): \(clean)")
                    state.recordAudit(category: "error", message: "\(alert.title): \(clean)")
                    voice.speakResponse("\(alert.title). \(alert.remediation)")
                }
                if autoCollapsedForActiveRun {
                    autoCollapsedForActiveRun = false
                    if !state.humanOverrideActive && !state.isExpanded {
                        state.setExpanded(true)
                    }
                }
                refreshCuaContext()
            }
        case "runtime.error":
            let rawErr = (payload["message"] as? String) ?? (payload["error"] as? String) ?? "Runtime reported an error."
            let clean = RuntimeClient.redactSensitiveText(rawErr)
            state.setAgentRunning(false)
            state.setRuntimeAlert(OverlayRuntimeAlert.classifyFailure(
                failureObj: payload["failure"] as? [String: Any],
                rawError: clean,
                activeProvider: state.activeProvider,
                activeModel: state.activeModel,
                availableModels: state.availableModels,
                failedPrompt: state.lastSubmittedPrompt
            ))
            state.appendTranscript(isUser: false, text: clean)
            state.recordAudit(category: "error", message: clean)
        case "models.changed":
            applyModelsCatalogPayload(payload)
        case "activity":
            let summary = (payload["summary"] as? String) ?? (payload["title"] as? String) ?? (payload["message"] as? String)
            if let summary, !summary.isEmpty {
                state.setLiveActionSummary(summary)
            }
        case "approval.requested":
            let id = payload["id"] as? String ?? UUID().uuidString
            let tool = payload["tool"] as? String ?? "computer_use"
            let reason = payload["reason"] as? String ?? "Action requires your confirmation."
            let ruleKey = payload["ruleKey"] as? String ?? ""
            state.setPendingApproval(OverlayPendingApproval(id: id, tool: tool, reason: reason, ruleKey: ruleKey))
            syncOverlayStateToRuntime()
            voice.speakResponse("Approval needed. \(reason). Say approve or deny.", rearmAfterwards: true)
        case "approval.resolved":
            state.setPendingApproval(nil)
            syncOverlayStateToRuntime()
        case "phase.updated":
            if payload["action"] as? String == "reset" {
                state.setActivePhasePlan(nil)
            } else if let parsed = OverlayPhasePlanState.parse(from: payload) {
                state.setActivePhasePlan(parsed)
            }
        case "media.recordingChanged":
            let rec = payload["recording"] as? [String: Any]
            let active = (rec?["status"] as? String) == "recording"
            state.setRecordingScreen(active, sessionId: rec?["sessionId"] as? String)
        case "cua.reconciled", "cua.finalized":
            let formatted = OverlayStateStore.formatCuaSessionSummary(from: payload)
            state.setCuaSessionSummary(formatted)
        default:
            break
        }
    }
}
