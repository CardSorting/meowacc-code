// [LAYER: UI]
import XCTest
@testable import Heav3nsCode

final class CuaOverlayZenithTests: XCTestCase {

    func testDisplayTopologyInverseAppKitToCGRoundTripAndReticleMultiDisplay() {
        let primaryHeight: CGFloat = 1080
        // Primary display HUD rect
        let cgPrimary = CGRect(x: 400, y: 14, width: 632, height: 492)
        let appKitPrimary = DisplayTopology.cgRectToWindowLocal(
            cgPrimary,
            windowFrame: CGRect(x: 0, y: 0, width: 1920, height: primaryHeight),
            primaryHeight: primaryHeight
        )
        let backPrimary = DisplayTopology.appKitRectToCG(appKitPrimary, primaryHeight: primaryHeight)
        XCTAssertEqual(backPrimary.origin.x, cgPrimary.origin.x, accuracy: 0.5)
        XCTAssertEqual(backPrimary.origin.y, cgPrimary.origin.y, accuracy: 0.5)
        XCTAssertEqual(backPrimary.width, cgPrimary.width, accuracy: 0.5)
        XCTAssertEqual(backPrimary.height, cgPrimary.height, accuracy: 0.5)

        // Secondary offset display reticle conversion (previously broken when ignoring windowFrame.origin)
        let secondaryFrame = CGRect(x: 1920, y: 0, width: 2560, height: 1440)
        let cgTarget = CGRect(x: 2020, y: 120, width: 140, height: 36)
        let localRect = OverlayReticleWindow.convertCGRectForReticle(
            cgTarget,
            windowFrame: secondaryFrame,
            primaryHeight: primaryHeight
        )
        XCTAssertEqual(localRect.origin.x, 100, accuracy: 0.5)
        XCTAssertEqual(localRect.origin.y, primaryHeight - 120 - 36, accuracy: 0.5)
        XCTAssertEqual(localRect.width, 140, accuracy: 0.5)
    }

    func testLiveHS27OverlayBoundsAndApprovalModalStateSyncParams() {
        let suiteName = "io.heav3ns.over.cua.tests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let coord = OverlayCoordinator(preferences: OverlayPreferencesStore(defaults: defaults))
        defer { coord.dispose() }

        // 1. Live Pill mode + pending approval automatically syncs real pill CG bounds & approvalModalOpen=true
        coord.panelWindow.showOverlay()
        coord.state.setDeliveryMode(.backgroundStrict)
        coord.state.setCursorMotionStyle(.cometSwoop)
        coord.state.setPendingApproval(OverlayPendingApproval(
            id: "ap-hs27",
            tool: "computer_use",
            reason: "Confirm sensitive click",
            ruleKey: "vault"
        ))

        let params = coord.buildOverlayStateParams()
        XCTAssertEqual(params["mode"] as? String, "awaiting_approval")
        XCTAssertEqual(params["approvalModalOpen"] as? Bool, true)
        XCTAssertEqual(params["deliveryMode"] as? String, "background_strict")
        XCTAssertEqual(params["cursorMotionStyle"] as? String, "comet-swoop")
        let arr = params["overlayBounds"] as? [Double]
        XCTAssertEqual(arr?.count, 4)
        XCTAssertGreaterThan(arr?[2] ?? 0, 200)
        XCTAssertGreaterThan(arr?[3] ?? 0, 30)

        // 2. Hiding the panel & clearing approval emits approvalModalOpen=false and NSNull bounds
        coord.state.setPendingApproval(nil)
        coord.panelWindow.hideOverlay()
        let hiddenParams = coord.buildOverlayStateParams()
        XCTAssertEqual(hiddenParams["approvalModalOpen"] as? Bool, false)
        XCTAssertTrue(hiddenParams["overlayBounds"] is NSNull)
    }

    func testCuaCursorMotion120HzTrajectoriesAreBoundedAndExact() {
        let bounds = CGRect(x: 0, y: 0, width: 1440, height: 900)
        for style in CuaMotionStyle.allCases {
            let traj = CuaCursorMotion.planTrajectory(
                from: CGPoint(x: 40, y: 80),
                to: CGPoint(x: 920, y: 540),
                style: style,
                timing: .fitts,
                displayBounds: bounds
            )
            XCTAssertGreaterThanOrEqual(traj.samples.count, 10)
            XCTAssertEqual(traj.samples.first!.point.x, 40, accuracy: 0.5)
            XCTAssertEqual(traj.samples.first!.point.y, 80, accuracy: 0.5)
            XCTAssertEqual(traj.samples.last!.point.x, 920, accuracy: 0.5)
            XCTAssertEqual(traj.samples.last!.point.y, 540, accuracy: 0.5)
            for s in traj.samples {
                XCTAssertTrue(s.point.x.isFinite && s.point.y.isFinite)
                XCTAssertGreaterThanOrEqual(s.point.x, 0)
                XCTAssertLessThanOrEqual(s.point.x, 1440)
            }
        }
        // NaN inputs fail gracefully into clamped finite coordinates
        let safe = CuaCursorMotion.planTrajectory(
            from: CGPoint(x: CGFloat.nan, y: 0),
            to: CGPoint(x: 9999, y: 9999),
            style: .cometSwoop,
            timing: .native,
            displayBounds: bounds
        )
        XCTAssertEqual(safe.samples.last!.point.x, 1440, accuracy: 0.5)
        XCTAssertEqual(safe.samples.last!.point.y, 900, accuracy: 0.5)
    }

    func testCuaSnapshotCoherenceTokensStaleEvictionRevisionsAndIncrementalDiff() {
        let ledger = CuaSnapshotLedger()
        let el1 = ObservedUIElement(
            id: "btn-save", somId: 1, role: "AXButton", label: "Save", value: "",
            bounds: CGRect(x: 100, y: 200, width: 80, height: 30), enabled: true, focused: false, isSecureField: false
        )
        let scene1 = ObservedDesktopScene(
            appName: "Notes", bundleId: "com.apple.Notes", pid: 55, windowTitle: "Draft",
            windowId: "win-55", resolution: CGSize(width: 1440, height: 900),
            cursor: .zero, elements: [el1], timestampMs: 1000
        )

        let st1 = ledger.record(scene: scene1, sinceLatest: false)
        XCTAssertEqual(st1.snapshotId, "s00000001")
        XCTAssertEqual(st1.elementTokens, ["s00000001:0"])
        XCTAssertEqual(st1.uiTreeRevision, 1)

        // Identical scene preserves uiTreeRevision and produces empty incremental diff
        let st2 = ledger.record(scene: scene1, sinceLatest: true)
        XCTAssertTrue(st2.incremental)
        XCTAssertEqual(st2.uiTreeRevision, 1)
        XCTAssertTrue(st2.changedIndices.isEmpty)
        XCTAssertTrue(st2.removedTokens.isEmpty)

        // Evict s00000001 past LRU cap (8) -> token becomes .stale with currentSnapshots
        for i in 0..<CuaSnapshotLedger.lruCapPerWindow {
            let changedEl = ObservedUIElement(
                id: "btn-save", somId: 1, role: "AXButton", label: "Save-\(i)", value: "",
                bounds: CGRect(x: 100, y: 200, width: 80, height: 30), enabled: true, focused: false, isSecureField: false
            )
            let sc = ObservedDesktopScene(
                appName: "Notes", bundleId: "com.apple.Notes", pid: 55, windowTitle: "Draft",
                windowId: "win-55", resolution: CGSize(width: 1440, height: 900),
                cursor: .zero, elements: [changedEl], timestampMs: UInt64(2000 + i)
            )
            _ = ledger.record(scene: sc, sinceLatest: false)
        }
        if case .stale(let current) = ledger.resolveToken("s00000001:0") {
            XCTAssertFalse(current.isEmpty)
        } else {
            XCTFail("Expected stale token resolution after LRU eviction")
        }
        XCTAssertEqual(ledger.checkRevision(pid: 55, windowId: "win-55", expected: 1), "changed")
    }

    func testDesktopDriverBlindSecretStagedUploadBackgroundStrictAndExtendedActions() throws {
        let driver = MacOSDesktopDriver()
        driver.dryRunMode = true

        // 1. type_blind_secret succeeds with ZERO plaintext echo and enforces submitForbidden
        let secret = "SuperSecret!Pass\nAutoSubmitAttempt"
        let blindRes = driver.execute(request: [
            "action": "type_blind_secret",
            "params": ["text": secret, "submitForbidden": true]
        ])
        XCTAssertEqual(blindRes["ok"] as? Bool, true)
        let blindJson = try JSONSerialization.data(withJSONObject: blindRes)
        let blindStr = String(data: blindJson, encoding: .utf8) ?? ""
        XCTAssertFalse(blindStr.contains("SuperSecret"), "plaintext secret must NEVER appear in response")
        XCTAssertEqual((blindRes["payload"] as? [String: Any])?["zeroPlaintextExposed"] as? Bool, true)

        // 2. attach_staged_document refuses traversal & symlinks, accepts real regular file
        let travRes = driver.execute(request: [
            "action": "attach_staged_document",
            "params": ["stagedPath": "/tmp/../etc/passwd"]
        ])
        XCTAssertEqual(travRes["ok"] as? Bool, false)

        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("cua_upload_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }
        let realFile = tmpDir.appendingPathComponent("doc.pdf")
        try Data("pdf-bytes".utf8).write(to: realFile)
        let symFile = tmpDir.appendingPathComponent("link.pdf")
        try FileManager.default.createSymbolicLink(at: symFile, withDestinationURL: realFile)

        let symRes = driver.execute(request: [
            "action": "attach_staged_document",
            "params": ["stagedPath": symFile.path]
        ])
        XCTAssertEqual(symRes["ok"] as? Bool, false)

        let okUpload = driver.execute(request: [
            "action": "attach_staged_document",
            "params": ["stagedPath": realFile.path]
        ])
        XCTAssertEqual(okUpload["ok"] as? Bool, true)

        // 3. background_strict desktop target is refused with escalation guidance
        let bgRefuse = driver.execute(request: [
            "action": "click",
            "params": ["delivery_mode": "background_strict", "target": ["kind": "desktop"], "x": 100, "y": 100]
        ])
        XCTAssertEqual(bgRefuse["ok"] as? Bool, false)
        XCTAssertTrue((bgRefuse["error"] as? String ?? "").contains("background_unavailable"))

        // 4. Native AX window controls, menus, mouse edges, and verify_state work cleanly in dry-run
        for act in ["window_minimize", "window_maximize", "window_restore", "window_move", "window_resize", "window_close", "focus_window", "middle_click", "mouse_down", "mouse_up"] {
            let res = driver.execute(request: ["action": act, "params": ["x": 50, "y": 60, "width": 800, "height": 600]])
            XCTAssertEqual(res["ok"] as? Bool, true, "expected \(act) to succeed")
        }
        let menuRes = driver.execute(request: ["action": "invoke_menu", "params": ["path": ["File", "Save"]]])
        XCTAssertEqual(menuRes["ok"] as? Bool, true)

        // 5. verify_state respects Human Override abort immediately
        driver.shouldAbortBatch = { true }
        let abortedVerify = driver.execute(request: [
            "action": "verify_state",
            "params": ["expect": [["window": ["title_contains": "Never"]]], "timeout_ms": 1000]
        ])
        XCTAssertEqual(abortedVerify["ok"] as? Bool, false)
        XCTAssertTrue((abortedVerify["error"] as? String ?? "").contains("human_has_control"))
    }

    func testOverlayErgonomicsOverrideBannerVisionSearchAndPreferencesPersistence() {
        let store = OverlayStateStore()
        let hud = OverlayHUDContentView()

        // 1. Human Override surfaces prominent inline Resume banner
        store.setHumanOverride(active: true, reason: "physical_mouse_takeover")
        hud.apply(state: store)
        XCTAssertFalse(hud.overrideBannerCard.isHidden)
        XCTAssertTrue(hud.overrideBannerLabel.stringValue.contains("physical mouse takeover"))

        store.setHumanOverride(active: false, reason: nil)
        hud.apply(state: store)
        XCTAssertTrue(hud.overrideBannerCard.isHidden)

        // 2. Vision tab AX search filter narrows rendered element list deterministically
        let scene = ObservedDesktopScene(
            appName: "Safari", bundleId: "com.apple.Safari", pid: 77, windowTitle: "Dashboard",
            windowId: "w-77", resolution: CGSize(width: 1440, height: 900), cursor: .zero,
            elements: [
                ObservedUIElement(id: "btn-export", somId: 1, role: "AXButton", label: "Export CSV", value: "", bounds: CGRect(x: 10, y: 10, width: 90, height: 28), enabled: true, focused: false, isSecureField: false),
                ObservedUIElement(id: "txt-search", somId: 2, role: "AXTextField", label: "Search", value: "", bounds: CGRect(x: 120, y: 10, width: 180, height: 28), enabled: true, focused: true, isSecureField: false)
            ],
            timestampMs: 5000
        )
        store.setObservedScene(scene)
        store.setSnapshotTelemetry(snapshotId: "s00000003", revision: 4)
        store.setActiveTab(.vision)
        store.setVisionSearchFilter("Export")
        hud.apply(state: store)
        XCTAssertTrue(hud.visionSummaryLabel.stringValue.contains("1/2 AX"))
        XCTAssertTrue(hud.visionSummaryLabel.stringValue.contains("s00000003 Rev #4"))
        XCTAssertTrue(hud.visionListText.string.contains("Export CSV"))
        XCTAssertFalse(hud.visionListText.string.contains("Search"))

        // 3. Safety tab surfaces HS-27 Guard telemetry + delivery mode + cursor motion style
        store.setOverlayCGBounds(CGRect(x: 300, y: 20, width: 632, height: 492))
        store.setDeliveryMode(.foreground)
        store.setCursorMotionStyle(.magnetic)
        store.setActiveTab(.safety)
        hud.apply(state: store)
        XCTAssertTrue(hud.hs27GuardLabel.stringValue.contains("Bounds Synced [300,20 632×492]"))
        XCTAssertTrue(hud.hs27GuardLabel.stringValue.contains("Foreground"))

        // 4. Preferences store persists deliveryModeRaw & cursorMotionStyleRaw
        let suiteName = "io.heav3ns.over.prefs.cua.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let prefStore = OverlayPreferencesStore(defaults: defaults)
        var prefs = prefStore.load()
        prefs.deliveryModeRaw = CuaDeliveryMode.backgroundStrict.rawValue
        prefs.cursorMotionStyleRaw = CuaMotionStyle.springSettle.rawValue
        prefStore.save(prefs)
        let reloaded = prefStore.load()
        XCTAssertEqual(reloaded.deliveryModeRaw, "background_strict")
        XCTAssertEqual(reloaded.cursorMotionStyleRaw, "spring-settle")

        store.dispose()
    }

    func testPass2DefenseInDepthHS27BatchGuardInputAdmissionElectronOptInAndSlashCommands() {
        // 1. Swift defense-in-depth HS-27 blocks execute_batch self-click & approval-modal Return arrays
        let driver = MacOSDesktopDriver()
        driver.dryRunMode = true
        driver.activeOverlayCGBounds = { CGRect(x: 400, y: 10, width: 632, height: 492) }
        driver.isApprovalModalOpen = { true }

        let batchSelfClick = driver.execute(request: [
            "action": "execute_batch",
            "params": ["actions": [["type": "click", "x": 500, "y": 80]]]
        ])
        XCTAssertEqual(batchSelfClick["ok"] as? Bool, false)
        XCTAssertTrue((batchSelfClick["error"] as? String ?? "").contains("OVERLAY_SELF_CLICK_BLOCKED"))

        let batchReturn = driver.execute(request: [
            "action": "execute_batch",
            "params": ["actions": [["type": "keypress", "keys": ["Return"]]]]
        ])
        XCTAssertEqual(batchReturn["ok"] as? Bool, false)
        XCTAssertTrue((batchReturn["error"] as? String ?? "").contains("APPROVAL_MODAL_SYNTHETIC_CONFIRM_BLOCKED"))

        // 2. Stale element_token is rejected on type/fill too (not just click)
        driver.isApprovalModalOpen = { false }
        let staleType = driver.execute(request: [
            "action": "fill",
            "params": ["element_token": "sdeadbeef:0", "text": "hello"]
        ])
        XCTAssertEqual(staleType["ok"] as? Bool, false)
        XCTAssertTrue((staleType["error"] as? String ?? "").contains("invalid_element_token"))

        // 3. Per-PID InputAdmission prevents concurrent interleaving on same PID
        let admission = CuaInputAdmission()
        XCTAssertTrue(admission.tryAcquire(pid: 88))
        XCTAssertFalse(admission.tryAcquire(pid: 88))
        XCTAssertTrue(admission.tryAcquire(pid: 89))
        admission.release(pid: 88)
        XCTAssertTrue(admission.tryAcquire(pid: 88))
        admission.release(pid: 88)
        admission.release(pid: 89)

        // 4. Chromium/Electron Accessibility opt-in classifier
        XCTAssertTrue(MacOSAccessibilityObserver.requiresEnhancedAccessibilityOptIn(bundleId: "com.google.Chrome"))
        XCTAssertTrue(MacOSAccessibilityObserver.requiresEnhancedAccessibilityOptIn(bundleId: "com.microsoft.VSCode"))
        XCTAssertTrue(MacOSAccessibilityObserver.requiresEnhancedAccessibilityOptIn(bundleId: "com.figma.Desktop"))
        XCTAssertFalse(MacOSAccessibilityObserver.requiresEnhancedAccessibilityOptIn(bundleId: "com.apple.Safari"))

        // 5. Local 0ms slash commands, Vision spotlight + token, Phase progress bar, & Privacy Shield picker
        let suiteName = "io.heav3ns.over.pass2.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let coord = OverlayCoordinator(preferences: OverlayPreferencesStore(defaults: defaults))
        defer { coord.dispose() }

        XCTAssertTrue(coord.handleLocalSlashCommand("/fg"))
        XCTAssertEqual(coord.state.deliveryMode, .foreground)
        XCTAssertTrue(coord.handleLocalSlashCommand("/bg"))
        XCTAssertEqual(coord.state.deliveryMode, .backgroundPreferred)
        XCTAssertTrue(coord.handleLocalSlashCommand("/safety"))
        XCTAssertEqual(coord.state.activeTab, .safety)
        XCTAssertFalse(coord.handleLocalSlashCommand("regular instruction"))

        let hud = OverlayHUDContentView()
        let store = OverlayStateStore()
        var spotlightedId: String?
        var removedShield: String?
        hud.onHighlightVisionElement = { spotlightedId = $0.id }
        hud.onRemoveShieldedApp = { removedShield = $0 }

        let scene = ObservedDesktopScene(
            appName: "Chrome", bundleId: "com.google.Chrome", pid: 90, windowTitle: "App",
            windowId: "w-90", resolution: CGSize(width: 1440, height: 900), cursor: .zero,
            elements: [
                ObservedUIElement(id: "btn-deploy", somId: 1, role: "AXButton", label: "Deploy", value: "", bounds: CGRect(x: 50, y: 50, width: 100, height: 30), enabled: true, focused: false, isSecureField: false)
            ],
            timestampMs: 9000,
            elementsComplete: true
        )
        store.setObservedScene(scene)
        store.setSnapshotTelemetry(snapshotId: "s00000009", revision: 2)
        store.setActiveTab(.vision)
        hud.apply(state: store)
        XCTAssertTrue(hud.visionListText.string.contains("[s00000009:0]"))
        hud.handleSpotlightTopVisionMatch()
        XCTAssertEqual(spotlightedId, "btn-deploy")

        // Phase progress bar reflects passedCount / phases.count
        store.setActivePhasePlan(OverlayPhasePlanState(
            planId: "p-1",
            goal: "Ship",
            phases: [
                OverlayPhaseItem(id: "phase-1", title: "Observe", status: "passed", passNumber: 1, maxPasses: 2),
                OverlayPhaseItem(id: "phase-2", title: "Act", status: "active", passNumber: 1, maxPasses: 3)
            ],
            totalPassesExecuted: 1
        ))
        store.setActiveTab(.operate)
        hud.apply(state: store)
        XCTAssertEqual(hud.phaseProgressBar.doubleValue, 50.0, accuracy: 0.5)

        // Targeted Privacy Shield picker removes selected app
        store.setPrivacyShield(enabled: true, apps: ["1Password", "Signal"])
        store.setActiveTab(.safety)
        hud.apply(state: store)
        hud.shieldedAppPopup.selectItem(withTitle: "Signal")
        hud.handleRemoveSelectedShieldApp()
        XCTAssertEqual(removedShield, "Signal")

        store.dispose()
    }

    func testPass3VisualPerceptionFallbackAndHandsFreeVerifyPhaseVoiceCommand() {
        // 1. Native CoreGraphics/RGBA visual SoM detector finds high-contrast controls on zero-AX Canvas buffers
        let w = 160
        let h = 120
        var rgba = [UInt8](repeating: 245, count: w * h * 4)
        for i in stride(from: 3, to: rgba.count, by: 4) { rgba[i] = 255 }

        func paintBox(_ x0: Int, _ y0: Int, _ bw: Int, _ bh: Int, fill: [UInt8]) {
            for y in y0..<min(h, y0 + bh) {
                for x in x0..<min(w, x0 + bw) {
                    let edge = (x == x0 || y == y0 || x == x0 + bw - 1 || y == y0 + bh - 1)
                    let off = (y * w + x) * 4
                    let c: [UInt8] = edge ? [15, 15, 15, 255] : fill
                    rgba[off] = c[0]; rgba[off + 1] = c[1]; rgba[off + 2] = c[2]; rgba[off + 3] = c[3]
                }
            }
        }
        paintBox(16, 16, 112, 24, fill: [255, 255, 255, 255]) // Wide text bar
        paintBox(16, 64, 32, 32, fill: [55, 105, 210, 255])  // Square button/icon

        let detected = CuaVisualPerception.detectElements(rgba: rgba, width: w, height: h)
        XCTAssertGreaterThanOrEqual(detected.count, 2)
        XCTAssertEqual(detected.first?.somId, 1)
        XCTAssertTrue(detected.contains(where: { $0.role == "AXVisualText" }))
        XCTAssertTrue(detected.contains(where: { $0.role == "AXVisualControl" }))

        // 2. Hands-Free voice parser recognizes auto-roll phase verification command
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("Hey Heavens, verify phase"), .verifyPhase)
        XCTAssertEqual(HandsFreeVoiceController.parseLocalCommand("next phase"), .verifyPhase)
    }

    func testPass4ZeroTrustPrivacyShieldBlocksInputAndClipboardExfiltration() {
        let shield = PrivacyShieldStore()
        let observer = MacOSAccessibilityObserver(privacyShield: shield)
        let driver = MacOSDesktopDriver(observer: observer)
        driver.dryRunMode = true

        // When 1Password is frontmost, ALL input, batch, AND clipboard exfil MUST fail closed!
        observer.testFrontmostAppOverride = (name: "1Password", bundleId: "com.1password.1password")
        for req: [String: Any] in [
            ["action": "click", "params": ["x": 100, "y": 100]],
            ["action": "type", "params": ["text": "test"]],
            ["action": "keypress", "params": ["keys": ["CMD", "C"]]],
            ["action": "clipboard_read", "params": [:]],
            ["action": "clipboard_write", "params": ["text": "x"]],
            ["action": "paste_text", "params": ["text": "x"]],
            ["action": "execute_batch", "params": ["actions": [["type": "click", "x": 50, "y": 50]]]]
        ] {
            let res = driver.execute(request: req)
            XCTAssertEqual(res["ok"] as? Bool, false, "expected Privacy Shield to block \(req["action"] ?? "")")
            XCTAssertTrue(
                (res["error"] as? String ?? "").contains("PRIVACY_SHIELD_ACTIVE_BLOCKED"),
                "unexpected error for \(req["action"] ?? ""): \(res["error"] ?? "")"
            )
        }

        // Switching focus to an unshielded app (Safari) immediately restores normal operation
        observer.testFrontmostAppOverride = (name: "Safari", bundleId: "com.apple.Safari")
        let okClick = driver.execute(request: ["action": "click", "params": ["x": 100, "y": 100]])
        XCTAssertEqual(okClick["ok"] as? Bool, true)
    }

    func testPass5CuaContextBridgeSummaryFormattingAndSlashCommands() {
        let contextPayload: [String: Any] = [
            "scopeKey": "project:apollo",
            "sessionBridge": [
                "chainValid": true,
                "dedupHitsSaved": 3,
                "activeFactsCount": 4,
                "settledClaims": 2,
                "finalizedClaims": 2,
                "finalitySealHash": "abcdef0123456789abcdef"
            ]
        ]
        let summary = OverlayStateStore.formatCuaSessionSummary(from: contextPayload)
        XCTAssertTrue(summary.contains("project:apollo"))
        XCTAssertTrue(summary.contains("Chain ✓"))
        XCTAssertTrue(summary.contains("Dedup:3"))
        XCTAssertTrue(summary.contains("Seal:abcdef0123"))

        let store = OverlayStateStore()
        store.setCuaSessionSummary(summary)
        XCTAssertTrue(store.formattedAuditTrace().contains("Seal:abcdef0123"))

        let suiteName = "io.heav3ns.over.pass5.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let coord = OverlayCoordinator(preferences: OverlayPreferencesStore(defaults: defaults))
        defer { coord.dispose() }
        XCTAssertTrue(coord.handleLocalSlashCommand("/context"))
        XCTAssertEqual(coord.state.activeTab, .safety)
        XCTAssertTrue(coord.handleLocalSlashCommand("/reconcile"))
        XCTAssertTrue(coord.handleLocalSlashCommand("/finalize"))
    }

    func testPass6LiveCuaEventRoutingFooterBadgeAndHelpSlashCommand() {
        let suiteName = "io.heav3ns.over.pass6.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let coord = OverlayCoordinator(preferences: OverlayPreferencesStore(defaults: defaults))
        defer { coord.dispose() }

        XCTAssertTrue(coord.handleLocalSlashCommand("/help"))
        XCTAssertTrue(coord.handleLocalSlashCommand("/dedup"))
        XCTAssertTrue(coord.state.transcript.contains { $0.text.contains("/reconcile") })

        // Real-time cua.finalized runtime event immediately updates state & footer badge!
        coord.handleRuntimeEvent([
            "type": "cua.finalized",
            "payload": [
                "scopeKey": "project:zenith",
                "chainValid": true,
                "dedupHitsSaved": 5,
                "activeFactsCount": 3,
                "finalizedClaimsCount": 2,
                "finalitySealHash": "deadbeef12345678"
            ]
        ])
        XCTAssertTrue(coord.state.cuaSessionSummary.contains("project:zenith"))
        XCTAssertTrue(coord.state.cuaFooterBadge.contains("Seal:deadbeef"))
    }

    func testPass24AltShortcutsModifiedGesturesElementDragAndPageIdentityFence() {
        let driver = MacOSDesktopDriver()
        driver.dryRunMode = true

        // 1. Alt & punctuation keyboard shortcuts parse strictly; unknown modifiers refuse explicitly
        for spec in ["Alt+a", "Option+Left", "Alt+Backspace", "Alt+[", "Alt+F4", "Cmd+Shift+G"] {
            let res = MacOSDesktopDriver.parseKeyChordStrict(spec)
            switch res {
            case .success(let parsed):
                XCTAssertNotNil(MacOSDesktopDriver.virtualKeyCode(for: parsed.key))
                if spec.lowercased().hasPrefix("alt") || spec.lowercased().hasPrefix("option") {
                    XCTAssertTrue(parsed.modifiers.contains(.maskAlternate))
                    XCTAssertTrue(MacOSDesktopDriver.modifierVirtualKeyCodes(for: parsed.modifiers).contains(CGKeyCode(0x3A)))
                }
            case .failure(let err):
                XCTFail("Expected valid chord for \(spec), got \(err)")
            }
        }
        let badKey = driver.execute(request: ["action": "keypress", "params": ["keys": "Hyper+a"]])
        XCTAssertEqual(badKey["ok"] as? Bool, false)
        XCTAssertTrue((badKey["error"] as? String ?? "").contains("MODIFIER_UNSUPPORTED"))

        // 2. Modified mouse gestures refuse explicitly in background_strict (zero silent downgrade)
        let badModClick = driver.execute(request: [
            "action": "click",
            "params": ["x": 200, "y": 200, "modifiers": ["alt", "shift"], "delivery_mode": "background_strict"]
        ])
        XCTAssertEqual(badModClick["ok"] as? Bool, false)
        XCTAssertTrue((badModClick["error"] as? String ?? "").contains("MODIFIED_GESTURE_UNSUPPORTED"))

        // 3. Unknown mouse modifier refuses explicitly
        let unknownMod = driver.execute(request: [
            "action": "click",
            "params": ["x": 200, "y": 200, "modifiers": ["bogus"]]
        ])
        XCTAssertEqual(unknownMod["ok"] as? Bool, false)
        XCTAssertTrue((unknownMod["error"] as? String ?? "").contains("MODIFIER_UNSUPPORTED"))

        // 4. Drag generates smooth breakaway + minimum-jerk waypoints with modifier flags preserved
        let dragRes = driver.execute(request: [
            "action": "drag",
            "params": ["from": [100, 120], "to": [520, 340], "modifiers": ["alt"]]
        ])
        XCTAssertEqual(dragRes["ok"] as? Bool, true)
        let dragPayload = dragRes["payload"] as? [String: Any]
        XCTAssertGreaterThanOrEqual(dragPayload?["waypoints"] as? Int ?? 0, 10)
        XCTAssertEqual(dragPayload?["modifiersRaw"] as? UInt64, CGEventFlags.maskAlternate.rawValue)

        // 5. Modified scroll preserves Option modifier flags; unknown scroll modifier refuses explicitly
        let modScroll = driver.execute(request: [
            "action": "scroll",
            "params": ["direction": "down", "amount": 3, "modifiers": ["option"]]
        ])
        XCTAssertEqual(modScroll["ok"] as? Bool, true)
        XCTAssertEqual((modScroll["payload"] as? [String: Any])?["modifiersRaw"] as? UInt64, CGEventFlags.maskAlternate.rawValue)

        let badModScroll = driver.execute(request: [
            "action": "scroll",
            "params": ["direction": "down", "amount": 3, "modifiers": ["bogus_mod"]]
        ])
        XCTAssertEqual(badModScroll["ok"] as? Bool, false)
        XCTAssertTrue((badModScroll["error"] as? String ?? "").contains("MODIFIER_UNSUPPORTED"))

        // 6. Window/Page identity revalidation blocks wrong-app/wrong-window drift
        let drifted = driver.execute(request: [
            "action": "click",
            "params": ["x": 150, "y": 150, "expected_app": "NonexistentDriftedBrowserApp"]
        ])
        XCTAssertEqual(drifted["ok"] as? Bool, false)
        XCTAssertTrue((drifted["error"] as? String ?? "").contains("PAGE_IDENTITY_CHANGED"))
    }

    func testPass24DirectHudCommandsAndDenialCorrectionSafetyParity() {
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Switch to Budget tab"), .eligible(label: "switch_tab:budget"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Next tab."), .eligible(label: "next_tab"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Uh, switch to the Q4 Budget tab."), .eligible(label: "switch_tab:q4 budget"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Hey heavens, previous tab."), .eligible(label: "previous_tab"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Um, reload page!"), .eligible(label: "history:reload"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Open new tab."), .eligible(label: "new_tab"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Reopen closed tab."), .eligible(label: "reopen_closed_tab"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Go to 2nd tab."), .eligible(label: "switch_tab_index:2"))
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Focus Chrome."), .eligible(label: "focus_app:Google Chrome"))
        // Legitimate tab named "Stop Loss" MUST still match (clause-aware guard!)
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Switch to Stop Loss tab."), .eligible(label: "switch_tab:stop loss"))

        for unsafeInput in [
            "Don't switch to Budget tab.",
            "Don't switch to Stop Loss tab.",
            "No, stay on this tab.",
            "Actually never mind, next tab.",
            "Wait, scratch that, switch to Settings tab.",
            "Hey heavens, cancel next tab."
        ] {
            if case .refusedSafetyGuard = HandsFreeVoiceController.classifyDirectHudCommand(unsafeInput) {
                // expected
            } else {
                XCTFail("Expected safety refusal for: \(unsafeInput)")
            }
        }
        XCTAssertEqual(HandsFreeVoiceController.classifyDirectHudCommand("Switch to Budget tab and export Q4 CSV"), .notEligible)
        XCTAssertNotNil(MacOSDesktopDriver.makePrivateEventSource())
        let n1 = MacOSDesktopDriver.allocateMouseEventNumber()
        let n2 = MacOSDesktopDriver.allocateMouseEventNumber()
        XCTAssertEqual(n2, n1 + 1)

        // Live E4 macOS WindowServer CGEventTap loopback proof (zero side effects; respects TCC!)
        let tcc = MacOSDesktopDriver.probeTccPreflight()
        XCTAssertNotNil(tcc["accessibilityTrusted"])
        let zeroTcc = tcc["zeroTccCapabilities"] as? [String] ?? []
        XCTAssertTrue(zeroTcc.contains("chrome_cdp_browser_automation"))
        let tccRefusal = MacOSDesktopDriver.tccRefusalResponse(for: "click")
        XCTAssertEqual((tccRefusal["payload"] as? [String: Any])?["settingsDeepLink"] as? String, "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        let partialSnap = MacOSPermissionsSnapshot(accessibility: .granted, inputMonitoring: .denied, screenRecording: .denied, microphone: .granted, speechRecognition: .granted)
        XCTAssertEqual(partialSnap.nextMissingDesktopPermissionKey, "input_monitoring")
        let allSnap = MacOSPermissionsSnapshot(accessibility: .granted, inputMonitoring: .granted, screenRecording: .granted, microphone: .granted, speechRecognition: .granted)
        XCTAssertNil(allSnap.nextMissingDesktopPermissionKey)
        if (tcc["readyForWindowServerLoopback"] as? Bool) == true {
            let probe = MacOSDesktopDriver.runWindowServerLoopbackProbe()
            XCTAssertEqual(probe["windowServerLoopbackVerified"] as? Bool, true, "Live macOS WindowServer tap loopback failed: \(probe)")
            XCTAssertEqual(probe["doubleClickAltShiftVerified"] as? Bool, true)
            XCTAssertEqual(probe["altLeftShortcutVerified"] as? Bool, true)
            XCTAssertEqual(probe["flagsChangedTransitionsVerified"] as? Bool, true)
            XCTAssertEqual(probe["dragCorrelatedEventNumberVerified"] as? Bool, true)
            XCTAssertEqual(probe["modifiedSmoothScrollVerified"] as? Bool, true)
        }
    }
}
