// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

final class OverlayPresenceAndFocusTests: XCTestCase {

    func testExternalPresenceMonitorDecodesValidatesStalenessDeadPidAndWritesOverrideAndBounds() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("heav3ns-presence-swift-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let monitor = ExternalCuaPresenceMonitor(presenceDirectory: dir)
        let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
        let liveSnap = ExternalCuaPresenceSnapshot(
            version: 1,
            seq: 7,
            pid: getpid(),
            source: "mcp",
            active: true,
            agentId: "desktop-automator",
            agentName: "Desktop Automator",
            phase: "acting",
            targetApp: "Google Chrome",
            targetWindow: "Store settings - Google Play Console",
            targetWindowBounds: [40, 60, 1360, 820],
            actionKind: "click",
            actionTitle: "Clicking 'Edit'",
            actionDetail: "App category",
            cursorPoint: [512, 340],
            targetBounds: [480, 322, 64, 36],
            stepIndex: 4,
            startedAtMs: nowMs - 8_000,
            updatedAtMs: nowMs,
            lastSyntheticActionMs: nowMs,
            recentSteps: [
                ExternalCuaPresenceStep(seq: 6, kind: "snapshot", title: "Reading 64 controls", detail: "Store settings", targetApp: "Google Chrome", atMs: nowMs - 2_000),
                ExternalCuaPresenceStep(seq: 7, kind: "click", title: "Clicking 'Edit'", detail: "App category", targetApp: "Google Chrome", atMs: nowMs)
            ]
        )
        try JSONEncoder().encode(liveSnap).write(to: monitor.presenceFileURL)

        let decoded = monitor.readValidatedPresence(nowMs: nowMs, checkPidAlive: true)
        XCTAssertEqual(decoded, liveSnap)
        XCTAssertEqual(decoded?.cgCursorPoint, CGPoint(x: 512, y: 340))
        XCTAssertEqual(decoded?.cgWindowBounds, CGRect(x: 40, y: 60, width: 1360, height: 820))

        // Stale active presence (>25s) must auto-expire so ghost overlays are impossible
        XCTAssertNil(monitor.readValidatedPresence(nowMs: nowMs + 30_000, checkPidAlive: true))

        // Dead PID must auto-expire immediately
        let deadSnap = ExternalCuaPresenceSnapshot(
            version: 1, seq: 8, pid: 999_999, source: "mcp", active: true,
            agentId: "desktop-automator", agentName: "Desktop Automator", phase: "acting",
            targetApp: "Google Chrome", targetWindow: "", targetWindowBounds: nil,
            actionKind: "click", actionTitle: "Clicking", actionDetail: "",
            cursorPoint: nil, targetBounds: nil, stepIndex: 1,
            startedAtMs: nowMs, updatedAtMs: nowMs, lastSyntheticActionMs: nowMs, recentSteps: []
        )
        try JSONEncoder().encode(deadSnap).write(to: monitor.presenceFileURL)
        XCTAssertNil(monitor.readValidatedPresence(nowMs: nowMs, checkPidAlive: true))

        // Bidirectional override & HS-27 bounds files write atomically
        monitor.writeHumanOverride(active: true, reason: "pill_take_over")
        let ovJson = try JSONSerialization.jsonObject(with: Data(contentsOf: monitor.overrideFileURL)) as? [String: Any]
        XCTAssertEqual(ovJson?["active"] as? Bool, true)
        XCTAssertEqual(ovJson?["reason"] as? String, "pill_take_over")

        monitor.writeOverlayBounds(CGRect(x: 480, y: 14, width: 492, height: 68))
        let bJson = try JSONSerialization.jsonObject(with: Data(contentsOf: monitor.boundsFileURL)) as? [String: Any]
        let rectArr = bJson?["bounds"] as? [Double]
        XCTAssertEqual(rectArr, [480, 14, 492, 68])
        monitor.dispose()
    }

    func testStateStoreReassuranceHeadlinesFocusModesAndPillMorph() {
        let store = OverlayStateStore()
        XCTAssertEqual(store.focusScreenMode, .edgeGlow)
        store.cycleFocusScreenMode()
        XCTAssertEqual(store.focusScreenMode, .spotlight)
        store.cycleFocusScreenMode()
        XCTAssertEqual(store.focusScreenMode, .minimal)
        store.cycleFocusScreenMode()
        XCTAssertEqual(store.focusScreenMode, .edgeGlow)

        let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
        let ext = ExternalCuaPresenceSnapshot(
            version: 1, seq: 3, pid: getpid(), source: "mcp", active: true,
            agentId: "desktop-automator", agentName: "Desktop Automator", phase: "typing",
            targetApp: "Google Chrome", targetWindow: "Store settings",
            targetWindowBounds: [0, 40, 1440, 860],
            actionKind: "fill", actionTitle: "Typing into 'Email address'", actionDetail: "26 chars",
            cursorPoint: [600, 420], targetBounds: [500, 400, 200, 40],
            stepIndex: 3, startedAtMs: nowMs - 5_000, updatedAtMs: nowMs,
            lastSyntheticActionMs: nowMs,
            recentSteps: [
                ExternalCuaPresenceStep(seq: 2, kind: "snapshot", title: "Reading 64 controls", detail: "", targetApp: "Google Chrome", atMs: nowMs - 2_000),
                ExternalCuaPresenceStep(seq: 3, kind: "fill", title: "Typing into 'Email address'", detail: "26 chars", targetApp: "Google Chrome", atMs: nowMs)
            ]
        )
        store.setExternalPresence(ext)
        XCTAssertTrue(store.isAnyAgentControlling)
        XCTAssertTrue(store.shouldShowReassuranceStrip)
        XCTAssertEqual(store.activeAgentDisplayName, "Desktop Automator")
        XCTAssertEqual(store.activeControlSourceBadge, "MCP")
        XCTAssertEqual(store.pillHeadline, "Desktop Automator · Typing into 'Email address'")
        XCTAssertTrue(store.reassuranceSecondaryLine.contains("Google Chrome"))
        XCTAssertTrue(store.reassuranceSecondaryLine.contains("Prev: Reading 64 controls"))
        XCTAssertTrue(store.reassuranceSecondaryLine.contains("Esc×2 to take over"))

        // Human Override takes precedence immediately even over active MCP presence
        store.setHumanOverride(active: true, reason: "escape_panic_stop")
        XCTAssertFalse(store.isAnyAgentControlling)
        XCTAssertEqual(store.pillHeadline, "Paused · You have control")
        XCTAssertTrue(store.reassuranceSecondaryLine.contains("You have control"))

        // Panel & Studio View render without crashes across states
        let panel = OverlayPanelWindow()
        panel.apply(state: store)
        XCTAssertTrue(panel.isPillViewMounted)
        panel.dispose()

        let studio = HomeOverlayStudioView(frame: NSRect(x: 0, y: 0, width: 900, height: 680))
        studio.apply(coordinator: nil, kanban: .empty)
        studio.dispose()
        store.dispose()
    }

    func testMissingFieldPromptDecodesMorphsPillAndWritesAtomicReply() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("heav3ns-field-prompt-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let monitor = ExternalCuaPresenceMonitor(presenceDirectory: dir)
        let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
        let prompt = ExternalMissingFieldPrompt(
            version: 1,
            requestId: "fld-101",
            pid: getpid(),
            domain: "play.google.com",
            targetApp: "Google Chrome",
            canonicalKey: "contact_phone",
            label: "Phone number",
            sensitivity: "pii_vault",
            storageNote: "Encrypted in Keychain Vault (agent fills blindly)",
            question: "play.google.com asks for Phone number.",
            required: true,
            scope: "workspace",
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 180_000
        )
        try JSONEncoder().encode(prompt).write(to: monitor.fieldPromptFileURL)
        let loaded = monitor.readValidatedFieldPrompt(nowMs: nowMs, checkPidAlive: true)
        XCTAssertEqual(loaded, prompt)
        XCTAssertFalse(prompt.isMaskedSecret)
        // Must remain valid well past the old 95s cutoff when Rust's 180s deadline is active
        XCTAssertNotNil(monitor.readValidatedFieldPrompt(nowMs: nowMs + 150_000, checkPidAlive: true))
        XCTAssertNil(monitor.readValidatedFieldPrompt(nowMs: nowMs + 190_000, checkPidAlive: true))
        XCTAssertEqual(prompt.remainingSeconds(nowMs: nowMs + 60_000), 120)

        monitor.writeMissingFieldActivity(requestId: "fld-101", userTyping: true, extendMs: 120_000)
        let actJson = try JSONSerialization.jsonObject(with: Data(contentsOf: monitor.fieldActivityFileURL)) as? [String: Any]
        XCTAssertEqual(actJson?["requestId"] as? String, "fld-101")
        XCTAssertEqual(actJson?["userTyping"] as? Bool, true)
        XCTAssertEqual(actJson?["extendMs"] as? UInt64, 120_000)

        monitor.writeMissingFieldReply(requestId: "fld-101", provided: true, skipped: false, value: "+1-555-0100", scope: "workspace")
        let replyJson = try JSONSerialization.jsonObject(with: Data(contentsOf: monitor.fieldReplyFileURL)) as? [String: Any]
        XCTAssertEqual(replyJson?["requestId"] as? String, "fld-101")
        XCTAssertEqual(replyJson?["provided"] as? Bool, true)

        let store = OverlayStateStore()
        store.setPendingFieldPrompt(prompt)
        let panel = OverlayPanelWindow()
        panel.apply(state: store)
        XCTAssertTrue(panel.isPillViewMounted)
        panel.dispose()
        store.dispose()
        monitor.dispose()
    }

    func testOverlayBannerNeverExceedsScreenBoundsAndClarifiesStandbyPurpose() {
        let store = OverlayStateStore()
        // Compressed / standby mode must clearly communicate purpose and shortcuts
        XCTAssertTrue(store.shouldShowReassuranceStrip)
        XCTAssertEqual(store.pillRoleBadgeText, "AGENT OVERLAY")
        XCTAssertTrue(store.reassuranceSecondaryLine.contains("⌥Space"))

        // Narrow display clamping guarantees zero off-screen horizontal overflow
        let narrowScreen = NSRect(x: 0, y: 0, width: 420, height: 640)
        let clamped = OverlayPanelWindow.clampedMorphFrame(
            currentFrame: NSRect(x: 100, y: 500, width: 1200, height: 220),
            targetSize: NSSize(width: 900, height: 260),
            anchor: .topCenter,
            visibleFrame: narrowScreen,
            preserveDraggedOrigin: false
        )
        XCTAssertLessThanOrEqual(clamped.width, narrowScreen.width - 28)
        XCTAssertGreaterThanOrEqual(clamped.minX, narrowScreen.minX + 14)
        XCTAssertLessThanOrEqual(clamped.maxX, narrowScreen.maxX - 14)

        // Long 6-bullet IARC prompt must wrap cleanly and stay strictly inside screen bounds
        let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
        let hugeQuestion = String(repeating: "Are playable or PvP characters human, even if anime-stylized? Is combat shown from a distance or close-up? ", count: 6)
        let longPrompt = ExternalMissingFieldPrompt(
            version: 1,
            requestId: "fld-long",
            pid: getpid(),
            domain: "play.google.com",
            targetApp: "Google Chrome",
            canonicalKey: "iarc_details",
            label: "IARC Content Rating Questionnaire Multi-Part Follow-Up Details For HEAV3NS",
            sensitivity: "knowledge_pool",
            storageNote: "Saved to Workspace Knowledge Pool for future forms",
            question: hugeQuestion,
            required: true,
            scope: "workspace",
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 180_000
        )
        store.setPendingFieldPrompt(longPrompt)
        XCTAssertEqual(store.pillRoleBadgeText, "PAUSED · INPUT")
        XCTAssertTrue(store.isAwaitingUserFieldInput)

        let panel = OverlayPanelWindow()
        panel.apply(state: store)
        panel.panel.layoutIfNeeded()
        let screenWidth = (panel.panel.screen ?? NSScreen.main)?.visibleFrame.width ?? 1440
        XCTAssertLessThanOrEqual(panel.panel.frame.width, min(520, screenWidth - 28) + 1)
        XCTAssertLessThanOrEqual(panel.panel.frame.height, 260)
        panel.dispose()
        store.dispose()
    }

    func testSmoothScrollPulsesAndNaturalCursorFlightConserveExactPixelsAndEasing() {
        XCTAssertTrue(CuaCursorMotion.planSmoothScrollPulses(deltaX: 0, deltaY: 0).isEmpty)
        let pulses = CuaCursorMotion.planSmoothScrollPulses(deltaX: 80, deltaY: -620)
        XCTAssertGreaterThanOrEqual(pulses.count, 12)
        XCTAssertLessThanOrEqual(pulses.count, 24)
        XCTAssertEqual(pulses.first?.phase, 1) // Began
        XCTAssertEqual(pulses.last?.phase, 4)  // Ended
        XCTAssertEqual(pulses.reduce(Int32(0)) { $0 + $1.dx }, 80)
        XCTAssertEqual(pulses.reduce(Int32(0)) { $0 + $1.dy }, -620)
        let midMag = abs(pulses[pulses.count / 2].dy)
        XCTAssertGreaterThan(midMag, abs(pulses.first!.dy))
        XCTAssertGreaterThan(midMag, abs(pulses.last!.dy))

        // Distance-adaptive natural flight scales smoothly between micro moves and cross-screen sweeps
        XCTAssertLessThan(CuaCursorMotion.naturalFlightDurationMs(distancePx: 4), 50)
        XCTAssertGreaterThanOrEqual(CuaCursorMotion.naturalFlightDurationMs(distancePx: 120), 65)
        XCTAssertLessThanOrEqual(CuaCursorMotion.naturalFlightDurationMs(distancePx: 1600), 220)
    }

    func testPass20SimulatedCursorWaypointsFocusTrapsAndLegacyV1PresenceCompatibility() throws {
        let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
        // 1. Legacy v1 presence JSON (missing v2 fields) MUST decode cleanly with safe defaults
        let legacyJson = """
        {
          "version": 1, "seq": 1, "pid": \(getpid()), "source": "mcp", "active": true,
          "agentId": "desktop-automator", "agentName": "Desktop Automator", "phase": "acting",
          "targetApp": "Google Chrome", "targetWindow": "Play Console",
          "actionKind": "click", "actionTitle": "Clicking Save", "actionDetail": "button",
          "cursorPoint": [420, 310], "stepIndex": 1, "startedAtMs": \(nowMs),
          "updatedAtMs": \(nowMs), "lastSyntheticActionMs": \(nowMs), "recentSteps": []
        }
        """
        let decodedLegacy = try JSONDecoder().decode(ExternalCuaPresenceSnapshot.self, from: Data(legacyJson.utf8))
        XCTAssertEqual(decodedLegacy.cursorMode, "")
        XCTAssertTrue(decodedLegacy.cursorWaypoints.isEmpty)
        XCTAssertNil(decodedLegacy.focusTrap)
        XCTAssertNil(decodedLegacy.activeFocus)

        // 2. Full v2 presence JSON with simulated cursor waypoints, active keyboard focus ring & focus trap
        let trap = ExternalCuaFocusTrapState(
            active: true,
            kind: "aria_modal",
            label: "Confirm Publish",
            containerBounds: [320, 180, 620, 380],
            trappedElementCount: 5,
            escapeHint: "Interact inside modal or press Esc",
            blockedAttempts: 1,
            focusEscaped: false
        )
        let focusRing = ExternalCuaActiveFocusRing(
            elementId: "confirm-btn",
            role: "button",
            label: "Publish Now",
            bounds: [780, 490, 120, 36],
            inTrap: true
        )
        let wp1 = ExternalCuaCursorWaypoint(seq: 10, point: [220, 180], kind: "click", label: "Edit", atMs: nowMs - 800)
        let wp2 = ExternalCuaCursorWaypoint(seq: 11, point: [840, 508], kind: "click", label: "Publish Now", atMs: nowMs)
        let v2Snap = ExternalCuaPresenceSnapshot(
            version: 2,
            seq: 11,
            pid: getpid(),
            source: "mcp",
            active: true,
            agentId: "desktop-automator",
            agentName: "Desktop Automator",
            phase: "focus_trapped",
            targetApp: "Google Chrome",
            targetWindow: "Release Overview",
            targetWindowBounds: [40, 40, 1360, 840],
            actionKind: "click",
            actionTitle: "Clicking 'Publish Now'",
            actionDetail: "Inside ARIA Modal",
            cursorPoint: [840, 508],
            cursorFromPoint: [220, 180],
            cursorMode: "trapped",
            cursorWaypoints: [wp1, wp2],
            targetBounds: [780, 490, 120, 36],
            activeFocus: focusRing,
            focusTrap: trap,
            sessionContextBadge: "project:release · epoch 5 · dedup 2",
            stepIndex: 5,
            startedAtMs: nowMs - 6_000,
            updatedAtMs: nowMs,
            lastSyntheticActionMs: nowMs,
            recentSteps: []
        )
        let encoded = try JSONEncoder().encode(v2Snap)
        let decodedV2 = try JSONDecoder().decode(ExternalCuaPresenceSnapshot.self, from: encoded)
        XCTAssertEqual(decodedV2, v2Snap)
        XCTAssertEqual(decodedV2.cgCursorFromPoint, CGPoint(x: 220, y: 180))
        XCTAssertEqual(decodedV2.focusTrap?.displayKindTitle, "ARIA MODAL")
        XCTAssertEqual(decodedV2.activeFocus?.cgBounds, CGRect(x: 780, y: 490, width: 120, height: 36))

        // 3. State store surfaces FOCUS TRAPPED badge + trap label in reassurance strip; Reticle renders cleanly
        let store = OverlayStateStore()
        store.setExternalPresence(decodedV2)
        XCTAssertTrue(store.isFocusTrapped)
        XCTAssertEqual(store.pillRoleBadgeText, "FOCUS TRAPPED")
        XCTAssertTrue(store.reassuranceSecondaryLine.contains("ARIA MODAL: Confirm Publish"))

        let reticle = OverlayReticleWindow()
        reticle.setFocusScreen(
            targetWindowCGRect: decodedV2.cgWindowBounds,
            agentName: decodedV2.agentName,
            targetApp: decodedV2.targetApp,
            mode: .edgeGlow,
            humanOverridePaused: false
        )
        reticle.setSessionFocusAndCursorTelemetry(
            focusTrap: decodedV2.focusTrap,
            activeFocus: decodedV2.activeFocus,
            waypoints: decodedV2.cursorWaypoints,
            cursorMode: decodedV2.cursorMode,
            fromCGPoint: decodedV2.cgCursorFromPoint
        )
        reticle.showAgentCursor(
            at: CGPoint(x: 840, y: 508),
            label: decodedV2.actionTitle,
            isClick: true,
            actionKind: decodedV2.actionKind,
            agentName: decodedV2.agentName,
            cursorMode: decodedV2.cursorMode,
            fromCGPoint: decodedV2.cgCursorFromPoint
        )
        reticle.dispose()
        store.dispose()
    }

    func testPass22LocalOverlayFocusTrapAndEscapeDetection() {
        let nowMs = ExternalCuaPresenceMonitor.currentEpochMs()
        // 1. Native AXSheet with focused button inside modal -> trapped, NOT escaped
        let sheet = ObservedUIElement(
            id: "sheet-1", somId: 1, role: "AXSheet", label: "Save Changes", value: "",
            bounds: CGRect(x: 300, y: 200, width: 500, height: 320),
            enabled: true, focused: false, isSecureField: false
        )
        let saveBtn = ObservedUIElement(
            id: "btn-save", somId: 2, role: "AXButton", label: "Save", value: "",
            bounds: CGRect(x: 680, y: 460, width: 90, height: 32),
            enabled: true, focused: true, isSecureField: false
        )
        let bgInput = ObservedUIElement(
            id: "bg-field", somId: 3, role: "AXTextField", label: "Background Search", value: "",
            bounds: CGRect(x: 40, y: 40, width: 180, height: 28),
            enabled: true, focused: false, isSecureField: false
        )
        let containedScene = ObservedDesktopScene(
            appName: "Xcode", bundleId: "com.apple.dt.Xcode", pid: getpid(),
            windowTitle: "Project", windowId: "w1",
            resolution: CGSize(width: 1440, height: 900),
            cursor: CGPoint(x: 725, y: 476),
            elements: [sheet, saveBtn, bgInput],
            timestampMs: nowMs
        )
        let (ring1, trap1) = OverlayCoordinator.extractLocalFocusAndTrap(from: containedScene)
        XCTAssertEqual(trap1?.kind, "native_sheet")
        XCTAssertEqual(trap1?.label, "Save Changes")
        XCTAssertEqual(trap1?.trappedElementCount, 2) // sheet + saveBtn
        XCTAssertEqual(trap1?.focusEscaped, false)
        XCTAssertEqual(ring1?.elementId, "btn-save")
        XCTAssertEqual(ring1?.inTrap, true)

        // 2. Dialog modal where keyboard focus escaped to background search field -> focusEscaped == true
        let dialog = ObservedUIElement(
            id: "dlg-1", somId: 1, role: "dialog", label: "Delete Workspace", value: "",
            bounds: CGRect(x: 400, y: 260, width: 420, height: 240),
            enabled: true, focused: false, isSecureField: false
        )
        let escapedField = ObservedUIElement(
            id: "bg-field", somId: 2, role: "AXTextField", label: "Background Search", value: "",
            bounds: CGRect(x: 40, y: 40, width: 180, height: 28),
            enabled: true, focused: true, isSecureField: false
        )
        let escapedScene = ObservedDesktopScene(
            appName: "Google Chrome", bundleId: "com.google.Chrome", pid: getpid(),
            windowTitle: "Console", windowId: "w2",
            resolution: CGSize(width: 1440, height: 900),
            cursor: CGPoint(x: 600, y: 380),
            elements: [dialog, escapedField],
            timestampMs: nowMs
        )
        let (ring2, trap2) = OverlayCoordinator.extractLocalFocusAndTrap(from: escapedScene)
        XCTAssertEqual(trap2?.kind, "modal_dialog")
        XCTAssertEqual(trap2?.focusEscaped, true)
        XCTAssertEqual(ring2?.elementId, "bg-field")
        XCTAssertEqual(ring2?.inTrap, false)

        // 3. Popover classified as dropdown_popover
        let popover = ObservedUIElement(
            id: "pop-1", somId: 1, role: "AXPopover", label: "Model Selector", value: "",
            bounds: CGRect(x: 100, y: 80, width: 240, height: 300),
            enabled: true, focused: false, isSecureField: false
        )
        let popScene = ObservedDesktopScene(
            appName: "Heav3nsCode", bundleId: "ai.heav3ns", pid: getpid(),
            windowTitle: "HUD", windowId: "w3",
            resolution: CGSize(width: 1440, height: 900),
            cursor: CGPoint(x: 150, y: 120),
            elements: [popover],
            timestampMs: nowMs
        )
        let (_, trap3) = OverlayCoordinator.extractLocalFocusAndTrap(from: popScene)
        XCTAssertEqual(trap3?.kind, "dropdown_popover")

        // 4. Reticle renders escaped focus trap + focus-escape vector + blockedAttempts badge cleanly
        let reticle = OverlayReticleWindow()
        let blockedEscapedTrap = ExternalCuaFocusTrapState(
            active: true,
            kind: "aria_modal",
            label: "Delete Workspace",
            containerBounds: [400, 260, 420, 240],
            trappedElementCount: 3,
            escapeHint: "Click inside modal or press Esc",
            blockedAttempts: 2,
            focusEscaped: true
        )
        reticle.setSessionFocusAndCursorTelemetry(
            focusTrap: blockedEscapedTrap,
            activeFocus: ring2,
            waypoints: [],
            cursorMode: "trapped",
            fromCGPoint: CGPoint(x: 600, y: 380)
        )
        reticle.dispose()
    }
}
