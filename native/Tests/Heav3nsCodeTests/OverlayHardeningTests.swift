// [LAYER: UI]
import XCTest
@testable import Heav3nsCode

final class OverlayHardeningTests: XCTestCase {

    func testOverlayAnchorEdgeFramePlacement() {
        let visible = NSRect(x: 0, y: 40, width: 1440, height: 860)
        let size = NSSize(width: 320, height: 42)

        let topCenter = OverlayAnchorEdge.topCenter.frame(for: size, in: visible, margin: 14)
        XCTAssertEqual(topCenter.midX, visible.midX, accuracy: 1.0)
        XCTAssertEqual(topCenter.maxY, visible.maxY - 14, accuracy: 1.0)

        let topRight = OverlayAnchorEdge.topRight.frame(for: size, in: visible, margin: 14)
        XCTAssertEqual(topRight.maxX, visible.maxX - 14, accuracy: 1.0)

        let bottomCenter = OverlayAnchorEdge.bottomCenter.frame(for: size, in: visible, margin: 14)
        XCTAssertEqual(bottomCenter.minY, visible.minY + 14, accuracy: 1.0)
    }

    func testOverlayStateStoreTransitionsAndHeadlines() {
        let store = OverlayStateStore()
        var changeCount = 0
        store.onChanged = { changeCount += 1 }

        store.setConnection(status: "Connected", connected: true)
        XCTAssertTrue(store.isRuntimeConnected)
        XCTAssertEqual(store.pillHeadline, "Ready · Idle")
        XCTAssertEqual(store.pillRoleBadgeText, "AGENT OVERLAY")

        store.setAgentRunning(true, summary: "Clicking Submit in Safari")
        XCTAssertEqual(store.pillHeadline, "Clicking Submit in Safari")

        store.setPendingApproval(OverlayPendingApproval(id: "ap-1", tool: "computer_use", reason: "1Password vault", ruleKey: "k"))
        XCTAssertEqual(store.pillHeadline, "Approval required")

        store.setHumanOverride(active: true, reason: "physical_mouse_takeover")
        XCTAssertTrue(store.humanOverrideActive)
        XCTAssertFalse(store.isAgentRunning)
        XCTAssertEqual(store.pillHeadline, "Paused · You have control")
        XCTAssertGreaterThanOrEqual(changeCount, 4)
        store.dispose()
    }

    func testHumanOverrideIgnoresSyntheticAgentEventsAndTriggersOnPhysicalInput() {
        let monitor = HumanOverrideMonitor()
        monitor.isEnabled = true
        monitor.isAgentActivelyOperating = true
        monitor.mouseTravelThresholdPoints = 40

        // Synthetic agent CGEvent must NEVER trigger human override
        let syntheticKey = monitor.evaluateInput(
            isSyntheticAgentEvent: true,
            isKeyDown: true,
            keyCode: 53,
            isMouseClick: false,
            mouseLocation: nil
        )
        XCTAssertNil(syntheticKey)
        XCTAssertTrue(monitor.isAgentActivelyOperating)

        // Small jitter (<40pt) must NOT trigger human override
        XCTAssertNil(monitor.evaluateInput(isSyntheticAgentEvent: false, isKeyDown: false, keyCode: 0, isMouseClick: false, mouseLocation: CGPoint(x: 100, y: 100)))
        XCTAssertNil(monitor.evaluateInput(isSyntheticAgentEvent: false, isKeyDown: false, keyCode: 0, isMouseClick: false, mouseLocation: CGPoint(x: 112, y: 108)))

        // Intentional physical mouse movement (>40pt total) MUST trigger override immediately
        let mouseOverride = monitor.evaluateInput(isSyntheticAgentEvent: false, isKeyDown: false, keyCode: 0, isMouseClick: false, mouseLocation: CGPoint(x: 180, y: 108))
        XCTAssertEqual(mouseOverride, "physical_mouse_takeover")
        XCTAssertFalse(monitor.isAgentActivelyOperating)

        // Physical Escape key MUST trigger escape_panic_stop
        monitor.isAgentActivelyOperating = true
        let escStop = monitor.evaluateInput(isSyntheticAgentEvent: false, isKeyDown: true, keyCode: 53, isMouseClick: false, mouseLocation: nil)
        XCTAssertEqual(escStop, "escape_panic_stop")

        // Synthetic action lease suppresses self-cancellation even when macOS WindowServer strips eventSourceUserData
        monitor.isAgentActivelyOperating = true
        monitor.beginSyntheticAction()
        XCTAssertTrue(monitor.isSuppressingSyntheticEvents())
        monitor.endSyntheticAction(cooldownSeconds: 0.25)
        XCTAssertTrue(monitor.isSuppressingSyntheticEvents())
        XCTAssertFalse(monitor.isSuppressingSyntheticEvents(now: CFAbsoluteTimeGetCurrent() + 0.35))
        monitor.dispose()
    }

    func testHandsFreeVoiceLocalCommandInterceptionAndNoFalsePositives() {
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("Hey Heavens, stop now!"), .emergencyStop)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("take over"), .humanTakeOver)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("resume"), .resumeAgent)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("allow once"), .approvePending)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("deny"), .denyPending)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("undo that"), .undoLast)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("show overlay"), .expandOverlay)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("hide hud"), .collapseOverlay)

        // Normal multi-clause dictation containing "stop" must NOT falsely trigger kill-switch
        XCTAssertNil(HandsFreeVoiceController.parseLocalCommand("Please draft a reply saying I will stop by the office tomorrow"))

        let voice = HandsFreeVoiceController()
        var localCmd: LocalVoiceCommand?
        var committedPrompt: String?
        voice.onLocalCommand = { localCmd = $0 }
        voice.onSpokenInstructionCommitted = { committedPrompt = $0 }

        voice.handleCommittedTranscript("Hey Heavens, approve")
        XCTAssertEqual(localCmd, .approvePending)
        XCTAssertNil(committedPrompt)

        voice.handleCommittedTranscript("Open Safari and check the weather")
        XCTAssertEqual(committedPrompt, "Open Safari and check the weather")
        voice.dispose()
    }

    func testMacOSDesktopDriverDryRunSelfGuardAndKeyChordParsing() {
        let driver = MacOSDesktopDriver()
        driver.dryRunMode = true

        // Self-overlay focus_app must be blocked outright
        let blocked = driver.execute(request: ["action": "focus_app", "params": ["app": "HEAV3NS-OVER"]])
        XCTAssertEqual(blocked["ok"] as? Bool, false)

        // Dry-run click emits target highlight reticle and succeeds
        var highlighted = false
        driver.onTargetHighlight = { _, _ in highlighted = true }
        let clickRes = driver.execute(request: ["action": "click", "params": ["x": 240, "y": 180]])
        XCTAssertEqual(clickRes["ok"] as? Bool, true)
        XCTAssertTrue(highlighted)

        // Dry-run paste_text supports atomic TSV spreadsheet paste
        let pasteRes = driver.execute(request: ["action": "paste_text", "params": ["text": "Item\tQ1\nRev\t=SUM(B2:B2)"]])
        XCTAssertEqual(pasteRes["ok"] as? Bool, true)
        XCTAssertEqual((pasteRes["payload"] as? [String: Any])?["action"] as? String, "paste_text")

        // Key chord parsing
        let (key, flags) = MacOSDesktopDriver.parseKeyChord("Cmd+Shift+S")
        XCTAssertEqual(key, "s")
        XCTAssertTrue(flags.contains(.maskCommand))
        XCTAssertTrue(flags.contains(.maskShift))
        XCTAssertNotNil(MacOSDesktopDriver.virtualKeyCode(for: "return"))
        XCTAssertNotNil(MacOSDesktopDriver.virtualKeyCode(for: "escape"))
    }

    func testRuntimeClientBidirectionalDesktopExecAndLargeFrameLimit() throws {
        // Verify 2 MiB frame limit supports large desktop observations
        XCTAssertEqual(FrameParser.limit, 2 * 1024 * 1024)
        var parser = FrameParser()
        let bigPayload = String(repeating: "a", count: 320_000)
        let jsonLine = Data("{\"v\":1,\"kind\":\"event\",\"type\":\"test\",\"data\":\"\(bigPayload)\"}\n".utf8)
        let decoded = try parser.append(jsonLine)
        XCTAssertEqual(decoded.count, 1)

        // Verify RuntimeClient routes desktop.exec events to onDesktopExec handler
        let client = RuntimeClient()
        let exp = expectation(description: "desktop.exec dispatched")
        var seenAction: String?
        client.onDesktopExec = { payload, reply in
            seenAction = payload["action"] as? String
            reply(["ok": true, "payload": ["clicked": true]])
            exp.fulfill()
        }
        client.receive([[
            "v": 1,
            "kind": "event",
            "type": "desktop.exec",
            "payload": ["requestId": "desk-99", "action": "click", "params": ["x": 10, "y": 20]]
        ]])
        wait(for: [exp], timeout: 2.0)
        XCTAssertEqual(seenAction, "click")
        client.dispose()
    }

    func testAstraBatchedActionsMidBatchHumanAbortAndPathDragParsing() {
        let driver = MacOSDesktopDriver()
        driver.dryRunMode = true

        // Verify batched Astra actions[] executes sequentially (click -> type -> keypress array -> scroll -> drag path)
        let batchReq: [String: Any] = [
            "action": "execute_batch",
            "params": [
                "actions": [
                    ["type": "click", "x": 120, "y": 240, "button": "left"],
                    ["type": "type", "text": "hello astra"],
                    ["type": "keypress", "keys": ["CMD", "L"]],
                    ["type": "scroll", "x": 120, "y": 240, "scroll_x": 0, "scroll_y": -200],
                    ["type": "drag", "path": [["x": 100, "y": 100], ["x": 200, "y": 150], ["x": 320, "y": 220]]]
                ]
            ]
        ]
        let okBatch = driver.execute(request: batchReq)
        XCTAssertEqual(okBatch["ok"] as? Bool, true)
        let payload = okBatch["payload"] as? [String: Any]
        XCTAssertEqual(payload?["executedCount"] as? Int, 5)

        // Verify mid-batch Human Override aborts cleanly
        var stepCounter = 0
        driver.shouldAbortBatch = {
            stepCounter += 1
            return stepCounter >= 2
        }
        let aborted = driver.execute(request: batchReq)
        XCTAssertEqual(aborted["ok"] as? Bool, false)
        XCTAssertTrue((aborted["error"] as? String ?? "").contains("human_has_control"))

        // Verify OpenAI drag path extraction & extended key codes
        let pts = MacOSDesktopDriver.extractDragPath(params: ["path": [["x": 10, "y": 20], ["x": 50, "y": 80]]])
        XCTAssertEqual(pts.count, 2)
        XCTAssertEqual(pts[1].x, 50)
        XCTAssertNotNil(MacOSDesktopDriver.virtualKeyCode(for: "f12"))
        XCTAssertNotNil(MacOSDesktopDriver.virtualKeyCode(for: "pagedown"))

        // Verify OverlayStateStore Astra effort & vision detail state
        let store = OverlayStateStore()
        store.setReasoningEffort("xhigh")
        store.setVisionDetail("original")
        XCTAssertEqual(store.reasoningEffort, "xhigh")
        XCTAssertEqual(store.visionDetail, "original")
        store.dispose()
    }

    func testLiveScreenStillnessGateDoubleEscVisualAnnotationsAndControlModes() {
        // 1. LiveScreenStreamEngine skips identical still frames (zero wasted encoding/quota)
        let stream = LiveScreenStreamEngine()
        XCTAssertTrue(stream.shouldEncodeFrame(signature: 0x11223344))
        XCTAssertFalse(stream.shouldEncodeFrame(signature: 0x11223344))
        XCTAssertFalse(stream.shouldEncodeFrame(signature: 0x11223344))
        XCTAssertTrue(stream.shouldEncodeFrame(signature: 0x55667788))
        XCTAssertEqual(stream.encodedFrames, 2)
        XCTAssertEqual(stream.skippedStillFrames, 2)
        stream.dispose()

        // 2. Universal Double-Tap Escape triggers panic stop even when idle between actions
        let monitor = HumanOverrideMonitor()
        monitor.isEnabled = true
        monitor.isAgentActivelyOperating = false
        XCTAssertNil(monitor.evaluateInput(isSyntheticAgentEvent: false, isKeyDown: true, keyCode: 53, isMouseClick: false, mouseLocation: nil, timestamp: 10.0))
        let dblEsc = monitor.evaluateInput(isSyntheticAgentEvent: false, isKeyDown: true, keyCode: 53, isMouseClick: false, mouseLocation: nil, timestamp: 10.25)
        XCTAssertEqual(dblEsc, "double_escape_panic_stop")
        monitor.dispose()

        // 3. Visual tutor overlay_annotate parses rich graphics and agent cursor emits move/click events
        let driver = MacOSDesktopDriver()
        driver.dryRunMode = true
        let expAnn = expectation(description: "annotations projected")
        var projectedCount = 0
        driver.onAnnotationsCommand = { action, items in
            if action == "draw" {
                projectedCount = items.count
                expAnn.fulfill()
            }
        }
        let annRes = driver.execute(request: [
            "action": "overlay_annotate",
            "params": [
                "action": "draw",
                "annotations": [
                    ["id": "a1", "kind": "spotlight", "bounds": [100, 120, 160, 40], "label": "Click Export", "stepNumber": 1, "color": "green"],
                    ["id": "a2", "kind": "arrow", "bounds": [300, 220, 40, 40], "fromPoint": [220, 180], "label": "Select PNG"]
                ]
            ]
        ])
        XCTAssertEqual(annRes["ok"] as? Bool, true)
        wait(for: [expAnn], timeout: 1.5)
        XCTAssertEqual(projectedCount, 2)

        var sawCursorClick = false
        driver.onAgentCursorMove = { _, _, isClick in sawCursorClick = isClick }
        _ = driver.execute(request: ["action": "click", "params": ["x": 200, "y": 200]])
        XCTAssertTrue(sawCursorClick)

        // 4. Control Mode & Speed Tier transitions
        let store = OverlayStateStore()
        store.setControlMode(.guide)
        XCTAssertEqual(store.activePosture, "plan")
        store.setSpeedTier(.fastest)
        XCTAssertEqual(store.reasoningEffort, "low")
        XCTAssertEqual(store.liveStreamFps, 4)
        store.setSpeedTier(.deepAstra)
        XCTAssertEqual(store.reasoningEffort, "xhigh")
        XCTAssertEqual(store.visionDetail, "original")
        store.dispose()
    }

    func testZeroTrustPrivacyShieldAndAutoRollingPhaseHUDState() {
        // 1. PrivacyShieldStore excludes default vaults + custom added apps and respects disable toggle
        let shield = PrivacyShieldStore()
        XCTAssertTrue(shield.shouldExclude(appName: "1Password", bundleIdentifier: "com.1password.1password"))
        XCTAssertTrue(shield.shouldExclude(appName: "Keychain Access"))
        XCTAssertFalse(shield.shouldExclude(appName: "Safari"))
        shield.addShieldedApp("Private Banking")
        XCTAssertTrue(shield.shouldExclude(appName: "Private Banking"))
        shield.setEnabled(false)
        XCTAssertFalse(shield.shouldExclude(appName: "1Password"))
        shield.setEnabled(true)
        shield.removeShieldedApp("Private Banking")
        XCTAssertFalse(shield.shouldExclude(appName: "Private Banking"))

        // 2. Auto-Rolling Phase Plan state parses cleanly and surfaces live progress in Ambient Pill
        let rawPlan: [String: Any] = [
            "plan": [
                "planId": "plan-100",
                "goal": "Prepare release notes",
                "totalPassesExecuted": 2,
                "phases": [
                    ["id": "phase-1", "title": "Observe", "status": "passed", "passNumber": 1, "maxPasses": 2],
                    ["id": "phase-2", "title": "Apply Edits", "status": "active", "passNumber": 2, "maxPasses": 3]
                ]
            ]
        ]
        let parsed = OverlayPhasePlanState.parse(from: rawPlan)
        XCTAssertNotNil(parsed)
        XCTAssertEqual(parsed?.activeIndex, 1)
        XCTAssertEqual(parsed?.passedCount, 1)

        let store = OverlayStateStore()
        store.setConnection(status: "Connected", connected: true)
        store.setActivePhasePlan(parsed)
        store.setAgentRunning(true, summary: "Operating…")
        XCTAssertEqual(store.pillHeadline, "Phase 2/2 · Pass 2 · Apply Edits")

        // Verify hot-frame invalidation resets stream stillness state cleanly
        let stream = LiveScreenStreamEngine(privacyShield: shield)
        XCTAssertTrue(stream.shouldEncodeFrame(signature: 0xAABBCCDD))
        XCTAssertFalse(stream.shouldEncodeFrame(signature: 0xAABBCCDD))
        stream.invalidateHotFrame()
        XCTAssertTrue(stream.shouldEncodeFrame(signature: 0xAABBCCDD))
        stream.dispose()
        store.dispose()
    }

    func testMultiDisplayTopologyConversionPersistedPreferencesAndAuditTrace() {
        // 1. Multi-display CG -> AppKit conversion handles offset secondary displays accurately
        let secondaryWindow = CGRect(x: 1920, y: 0, width: 2560, height: 1440)
        let localPt = DisplayTopology.cgPointToWindowLocal(
            CGPoint(x: 2120, y: 100),
            windowFrame: secondaryWindow,
            primaryHeight: 1080
        )
        XCTAssertEqual(localPt.x, 200)
        XCTAssertEqual(localPt.y, 980)

        let localRect = DisplayTopology.cgRectToWindowLocal(
            CGRect(x: 100, y: 200, width: 120, height: 40),
            windowFrame: CGRect(x: 0, y: 0, width: 1440, height: 900),
            primaryHeight: 900
        )
        XCTAssertEqual(localRect.origin.x, 100)
        XCTAssertEqual(localRect.origin.y, 660)
        XCTAssertEqual(localRect.width, 120)

        // 2. Isolated UserDefaults preference persistence round-trip
        let suiteName = "io.heav3ns.over.tests.\(UUID().uuidString)"
        let isolatedDefaults = UserDefaults(suiteName: suiteName)!
        defer { isolatedDefaults.removePersistentDomain(forName: suiteName) }
        let prefStore = OverlayPreferencesStore(defaults: isolatedDefaults)
        var prefs = prefStore.load()
        prefs.anchorEdgeRaw = OverlayAnchorEdge.topRight.rawValue
        prefs.controlModeRaw = OverlayControlMode.guide.rawValue
        prefs.speedTierRaw = OverlaySpeedTierOption.deepAstra.rawValue
        prefs.shieldedApps.append("SecretApp")
        prefStore.save(prefs)

        let reloaded = prefStore.load()
        XCTAssertEqual(reloaded.anchorEdgeRaw, OverlayAnchorEdge.topRight.rawValue)
        XCTAssertEqual(reloaded.controlModeRaw, OverlayControlMode.guide.rawValue)
        XCTAssertEqual(reloaded.speedTierRaw, OverlaySpeedTierOption.deepAstra.rawValue)
        XCTAssertTrue(reloaded.shieldedApps.contains("SecretApp"))

        // 3. Bounded Audit Trail formatting
        let store = OverlayStateStore()
        store.recordAudit(category: "desktop", message: "click (420, 310)")
        store.recordAudit(category: "override", message: "double_escape_panic_stop")
        let trace = store.formattedAuditTrace()
        XCTAssertTrue(trace.contains("[DESKTOP] click (420, 310)"))
        XCTAssertTrue(trace.contains("[OVERRIDE] double_escape_panic_stop"))

        // 4. Storage capacity telemetry formatting (JSONB + Shards + FIFO)
        store.setStorageStatus(from: [
            "storageFormat": "glxb-v3-jsonb",
            "shardCount": 16,
            "fifoQueueDepth": 0,
            "diskBytesUsed": 12 * 1024 * 1024,
            "diskQuotaBytes": 512 * 1024 * 1024,
            "objectCount": 42,
            "walRecords": 3,
            "pressure": "healthy",
            "snapshotCompressed": true
        ])
        XCTAssertTrue(store.storageSummary.contains("12.0/512 MiB (healthy)"))
        XCTAssertTrue(store.storageSummary.contains("16sh JSONB/zlib"))
        XCTAssertTrue(store.storageSummary.contains("42 obj"))
        XCTAssertTrue(store.storageSummary.contains("FIFO:0"))

        // 5. FFmpeg Recording state updates Ambient Pill headline clearly
        store.setRecordingScreen(true, sessionId: "rec-999")
        XCTAssertTrue(store.pillHeadline.hasPrefix("REC · "))
        store.setRecordingScreen(false)
        store.dispose()
    }

    func testOverlayPanelWindowMountsOnlyActiveViewAndPreventsCollapseGlitch() {
        let store = OverlayStateStore()
        // Expanded HUD defaults to pinned open so focus shifts/popups never auto-minimize unexpectedly
        XCTAssertTrue(store.isPinnedOpen)

        // Identical permission refreshes must NOT emit redundant onChanged() storms
        var changeCount = 0
        store.onChanged = { changeCount += 1 }
        let snap = MacOSPermissionsSnapshot(
            accessibility: .granted,
            screenRecording: .granted,
            microphone: .notDetermined,
            speechRecognition: .notDetermined
        )
        store.setPermissions(snap)
        XCTAssertEqual(changeCount, 1)
        store.setPermissions(snap)
        XCTAssertEqual(changeCount, 1, "unchanged permissions must not trigger spurious UI relayouts")

        // Verify exclusive view mounting (no hidden HUD Auto Layout constraints fighting collapsed Pill frame)
        let panelWindow = OverlayPanelWindow()
        panelWindow.apply(state: store)
        XCTAssertEqual(panelWindow.mountedSubviewCount, 1)
        XCTAssertTrue(panelWindow.isPillViewMounted)
        XCTAssertFalse(panelWindow.isHudViewMounted)

        // Expand HUD -> mounts ONLY hudView, unmounts pillView, and suppresses resignKey during grace window
        store.setExpanded(true)
        panelWindow.apply(state: store)
        XCTAssertEqual(panelWindow.mountedSubviewCount, 1)
        XCTAssertTrue(panelWindow.isHudViewMounted)
        XCTAssertFalse(panelWindow.isPillViewMounted)
        XCTAssertFalse(
            panelWindow.shouldAutoCollapseOnResignKey(now: Date(), hasChildOrModalWindow: false),
            "must never auto-collapse immediately after expanding"
        )
        XCTAssertFalse(
            panelWindow.shouldAutoCollapseOnResignKey(now: Date().addingTimeInterval(5), hasChildOrModalWindow: true),
            "must never auto-collapse while a popup menu or modal sheet is open"
        )

        // Collapse back to Pill -> unmounts hudView cleanly
        store.setExpanded(false)
        panelWindow.apply(state: store)
        XCTAssertEqual(panelWindow.mountedSubviewCount, 1)
        XCTAssertTrue(panelWindow.isPillViewMounted)
        XCTAssertFalse(panelWindow.isHudViewMounted)

        panelWindow.dispose()
        store.dispose()
    }

    func testMorphFramePreservesDragClampsAcrossDisplaysAndExclusiveTabMounting() {
        let visible = NSRect(x: 0, y: 40, width: 1440, height: 860)
        // 1. User drags pill to top-left corner; expanding to 632×492 preserves top edge and clamps inside visibleFrame
        let draggedPill = NSRect(x: 20, y: 800, width: 344, height: 42)
        let expandedFrame = OverlayPanelWindow.clampedMorphFrame(
            currentFrame: draggedPill,
            targetSize: NSSize(width: 632, height: 492),
            anchor: .topCenter,
            visibleFrame: visible,
            preserveDraggedOrigin: true,
            margin: 14
        )
        XCTAssertEqual(expandedFrame.minX, visible.minX + 14, accuracy: 1.0)
        XCTAssertEqual(expandedFrame.maxY, draggedPill.maxY, accuracy: 1.0)
        XCTAssertGreaterThanOrEqual(expandedFrame.minY, visible.minY + 14)

        // 2. Explicit anchor change snaps cleanly to new anchor edge
        let snapped = OverlayPanelWindow.clampedMorphFrame(
            currentFrame: draggedPill,
            targetSize: NSSize(width: 344, height: 42),
            anchor: .topRight,
            visibleFrame: visible,
            preserveDraggedOrigin: false,
            margin: 14
        )
        XCTAssertEqual(snapped.maxX, visible.maxX - 14, accuracy: 1.0)

        // 3. Exclusive tab mounting in OverlayHUDContentView (only 1 tab view mounted at a time)
        let store = OverlayStateStore()
        let hud = OverlayHUDContentView()
        hud.apply(state: store)
        XCTAssertEqual(hud.mountedTabCount, 1)
        store.setActiveTab(.vision)
        hud.apply(state: store)
        XCTAssertEqual(hud.mountedTabCount, 1)
        store.setActiveTab(.safety)
        hud.apply(state: store)
        XCTAssertEqual(hud.mountedTabCount, 1)
        store.setActiveTab(.settings)
        hud.apply(state: store)
        XCTAssertEqual(hud.mountedTabCount, 1)

        // 4. Explicit Escape collapse triggers onExplicitCollapse even when pinned open
        let panelWindow = OverlayPanelWindow()
        var explicitCollapseFired = false
        panelWindow.onExplicitCollapse = { explicitCollapseFired = true }
        store.setExpanded(true)
        panelWindow.apply(state: store)
        panelWindow.panel.cancelOperation(nil)
        XCTAssertTrue(explicitCollapseFired)

        // 5. OverlayStateStore deduplicates sub-threshold audio level & unchanged scene ticks
        var changeCount = 0
        store.onChanged = { changeCount += 1 }
        store.setAudioLevel(0.25)
        XCTAssertEqual(changeCount, 1)
        store.setAudioLevel(0.26)
        XCTAssertEqual(changeCount, 1, "sub-threshold audio jitter must not trigger HUD repaint")
        store.setAudioLevel(0.45)
        XCTAssertEqual(changeCount, 2)

        let scene = ObservedDesktopScene(
            appName: "Safari",
            bundleId: "com.apple.Safari",
            pid: 42,
            windowTitle: "Docs",
            windowId: "win-1",
            resolution: CGSize(width: 1440, height: 900),
            cursor: CGPoint(x: 400, y: 300),
            elements: [ObservedUIElement(id: "e1", somId: 1, role: "AXButton", label: "Go", value: "", bounds: CGRect(x: 10, y: 10, width: 60, height: 24), enabled: true, focused: false, isSecureField: false)],
            timestampMs: 1_700_000_000_000
        )
        store.setObservedScene(scene)
        XCTAssertEqual(changeCount, 3)
        store.setObservedScene(scene)
        XCTAssertEqual(changeCount, 3, "identical 2.5s observation ticks must not trigger HUD repaint")

        panelWindow.dispose()
        store.dispose()
    }

    func testSettingsApiKeyCardSanitizationRevealSyncAndMissingKeyCta() {
        // 1. Settings tab uses familiar macOS naming & input sanitizer strips Bearer + whitespace
        XCTAssertEqual(OverlayTab.settings.title, "Settings")
        XCTAssertEqual(
            OverlayProviderKeyStatus.sanitizeApiKeyInput("  Bearer sk-proj-test1234\n"),
            "sk-proj-test1234"
        )

        // 2. Status parsing, badge text, and Operate missing-key CTA gating
        let store = OverlayStateStore()
        store.setConnection(status: "Connected", connected: true)
        let missing = OverlayProviderKeyStatus.parse(from: [
            "provider": "openai",
            "canonicalProvider": "openai",
            "configured": false,
            "saved": false,
            "source": "none",
            "envVar": "OPENAI_API_KEY"
        ], fallbackProvider: "openai")
        store.setProviderKeyStatus(missing)
        XCTAssertTrue(store.activeProviderNeedsKey)
        XCTAssertEqual(missing.badgeText, "Not Configured")

        let hud = OverlayHUDContentView()
        hud.apply(state: store)
        XCTAssertFalse(hud.missingKeyCard.isHidden)

        // 3. Reveal/hide toggle keeps secure & plain fields strictly synchronized
        store.setActiveTab(.settings)
        hud.apply(state: store)
        hud.apiKeySecureField.stringValue = "sk-proj-secret9876"
        hud.setApiKeyRevealed(true)
        XCTAssertTrue(hud.apiKeySecureField.isHidden)
        XCTAssertFalse(hud.apiKeyPlainField.isHidden)
        XCTAssertEqual(hud.apiKeyPlainField.stringValue, "sk-proj-secret9876")
        hud.apiKeyPlainField.stringValue = "sk-proj-edited5555"
        hud.setApiKeyRevealed(false)
        XCTAssertEqual(hud.apiKeySecureField.stringValue, "sk-proj-edited5555")

        // 4. Saving configured OpenAI status hides missingKeyCard and updates Settings badge
        let configured = OverlayProviderKeyStatus.parse(from: [
            "provider": "openai",
            "canonicalProvider": "openai",
            "configured": true,
            "saved": true,
            "source": "vault",
            "envVar": "OPENAI_API_KEY",
            "maskedKey": "sk-p…5555"
        ], fallbackProvider: "openai")
        store.setProviderKeyStatus(configured)
        XCTAssertFalse(store.activeProviderNeedsKey)
        XCTAssertEqual(configured.badgeText, "sk-p…5555 · Saved")
        hud.apply(state: store)
        XCTAssertTrue(hud.missingKeyCard.isHidden)
        XCTAssertEqual(hud.keyStatusBadge.stringValue, "sk-p…5555 · Saved")

        // 5. Identical status updates short-circuit without redundant onChanged repaints
        var changeCount = 0
        store.onChanged = { changeCount += 1 }
        store.setProviderKeyStatus(configured)
        XCTAssertEqual(changeCount, 0)

        store.dispose()
    }

    func testCodexOAuthBrowserAllowlistAccountParsingAndClaudeAuthState() {
        // 1. Strict HTTPS + PKCE S256 OAuth redirect allowlist blocks open-redirects, downgrade, and embedded creds
        let validOAuth = "https://auth.openai.com/oauth/authorize?response_type=code&client_id=abc&code_challenge=xyz123&code_challenge_method=S256&state=st99"
        XCTAssertNotNil(RuntimeClient.validatedAuthorizationURL(validOAuth))
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL("https://auth.openai.com/oauth/authorize?response_type=code&code_challenge=xyz&code_challenge_method=plain&state=st99"))
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL("https://auth.openai.com/oauth/authorize?client_id=abc&state=123"))
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL("http://auth.openai.com/oauth/authorize?response_type=code&code_challenge=xyz&code_challenge_method=S256&state=1"))
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL("https://evil.example.com/oauth/authorize?response_type=code&code_challenge=xyz&code_challenge_method=S256&state=1"))
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL("https://user:pass@auth.openai.com/oauth/authorize?response_type=code&code_challenge=xyz&code_challenge_method=S256&state=1"))

        // 2. RuntimeClient routes `"event": "browser"` directly to `onBrowserAuthURL` and redacts sensitive secrets
        let client = RuntimeClient()
        var openedURL: URL?
        client.onBrowserAuthURL = { openedURL = $0 }
        client.receive([
            ["v": 1, "event": "browser", "url": "https://evil.example.com/oauth/authorize?response_type=code&code_challenge=xyz&code_challenge_method=S256&state=1"],
            ["v": 1, "event": "browser", "url": validOAuth]
        ])
        XCTAssertEqual(openedURL?.host, "auth.openai.com")
        let scrubbed = RuntimeClient.redactSensitiveText("Auth failed for Bearer sk-proj-supersecret999 and sk-ant-oat01-claudetoken888")
        XCTAssertFalse(scrubbed.contains("supersecret999"))
        XCTAssertFalse(scrubbed.contains("claudetoken888"))
        XCTAssertTrue(scrubbed.contains("[REDACTED]"))
        client.dispose()

        // 3. ChatGPTAccountList strict parsing, plan formatting, and activeProviderNeedsKey clearing
        let list = ChatGPTAccountList([
            "autoSwitch": true,
            "accounts": [
                ["id": "acc-1", "label": "Work", "planType": "pro", "active": true, "limited": false, "canRefresh": true],
                ["id": "acc-2", "label": "Personal", "planType": "plus", "active": false, "limited": false, "canRefresh": true]
            ]
        ])
        XCTAssertNotNil(list)
        XCTAssertEqual(list?.active?.planName, "Pro")
        XCTAssertTrue(list?.summary().contains("Work") == true && list?.summary().contains("Pro") == true)

        let store = OverlayStateStore()
        store.setConnection(status: "Connected", connected: true)
        store.setModelCatalog(provider: "openai-codex", model: "gpt-6.3-astra", options: [])
        XCTAssertTrue(store.activeProviderNeedsKey)
        store.setCodexAccountList(list)
        XCTAssertFalse(store.activeProviderNeedsKey)

        // Audit trail automatically redacts leaked API keys
        store.recordAudit(category: "keys", message: "Diagnostic error with sk-proj-leaktest12345678")
        XCTAssertFalse(store.formattedAuditTrace().contains("leaktest12345678"))
        XCTAssertTrue(store.formattedAuditTrace().contains("[REDACTED]"))

        // 4. Claude Subscription OAuth token clears missing-key CTA and auto-re-masks revealed key on tab leave
        let claudeStatus = OverlayProviderKeyStatus.parse(from: [
            "provider": "claude-subscription",
            "canonicalProvider": "claude-subscription-directsdk-experimental",
            "configured": true,
            "saved": true,
            "source": "vault",
            "maskedKey": "sk-an…9999"
        ], fallbackProvider: "claude-subscription")
        store.setProviderKeyStatus(claudeStatus)
        store.setModelCatalog(provider: "claude-subscription-directsdk-experimental", model: "claude-sonnet-4.6", options: [])
        XCTAssertFalse(store.activeProviderNeedsKey)

        let hud = OverlayHUDContentView()
        store.setActiveTab(.settings)
        hud.apply(state: store)
        XCTAssertEqual(hud.claudeStatusLabel.stringValue, "sk-an…9999 · Saved")
        XCTAssertTrue(hud.codexStatusLabel.stringValue.contains("Work") && hud.codexStatusLabel.stringValue.contains("Pro"))
        XCTAssertFalse(hud.codexAccountPopup.isHidden)

        // Leaving Settings tab MUST auto-re-mask any revealed plaintext API key
        hud.apiKeySecureField.stringValue = "sk-proj-ephemeral7777"
        hud.setApiKeyRevealed(true)
        XCTAssertTrue(hud.isApiKeyRevealed)
        store.setActiveTab(.operate)
        hud.apply(state: store)
        XCTAssertFalse(hud.isApiKeyRevealed)
        XCTAssertTrue(hud.apiKeyPlainField.isHidden)

        // 5. Dual Codex OAuth + OpenAI API Key coexistence: strictly isolated with explicit Active Route & 1-click switching
        let openaiKey = OverlayProviderKeyStatus.parse(from: [
            "provider": "openai",
            "canonicalProvider": "openai",
            "configured": true,
            "saved": true,
            "source": "vault",
            "envVar": "OPENAI_API_KEY",
            "maskedKey": "sk-p…1234"
        ], fallbackProvider: "openai")
        store.setProviderKeyStatus(openaiKey)
        store.setSelectedKeyProvider("openai")
        store.setModelCatalog(provider: "openai-codex", model: "gpt-6.3-astra", options: [])
        store.setActiveTab(.settings)
        hud.apply(state: store)
        XCTAssertTrue(store.hasBothCodexAndOpenAIKey)
        XCTAssertFalse(hud.activeAuthIsolationLabel.isHidden)
        XCTAssertEqual(hud.activeAuthRouteLabel.stringValue, "Active Route: ChatGPT Codex OAuth · gpt-6.3-astra")
        XCTAssertFalse(hud.apiKeyUseButton.isHidden)
        XCTAssertTrue(hud.apiKeyUseButton.isEnabled)
        XCTAssertEqual(hud.apiKeyUseButton.title, "Use Provider")

        // Switching active provider to OpenAI API Key isolates route cleanly and exposes Use Codex button
        store.setModelCatalog(provider: "openai", model: "gpt-6.3-astra", options: [])
        hud.apply(state: store)
        XCTAssertEqual(hud.activeAuthRouteLabel.stringValue, "Active Route: OpenAI API Key · gpt-6.3-astra")
        XCTAssertFalse(hud.apiKeyUseButton.isEnabled)
        XCTAssertEqual(hud.apiKeyUseButton.title, "Active ✓")
        XCTAssertFalse(hud.codexUseButton.isHidden)

        store.dispose()
    }

    func testResilienceOverviewTelemetryFormatting() {
        let store = OverlayStateStore()
        store.setResilienceOverview(from: [
            "equilibrium": ["state": "PROTECTED", "classAP99Us": 18200, "shedCount": 4],
            "lifecycle": ["mode": "draining"],
            "sessionBus": ["shardCount": 64],
            "journal": ["validEventFrames": 12],
            "storageDr": ["snapshotCount": 3],
            "actionBudget": ["manualCircuitTripped": false],
            "liveness": ["cyclesDetected": 2],
            "observability": ["warnCount": 2, "errorCount": 1, "criticalCount": 0],
            "sequenceGuard": [
                "staleReplaysBlocked": 2,
                "outOfOrderBlocked": 1,
                "invalidCoordsBlocked": 3,
                "burstOrCooldownBlocked": 0
            ]
        ])
        XCTAssertEqual(
            store.resilienceSummary,
            "Eq:PROTECTED · p99:18200µs · Shed:4 · Mode:DRAINING · Bus:64sh · WAL:12f · DR:3 · Ckt:OK · Cyc:2 · ObsW:3 · Grd:6"
        )
        let hud = OverlayHUDContentView()
        var triggeredOps: [String] = []
        hud.onQueueAction = { op in triggeredOps.append(op) }
        hud.handleResilienceToggleDrain()
        hud.handleResilienceScrubDr()
        hud.handleResilienceAuditJournal()
        hud.handleResilienceObsFeed()
        XCTAssertEqual(triggeredOps, ["toggleDrain", "scrubDr", "auditJournal", "obsFeed"])
        store.setActiveTab(.safety)
        hud.apply(state: store)
        XCTAssertTrue(hud.queueSummaryLabel.stringValue.contains("Eq:PROTECTED"))
        XCTAssertTrue(hud.queueSummaryLabel.stringValue.contains("Cyc:2"))
        store.dispose()
    }

    func testOverlaySettingsScopedProviderModelSelectionAndCanonicalManagedProviders() {
        XCTAssertTrue(OverlayCoordinator.managedKeyProviders.contains(where: { $0.id == "gemini" }))
        XCTAssertFalse(OverlayCoordinator.managedKeyProviders.contains(where: { $0.id == "cline-pass" }))
        let store = OverlayStateStore()
        store.setActiveTab(.settings)
        store.setModelCatalog(provider: "anthropic", model: "claude-sonnet-5.5", options: [
            OverlayModelOption(provider: "xai", providerLabel: "xAI Grok", model: "grok-4", configured: false, category: "frontier"),
            OverlayModelOption(provider: "ollama", providerLabel: "Ollama (Local)", model: "llama3.2", configured: true, category: "local"),
            OverlayModelOption(provider: "anthropic", providerLabel: "Anthropic", model: "claude-sonnet-5.5", configured: true, category: "frontier"),
            OverlayModelOption(provider: "anthropic", providerLabel: "Anthropic", model: "claude-opus-5", configured: true, category: "frontier")
        ])
        let hud = OverlayHUDContentView()
        hud.apply(state: store)
        // Active provider first, then ready/local providers, then unconfigured providers
        XCTAssertEqual(hud.scopedProviderIds, ["anthropic", "ollama", "xai"])
        // Model popup is strictly scoped to active provider (2 models, not all 4!)
        XCTAssertEqual(hud.scopedModelOptions.map(\.model), ["claude-sonnet-5.5", "claude-opus-5"])
        XCTAssertEqual(hud.modelPopup.numberOfItems, 2)
        store.dispose()
    }
}
