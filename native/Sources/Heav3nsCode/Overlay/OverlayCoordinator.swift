// [LAYER: UI]
import AppKit
import Foundation

/// Top-level coordinator wiring the Rust `heav3ns-over` runtime, native macOS Accessibility/CGEvent driver,
/// Human Override physical input monitor, Global Hotkeys, Hands-Free Voice controller, Floating Overlay HUD,
/// and Full-Screen Visual Reticle layer.
final class OverlayCoordinator {
    let state = OverlayStateStore()
    var runtime: RuntimeClient
    let standaloneBinaryOverride: URL?
    var runtimeObserverToken: UUID?
    var xaiAccountsObserver: NSObjectProtocol?
    var lastXaiUsageFetchAt: Date?
    var runtimeStartupTimer: Timer?
    var runtimeStartupStartedAt: Date?
    var onRequestRuntimeRestart: (() -> Void)?
    let permissions = MacOSPermissionsManager()
    let preferences: OverlayPreferencesStore
    let privacyShield: PrivacyShieldStore
    let observer: MacOSAccessibilityObserver
    let screenStream: LiveScreenStreamEngine
    let desktopDriver: MacOSDesktopDriver
    let humanOverride = HumanOverrideMonitor()
    let hotkeys = GlobalHotkeyManager()
    let voice = HandsFreeVoiceController()
    let panelWindow = OverlayPanelWindow()
    let reticleWindow = OverlayReticleWindow()
    let externalPresenceMonitor = ExternalCuaPresenceMonitor()

    private var observationTimer: Timer?
    var presenceElapsedTimer: Timer?
    var lastExternalPresenceSeq: UInt64 = 0
    var localCursorWaypoints: [ExternalCuaCursorWaypoint] = []
    var localCursorSeq: UInt64 = 0
    var autoCollapsedForActiveRun = false
    var autoShownForExternalPresence = false
    let ownsRuntime: Bool
    private(set) var isOverlayActive = false
    var onOverlayActivationChanged: ((Bool) -> Void)?
    let driverQueue = DispatchQueue(label: "io.heav3ns.over.desktop.driver", qos: .userInteractive)
    let observationQueue = DispatchQueue(label: "io.heav3ns.over.desktop.observe", qos: .utility)
    let observationInFlightLock = NSLock()
    var isObservationInFlight = false

    init(
        sharedRuntime: RuntimeClient? = nil,
        binaryOverride: URL? = nil,
        preferences: OverlayPreferencesStore = OverlayPreferencesStore()
    ) {
        self.preferences = preferences
        self.standaloneBinaryOverride = binaryOverride
        let saved = preferences.load()
        privacyShield = PrivacyShieldStore(initialApps: saved.shieldedApps)
        privacyShield.setEnabled(saved.privacyShieldEnabled)
        if let sharedRuntime {
            self.runtime = sharedRuntime
            self.ownsRuntime = false
        } else {
            self.runtime = RuntimeClient(binaryOverride: binaryOverride)
            self.ownsRuntime = true
        }
        observer = MacOSAccessibilityObserver(privacyShield: privacyShield)
        screenStream = LiveScreenStreamEngine(privacyShield: privacyShield)
        desktopDriver = MacOSDesktopDriver(observer: observer, permissions: permissions)
        desktopDriver.screenStream = screenStream
        desktopDriver.visionDetail = saved.visionDetail
        applyLoadedPreferences(saved)
        wireAllSubsystems()
    }

    private func applyLoadedPreferences(_ p: OverlayPersistedPreferences) {
        if let edge = OverlayAnchorEdge(rawValue: p.anchorEdgeRaw) { state.setAnchorEdge(edge) }
        if let mode = OverlayControlMode(rawValue: p.controlModeRaw) { state.setControlMode(mode) }
        if let tier = OverlaySpeedTierOption(rawValue: p.speedTierRaw) { state.setSpeedTier(tier) }
        state.setVisionDetail(p.visionDetail)
        state.setTts(enabled: p.ttsEnabled)
        voice.readAloudEnabled = p.ttsEnabled
        state.setReticleEnabled(p.reticleEnabled)
        state.setAutoHumanOverrideEnabled(p.autoHumanOverrideEnabled)
        state.setSensitiveSurfaceGuardEnabled(p.sensitiveSurfaceGuardEnabled)
        state.setPrivacyShield(enabled: p.privacyShieldEnabled, apps: p.shieldedApps)
        let dm = CuaDeliveryMode.parse(p.deliveryModeRaw)
        state.setDeliveryMode(dm)
        desktopDriver.defaultDeliveryMode = dm
        let style = CuaMotionStyle.parse(p.cursorMotionStyleRaw)
        state.setCursorMotionStyle(style)
        reticleWindow.cursorMotionStyle = style
        state.setFocusScreenMode(OverlayFocusScreenMode.parse(p.focusScreenModeRaw))
        state.setAutoShowOnExternalPresence(p.autoShowOnExternalPresence)
    }

    func persistPreferences() {
        preferences.save(OverlayPersistedPreferences(
            anchorEdgeRaw: state.anchorEdge.rawValue,
            controlModeRaw: state.controlMode.rawValue,
            speedTierRaw: state.speedTier.rawValue,
            visionDetail: state.visionDetail,
            ttsEnabled: state.ttsEnabled,
            reticleEnabled: state.reticleEnabled,
            autoHumanOverrideEnabled: state.autoHumanOverrideEnabled,
            sensitiveSurfaceGuardEnabled: state.sensitiveSurfaceGuardEnabled,
            privacyShieldEnabled: state.privacyShieldEnabled,
            shieldedApps: state.shieldedApps,
            deliveryModeRaw: state.deliveryMode.rawValue,
            cursorMotionStyleRaw: state.cursorMotionStyle.rawValue,
            focusScreenModeRaw: state.focusScreenMode.rawValue,
            autoShowOnExternalPresence: state.autoShowOnExternalPresence
        ))
    }

    deinit { dispose() }

    /// Activates the nested floating Window Overlay HUD, Reticle, Hotkeys, and Desktop Bridge on demand.
    func activateOverlay(showPanel: Bool = true) {
        isOverlayActive = true
        refreshPermissions()
        observeScreenNow(syncToRuntime: runtime.isReady)
        if showPanel {
            panelWindow.showOverlay()
            panelWindow.apply(state: state)
        }
        humanOverride.start()
        hotkeys.registerDefaults()
        if ownsRuntime && !runtime.isReady {
            state.setConnection(status: "Starting runtime…", connected: false)
            startRuntimeStartupWatchdog()
            runtime.start()
        } else {
            syncRuntimeStateOnActivation()
        }
        if observationTimer == nil {
            observationTimer = Timer.scheduledTimer(withTimeInterval: 2.5, repeats: true) { [weak self] _ in
                guard let self, self.isOverlayActive else { return }
                self.refreshPermissions()
                if !self.state.isAgentRunning {
                    self.observeScreenNow(syncToRuntime: self.runtime.isReady)
                }
            }
        }
        onOverlayActivationChanged?(true)
    }

    /// Deactivates the floating Window Overlay HUD & Hands-Free Voice cleanly without stopping the shared Studio runtime.
    func deactivateOverlay() {
        isOverlayActive = false
        observationTimer?.invalidate()
        observationTimer = nil
        if state.voiceState != .idle { voice.stopListening() }
        panelWindow.hideOverlay()
        state.setOverlayCGBounds(nil)
        reticleWindow.setActiveControlAura(false)
        reticleWindow.setSomElements([], visible: false)
        if runtime.isReady {
            runtime.request("overlay.detachHost", params: ["reason": "user_deactivated_overlay"]) { _ in }
        }
        onOverlayActivationChanged?(false)
    }

    func setWindowOverlayVisible(_ visible: Bool) {
        if visible {
            if !isOverlayActive { activateOverlay(showPanel: true) }
            else { panelWindow.showOverlay(); panelWindow.apply(state: state) }
        } else {
            panelWindow.hideOverlay()
        }
    }

    func setHandsFreeActive(_ active: Bool) {
        if active && !isOverlayActive { activateOverlay(showPanel: true) }
        if active && state.voiceState == .idle {
            voice.toggleListening()
        } else if !active && state.voiceState != .idle {
            voice.stopListening()
        }
    }

    func attachOverlayHostToRuntime() {
        guard runtime.isReady else { return }
        runtime.request("overlay.attachHost", params: ["profile": "computer-use-operator"]) { [weak self] res in
            guard let self else { return }
            switch res {
            case .success:
                self.syncOverlayStateToRuntime()
                self.observeScreenNow(syncToRuntime: true)
            case .failure(let err):
                let clean = RuntimeClient.redactSensitiveText(err.localizedDescription)
                self.state.recordAudit(category: "overlay", message: "Desktop host attach warning: \(clean)")
                self.state.setRuntimeAlert(OverlayRuntimeAlert(
                    kind: .authRequired,
                    severity: .warning,
                    title: "Desktop Control Not Attached",
                    detail: clean,
                    remediation: "Check Workspace plan/entitlements or reopen Settings to verify Overlay status.",
                    providerId: nil,
                    providerLabel: nil,
                    modelId: nil,
                    recommendedFallbackProvider: nil,
                    recommendedFallbackLabel: nil,
                    recommendedFallbackModel: nil,
                    failedPrompt: nil,
                    canRetry: false
                ))
            }
        }
    }

    func start() {
        activateOverlay(showPanel: true)
    }

    private func wireAllSubsystems() {
        state.onChanged = { [weak self] in
            guard let self else { return }
            self.panelWindow.apply(state: self.state)
            let controlling = self.state.isAnyAgentControlling
            let awaitingInput = self.state.isAwaitingUserFieldInput
            // Never let typing inside our own missing-field prompt trip physical Human Override!
            self.humanOverride.isAgentActivelyOperating = controlling && !awaitingInput
            self.humanOverride.isEnabled = self.state.autoHumanOverrideEnabled
            self.reticleWindow.setFocusScreen(
                targetWindowCGRect: self.state.externalPresence?.cgWindowBounds,
                agentName: self.state.activeAgentDisplayName,
                targetApp: self.state.activeTargetAppName,
                mode: self.state.focusScreenMode,
                humanOverridePaused: self.state.humanOverrideActive
            )
            let localScene = self.state.latestScene
            let (localFocus, localTrap) = Self.extractLocalFocusAndTrap(from: localScene)
            let ext = self.state.externalPresence
            let waypoints = (ext?.cursorWaypoints.isEmpty == false)
                ? (ext?.cursorWaypoints ?? [])
                : self.localCursorWaypoints
            self.reticleWindow.setSessionFocusAndCursorTelemetry(
                focusTrap: ext?.focusTrap ?? localTrap,
                activeFocus: ext?.activeFocus ?? localFocus,
                waypoints: waypoints,
                cursorMode: ext?.cursorMode ?? (self.state.isAgentRunning ? "acting" : ""),
                fromCGPoint: ext?.cgCursorFromPoint
            )
            self.reticleWindow.setActiveControlAura(self.state.reticleEnabled && (controlling || awaitingInput))
            if let scene = self.state.latestScene {
                self.reticleWindow.setSomElements(scene.elements, visible: self.state.showSomBadges)
            }
            self.syncPresenceElapsedTimer(active: controlling || self.state.pendingFieldPrompt != nil)
        }

        externalPresenceMonitor.onPresenceChanged = { [weak self] snap in
            self?.handleExternalPresenceUpdate(snap)
        }
        externalPresenceMonitor.onMissingFieldPromptChanged = { [weak self] prompt in
            self?.handleExternalFieldPromptUpdate(prompt)
        }

        // Runtime <-> Native Desktop Bridge (multicast-safe so SharedStudioRuntime is never clobbered)
        wireRuntimeObservers()
        if runtime.isReady {
            syncRuntimeStateOnActivation()
        }

        runtime.onDesktopExec = { [weak self] req, reply in
            guard let self else { reply(["ok": false, "error": "Coordinator unavailable"]); return }
            if self.state.humanOverrideActive {
                reply(["ok": false, "error": "human_has_control: Human Override is active."])
                return
            }
            let rawAction = (req["action"] as? String ?? "observe").lowercased()
            let actionName = rawAction == "type_blind_secret"
                ? "blind keychain fill (redacted)"
                : rawAction.replacingOccurrences(of: "_", with: " ")
            let mutatesDesktop = [
                "focus_app", "focus_window", "click", "double_click", "triple_click",
                "right_click", "middle_click", "mouse_down", "mouse_up",
                "move", "hover", "type", "set_value", "fill", "type_blind_secret",
                "attach_staged_document", "key", "keypress", "hotkey",
                "paste", "paste_text", "clipboard_paste", "scroll", "drag",
                "window_minimize", "window_maximize", "window_restore",
                "window_move", "window_resize", "window_close", "invoke_menu",
                "execute_batch"
            ].contains(rawAction)
            let collapseSemaphore = DispatchSemaphore(value: 0)
            var didCollapseForAction = false
            DispatchQueue.main.async {
                self.state.setLiveActionSummary("Desktop · \(actionName.capitalized)")
                self.state.recordAudit(category: "desktop", message: actionName)
                if mutatesDesktop && self.state.isExpanded {
                    didCollapseForAction = true
                    self.autoCollapsedForActiveRun = true
                    self.state.setExpanded(false)
                }
                collapseSemaphore.signal()
            }
            self.driverQueue.async {
                _ = collapseSemaphore.wait(timeout: .now() + 0.25)
                if didCollapseForAction {
                    // Let the 160ms collapse morph finish so the HUD never intercepts the agent's own clicks.
                    usleep(180_000)
                }
                if mutatesDesktop {
                    self.humanOverride.beginSyntheticAction()
                }
                defer {
                    if mutatesDesktop {
                        self.humanOverride.endSyntheticAction(cooldownSeconds: 0.28)
                    }
                }
                let result = self.desktopDriver.execute(request: req)
                reply(result)
            }
        }

        desktopDriver.onTargetHighlight = { [weak self] rect, label in
            DispatchQueue.main.async {
                guard let self, self.state.reticleEnabled else { return }
                self.reticleWindow.highlightTarget(cgRect: rect, label: label)
            }
        }

        desktopDriver.shouldAbortBatch = { [weak self] in
            self?.state.humanOverrideActive == true
        }
        desktopDriver.activeOverlayCGBounds = { [weak self] in
            self?.state.overlayCGBounds
        }
        desktopDriver.isApprovalModalOpen = { [weak self] in
            self?.state.pendingApproval != nil
        }

        desktopDriver.onScreenshotCaptured = { [weak self] image in
            self?.state.setLatestScreenshot(image)
        }

        desktopDriver.onAgentCursorMove = { [weak self] pt, label, isClick in
            DispatchQueue.main.async {
                guard let self, self.state.reticleEnabled else { return }
                self.localCursorSeq &+= 1
                self.localCursorWaypoints.append(ExternalCuaCursorWaypoint(
                    seq: self.localCursorSeq,
                    point: [Double(pt.x), Double(pt.y)],
                    kind: isClick ? "click" : "hover",
                    label: String((label ?? "").prefix(42)),
                    atMs: ExternalCuaPresenceMonitor.currentEpochMs()
                ))
                if self.localCursorWaypoints.count > 8 {
                    self.localCursorWaypoints.removeFirst(self.localCursorWaypoints.count - 8)
                }
                self.reticleWindow.showAgentCursor(
                    at: pt,
                    label: label,
                    isClick: isClick,
                    actionKind: isClick ? "click" : "hover",
                    cursorMode: isClick ? "clicking" : "hovering"
                )
            }
        }

        desktopDriver.onAnnotationsCommand = { [weak self] action, items in
            guard let self else { return }
            if action == "clear" {
                self.reticleWindow.clearAnnotations()
            } else {
                self.reticleWindow.showAnnotations(items, append: true)
            }
        }

        screenStream.onFrameUpdated = { [weak self] frame in
            if let img = frame.previewImage {
                self?.state.setLatestScreenshot(img)
            }
        }

        screenStream.onStreamStateChanged = { [weak self] active, fps in
            self?.state.setLiveScreenStreaming(active, fps: fps)
        }

        desktopDriver.onSceneObserved = { [weak self] scene in
            DispatchQueue.main.async {
                guard let self else { return }
                self.state.setObservedScene(scene)
                if let rev = self.desktopDriver.snapshotLedger.currentRevision(pid: scene.pid, windowId: scene.windowId) {
                    self.state.setSnapshotTelemetry(snapshotId: self.state.latestSnapshotId, revision: rev)
                }
            }
        }

        // Physical Human Override Monitor
        humanOverride.onHumanOverrideTriggered = { [weak self] reason in
            self?.engageHumanOverride(reason: reason)
        }

        // Global Hotkeys
        hotkeys.onHotkeyPressed = { [weak self] kind in
            guard let self else { return }
            switch kind {
            case .toggleOverlayHUD:
                self.state.toggleExpanded()
            case .toggleHandsFreeVoice:
                self.voice.toggleListening()
            case .emergencyPanicStop:
                self.emergencyStop(reason: "global_hotkey_panic_stop")
            }
        }

        // Hands-Free Voice Controller
        voice.onVoiceStateChanged = { [weak self] vState in
            self?.state.setVoiceState(vState)
        }
        voice.onPartialTranscript = { [weak self] partial in
            self?.state.setPartialTranscript(partial)
        }
        voice.onAudioLevel = { [weak self] level in
            self?.state.setAudioLevel(level)
        }
        voice.onLocalCommand = { [weak self] cmd in
            self?.executeLocalVoiceCommand(cmd)
        }
        voice.onSpokenInstructionCommitted = { [weak self] text in
            guard let self else { return }
            if self.state.isAgentRunning {
                self.steerActiveRun(text)
            } else {
                self.submitInstruction(text)
            }
        }

        // Pill UI callbacks
        panelWindow.pillView.onToggleExpand = { [weak self] in self?.state.toggleExpanded() }
        panelWindow.pillView.onToggleMic = { [weak self] in self?.voice.toggleListening() }
        panelWindow.pillView.onTogglePause = { [weak self] in self?.toggleHumanOverride() }
        panelWindow.pillView.onCycleFocusMode = { [weak self] in self?.cycleFocusScreenMode() }
        panelWindow.pillView.onEmergencyStop = { [weak self] in self?.emergencyStop(reason: "pill_stop_button") }
        panelWindow.pillView.onHideOverlay = { [weak self] in self?.setWindowOverlayVisible(false) }
        panelWindow.pillView.onApprovePending = { [weak self] in self?.resolveApproval(allow: true) }
        panelWindow.pillView.onDenyPending = { [weak self] in self?.resolveApproval(allow: false) }
        panelWindow.pillView.onSubmitFieldPrompt = { [weak self] reqId, value in
            self?.submitExternalFieldPromptReply(requestId: reqId, value: value)
        }
        panelWindow.pillView.onSkipFieldPrompt = { [weak self] reqId in
            self?.skipExternalFieldPrompt(requestId: reqId)
        }
        panelWindow.pillView.onExtendFieldPrompt = { [weak self] reqId in
            self?.extendExternalFieldPrompt(requestId: reqId)
        }
        panelWindow.pillView.onFieldPromptTyping = { [weak self] reqId in
            self?.notifyExternalFieldPromptTyping(requestId: reqId)
        }

        panelWindow.onCollapseRequested = { [weak self] in
            guard let self, !self.state.isPinnedOpen, self.state.pendingApproval == nil else { return }
            self.state.setExpanded(false)
        }
        panelWindow.onExplicitCollapse = { [weak self] in
            self?.autoCollapsedForActiveRun = false
            self?.state.setExpanded(false)
        }
        panelWindow.onShortcutTab = { [weak self] tab in self?.state.setActiveTab(tab) }
        panelWindow.onShortcutStop = { [weak self] in self?.emergencyStop(reason: "cmd_period_shortcut") }
        panelWindow.onShortcutObserve = { [weak self] in
            self?.observeScreenNow(syncToRuntime: true)
            self?.state.setActiveTab(.vision)
        }
        panelWindow.onShortcutCycleMode = { [weak self] in
            guard let self else { return }
            let nextRaw = (self.state.controlMode.rawValue + 1) % OverlayControlMode.allCases.count
            if let next = OverlayControlMode(rawValue: nextRaw) {
                self.selectControlMode(next)
            }
        }
        panelWindow.onShortcutApprove = { [weak self] in
            guard let self, self.state.pendingApproval != nil else { return }
            self.resolveApproval(allow: true)
        }
        panelWindow.onShortcutDeny = { [weak self] in
            guard let self, self.state.pendingApproval != nil else { return }
            self.resolveApproval(allow: false)
        }
        panelWindow.onOverlayBoundsChanged = { [weak self] cgBounds in
            guard let self else { return }
            self.state.setOverlayCGBounds(cgBounds)
            self.externalPresenceMonitor.writeOverlayBounds(cgBounds)
            self.syncOverlayStateToRuntime()
        }

        // Expanded HUD callbacks
        let hud = panelWindow.hudView
        hud.onCollapse = { [weak self] in
            self?.autoCollapsedForActiveRun = false
            self?.state.setExpanded(false)
        }
        hud.onTogglePin = { [weak self] in
            guard let self else { return }
            self.state.setPinnedOpen(!self.state.isPinnedOpen)
        }
        hud.onSelectTab = { [weak self] tab in self?.state.setActiveTab(tab) }
        hud.onSubmitInstruction = { [weak self] text in self?.submitInstruction(text) }
        hud.onSteerActiveRun = { [weak self] text in self?.steerActiveRun(text) }
        hud.onToggleMic = { [weak self] in self?.voice.toggleListening() }
        hud.onToggleHandsFree = { [weak self] enabled in self?.setHandsFreeMode(enabled) }
        hud.onToggleHumanOverride = { [weak self] in self?.toggleHumanOverride() }
        hud.onEmergencyStop = { [weak self] in self?.emergencyStop(reason: "hud_stop_button") }
        hud.onApprove = { [weak self] allow in self?.resolveApproval(allow: allow) }
        hud.onSelectControlMode = { [weak self] mode in self?.selectControlMode(mode) }
        hud.onSelectSpeedTier = { [weak self] tier in self?.selectSpeedTier(tier) }
        hud.onToggleLiveStream = { [weak self] enabled in
            guard let self else { return }
            if enabled { self.screenStream.start(fps: self.state.speedTier.streamFps) }
            else { self.screenStream.stop() }
        }
        hud.onToggleRecording = { [weak self] start in
            self?.toggleFfmpegRecording(start: start)
        }
        hud.onFfmpegScreenshot = { [weak self] in
            self?.captureFfmpegScreenshot()
        }
        hud.onClearAnnotations = { [weak self] in self?.reticleWindow.clearAnnotations() }
        hud.onSelectPosture = { [weak self] slug in self?.setPosture(slug) }
        hud.onObserveNow = { [weak self] in self?.observeScreenNow(syncToRuntime: true) }
        hud.onToggleSomBadges = { [weak self] show in self?.state.setShowSomBadges(show) }
        hud.onUndoLast = { [weak self] in self?.undoLastAction() }
        hud.onOpenPermissionSettings = { [weak self] kind in
            self?.requestAndGuidePermission(kind)
        }
        hud.onRefreshPermissions = { [weak self] in self?.refreshPermissions() }
        hud.onToggleAutoOverride = { [weak self] on in
            self?.state.setAutoHumanOverrideEnabled(on)
            self?.persistPreferences()
        }
        hud.onToggleSensitiveGuard = { [weak self] on in
            self?.state.setSensitiveSurfaceGuardEnabled(on)
            self?.persistPreferences()
            self?.syncOverlayStateToRuntime()
        }
        hud.onToggleReticle = { [weak self] on in
            self?.state.setReticleEnabled(on)
            self?.persistPreferences()
            self?.syncOverlayStateToRuntime()
        }
        hud.onTogglePrivacyShield = { [weak self] on in
            guard let self else { return }
            self.privacyShield.setEnabled(on)
            self.state.setPrivacyShield(enabled: on, apps: self.privacyShield.shieldedApps())
            self.state.recordAudit(category: "shield", message: on ? "Privacy Shield enabled" : "Privacy Shield paused")
            self.persistPreferences()
            if self.screenStream.isStreaming {
                self.screenStream.stop()
                self.screenStream.start(fps: self.state.speedTier.streamFps)
            }
        }
        hud.onShieldFrontApp = { [weak self] in
            guard let self, let app = self.state.latestScene?.appName, !app.isEmpty, app != "Desktop", !app.contains("[Privacy Shielded]") else { return }
            self.privacyShield.addShieldedApp(app)
            self.state.setPrivacyShield(enabled: self.privacyShield.isEnabled, apps: self.privacyShield.shieldedApps())
            self.state.recordAudit(category: "shield", message: "Shielded app '\(app)' from ScreenCaptureKit & AX")
            self.persistPreferences()
            if self.screenStream.isStreaming {
                self.screenStream.stop()
                self.screenStream.start(fps: self.state.speedTier.streamFps)
            }
            self.observeScreenNow(syncToRuntime: true)
        }
        hud.onRemoveShieldedApp = { [weak self] appName in
            guard let self, !appName.isEmpty else { return }
            self.privacyShield.removeShieldedApp(appName)
            self.state.setPrivacyShield(enabled: self.privacyShield.isEnabled, apps: self.privacyShield.shieldedApps())
            self.state.recordAudit(category: "shield", message: "Removed '\(appName)' from Privacy Shield")
            self.persistPreferences()
            if self.screenStream.isStreaming {
                self.screenStream.stop()
                self.screenStream.start(fps: self.state.speedTier.streamFps)
            }
        }
        hud.onHighlightVisionElement = { [weak self] element in
            guard let self else { return }
            self.reticleWindow.highlightTarget(
                cgRect: element.bounds,
                label: "#\(element.somId) \(element.label.isEmpty ? element.id : element.label)",
                duration: 2.2
            )
            self.state.recordAudit(category: "vision", message: "Spotlighted #\(element.somId) \(element.role)")
        }
        hud.onCopyVisionToken = { [weak self] token in
            guard let self else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(token, forType: .string)
            self.state.recordAudit(category: "vision", message: "Copied element token \(token)")
        }
        hud.onSelectDeliveryMode = { [weak self] mode in
            guard let self else { return }
            self.desktopDriver.defaultDeliveryMode = mode
            self.state.setDeliveryMode(mode)
            self.persistPreferences()
            self.syncOverlayStateToRuntime()
        }
        hud.onSelectCursorMotionStyle = { [weak self] style in
            guard let self else { return }
            self.reticleWindow.cursorMotionStyle = style
            self.state.setCursorMotionStyle(style)
            self.persistPreferences()
            self.syncOverlayStateToRuntime()
        }
        hud.onSelectFocusScreenMode = { [weak self] mode in
            self?.selectFocusScreenMode(mode)
        }
        hud.onToggleAutoShowExternal = { [weak self] enabled in
            self?.setAutoShowOnExternalPresence(enabled)
        }
        hud.onVisionSearchChanged = { [weak self] query in
            self?.state.setVisionSearchFilter(query)
        }
        hud.onCopyAuditTrace = { [weak self] in
            guard let self else { return }
            let trace = self.state.formattedAuditTrace()
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(trace, forType: .string)
            self.state.appendTranscript(isUser: false, text: "Copied diagnostic audit trace (\(self.state.auditTrail.count) events) to clipboard.")
        }
        hud.onStorageAction = { [weak self] op in
            self?.runStorageAction(op)
        }
        hud.onQueueAction = { [weak self] op in
            self?.runQueueAction(op)
        }
        hud.onQuickAction = { [weak self] actionId in
            self?.executeQuickAction(actionId)
        }
        hud.onPhaseAction = { [weak self] phaseOp in
            self?.executePhaseAction(phaseOp)
        }
        hud.onSelectProfile = { [weak self] pid in self?.selectProfile(pid) }
        hud.onSelectModel = { [weak self] prov, model in self?.selectModel(provider: prov, model: model) }
        hud.onSelectReasoningEffort = { [weak self] effort in self?.selectReasoningEffort(effort) }
        hud.onSelectVisionDetail = { [weak self] detail in
            self?.desktopDriver.visionDetail = detail
            self?.state.setVisionDetail(detail)
            self?.persistPreferences()
        }
        hud.onToggleTts = { [weak self] on in
            self?.voice.readAloudEnabled = on
            self?.state.setTts(enabled: on)
            self?.persistPreferences()
            self?.syncOverlayStateToRuntime()
        }
        hud.onSelectAnchorEdge = { [weak self] edge in
            self?.state.setAnchorEdge(edge)
            self?.persistPreferences()
        }
        wireAlertBannerCallbacks()
        wireCredentialCallbacks()
    }

    func dispose() {
        stopRuntimeStartupWatchdog()
        if let token = runtimeObserverToken {
            runtime.removeObservers(token)
            runtimeObserverToken = nil
        }
        if let obs = xaiAccountsObserver {
            NotificationCenter.default.removeObserver(obs)
            xaiAccountsObserver = nil
        }
        onRequestRuntimeRestart = nil
        observationTimer?.invalidate()
        observationTimer = nil
        presenceElapsedTimer?.invalidate()
        presenceElapsedTimer = nil
        externalPresenceMonitor.dispose()
        screenStream.dispose()
        hotkeys.dispose()
        humanOverride.dispose()
        voice.dispose()
        if ownsRuntime {
            runtime.dispose()
        }
        reticleWindow.dispose()
        panelWindow.dispose()
        state.dispose()
    }

    /// Extracts local in-process keyboard focus ring & modal/sheet/popover focus trap from
    /// `ObservedDesktopScene` so local Overlay CUA sessions match external MCP observability.
    static func extractLocalFocusAndTrap(
        from scene: ObservedDesktopScene?
    ) -> (ExternalCuaActiveFocusRing?, ExternalCuaFocusTrapState?) {
        guard let scene else { return (nil, nil) }
        var trap: ExternalCuaFocusTrapState? = nil
        if let modalEl = scene.elements.first(where: { el in
            let r = el.role.lowercased()
            return r == "dialog" || r == "alertdialog" || r == "modal" || r == "sheet" || r == "axsheet" || r == "popover" || r == "axpopover"
        }) {
            let r = modalEl.role.lowercased()
            let kind = r.contains("sheet") ? "native_sheet" : (r.contains("popover") ? "dropdown_popover" : "modal_dialog")
            let b = modalEl.bounds
            let rectArr: [Double]? = (b.width >= 16 && b.height >= 16)
                ? [Double(b.origin.x), Double(b.origin.y), Double(b.size.width), Double(b.size.height)]
                : nil
            let containedCount = scene.elements.filter { el in
                let c = CGPoint(x: el.bounds.midX, y: el.bounds.midY)
                return b.insetBy(dx: -4, dy: -4).contains(c)
            }.count
            trap = ExternalCuaFocusTrapState(
                active: true,
                kind: kind,
                label: modalEl.label.isEmpty ? scene.windowTitle : modalEl.label,
                containerBounds: rectArr,
                trappedElementCount: containedCount,
                escapeHint: "Interact inside modal or press Esc",
                blockedAttempts: 0,
                focusEscaped: false
            )
        }
        var focusRing: ExternalCuaActiveFocusRing? = nil
        if let focused = scene.elements.first(where: { $0.focused }) {
            let fb = focused.bounds
            let fArr: [Double]? = (fb.width >= 2 && fb.height >= 2)
                ? [Double(fb.origin.x), Double(fb.origin.y), Double(fb.size.width), Double(fb.size.height)]
                : nil
            let inTrap = trap?.cgContainerBounds?.insetBy(dx: -4, dy: -4).contains(CGPoint(x: fb.midX, y: fb.midY)) ?? false
            focusRing = ExternalCuaActiveFocusRing(
                elementId: focused.id,
                role: focused.role,
                label: focused.label,
                bounds: fArr,
                inTrap: inTrap
            )
            if let existing = trap, existing.cgContainerBounds != nil, fArr != nil, !inTrap {
                trap = ExternalCuaFocusTrapState(
                    active: existing.active,
                    kind: existing.kind,
                    label: existing.label,
                    containerBounds: existing.containerBounds,
                    trappedElementCount: existing.trappedElementCount,
                    escapeHint: existing.escapeHint,
                    blockedAttempts: existing.blockedAttempts,
                    focusEscaped: true
                )
            }
        }
        return (focusRing, trap)
    }
}
