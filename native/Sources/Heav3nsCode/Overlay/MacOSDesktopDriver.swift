// [LAYER: INFRASTRUCTURE]
import AppKit
import ApplicationServices
import Carbon
import CoreGraphics
import Foundation
import ScreenCaptureKit

/// Magic `CGEventField.eventSourceUserData` tag stamped onto every event synthesized by `HEAV3NS-OVER`
/// (`"HEAV"` = `0x48454156`) so `HumanOverrideMonitor` cleanly distinguishes physical user input from agent input.
enum AgentSyntheticEventTag {
    static let value: Int64 = 0x48454156
}

struct CapturedScreenFrame {
    let dataUrl: String
    let width: Int
    let height: Int
    let backingScaleFactor: CGFloat
    let previewImage: NSImage?
}

/// Real native macOS desktop automation driver executing `desktop.exec` requests from the Rust runtime.
/// Supports OpenAI `gpt-6.3-astra` batched `actions[]` (`execute_batch`), Retina 1:1 logical-point
/// screenshot capture (automatically excluding `sharingType = .none` overlay windows), `keypress`
/// key arrays, multi-point `drag` paths, `scroll_x`/`scroll_y`, and live target reticles.
final class MacOSDesktopDriver {
    let observer: MacOSAccessibilityObserver
    let permissions: MacOSPermissionsManager
    var screenStream: LiveScreenStreamEngine?
    var onTargetHighlight: ((CGRect, String) -> Void)?
    var onAgentCursorMove: ((CGPoint, String?, Bool) -> Void)?
    var onAnnotationsCommand: ((String, [ScreenVisualAnnotation]) -> Void)?
    var onSceneObserved: ((ObservedDesktopScene) -> Void)?
    var onScreenshotCaptured: ((NSImage) -> Void)?
    var shouldAbortBatch: (() -> Bool)?
    var activeOverlayCGBounds: (() -> CGRect?)?
    var isApprovalModalOpen: (() -> Bool)?
    var visionDetail: String = "original"
    var defaultDeliveryMode: CuaDeliveryMode = .backgroundPreferred
    var dryRunMode: Bool = false
    let snapshotLedger = CuaSnapshotLedger()
    let inputAdmission = CuaInputAdmission()

    private var lastScene: ObservedDesktopScene?

    init(
        observer: MacOSAccessibilityObserver = MacOSAccessibilityObserver(),
        permissions: MacOSPermissionsManager = MacOSPermissionsManager()
    ) {
        self.observer = observer
        self.permissions = permissions
    }

    func execute(request: [String: Any]) -> [String: Any] {
        let action = (request["action"] as? String ?? "capture").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let params = request["params"] as? [String: Any] ?? [:]

        if action == "execute_batch" {
            return executeBatchedComputerCall(params: params)
        }
        if action == "overlay_annotate" {
            return executeOverlayAnnotate(params: params)
        }
        if let extended = executeExtendedNativeAction(
            action: action,
            params: params,
            includeScreenshot: shouldAttachScreenshot(for: action)
        ) {
            return extended
        }
        return executeSingleAction(action: action, params: params, includeScreenshot: shouldAttachScreenshot(for: action))
    }

    private func executeOverlayAnnotate(params: [String: Any]) -> [String: Any] {
        let sub = (params["action"] as? String ?? "draw").lowercased()
        if sub == "clear" {
            DispatchQueue.main.async { [weak self] in
                self?.onAnnotationsCommand?("clear", [])
            }
            return ["ok": true, "payload": ["action": "clear", "count": 0]]
        }
        let rawList = params["annotations"] as? [[String: Any]] ?? []
        let parsed = rawList.compactMap(ScreenVisualAnnotation.parse(from:))
        DispatchQueue.main.async { [weak self] in
            self?.onAnnotationsCommand?("draw", parsed)
        }
        return ["ok": true, "payload": ["action": "draw", "count": parsed.count]]
    }

    private func shouldAttachScreenshot(for action: String) -> Bool {
        switch action {
        case "capture", "capture_frame", "screenshot", "snapshot", "observe", "env_observe",
             "click", "double_click", "triple_click", "right_click", "type", "set_value", "fill",
             "key", "keypress", "hotkey", "scroll", "drag", "focus_app":
            return true
        default:
            return false
        }
    }

    /// Executes an ordered `gpt-6.3-astra` `computer_call.actions[]` array sequentially in one round-trip,
    /// halting immediately if Human Override engages mid-batch, and returns one fresh Retina-exact screenshot.
    private func executeBatchedComputerCall(params: [String: Any]) -> [String: Any] {
        if let shielded = observer.activePrivacyShieldedAppName() {
            return ["ok": false, "error": "PRIVACY_SHIELD_ACTIVE_BLOCKED: Refused execute_batch while Privacy Shielded app '\(shielded)' is frontmost."]
        }
        if let guardErr = CuaOverlaySelfGuard.validate(
            action: "execute_batch",
            params: params,
            overlayBounds: activeOverlayCGBounds?(),
            approvalModalOpen: isApprovalModalOpen?() ?? false
        ) {
            return ["ok": false, "error": guardErr]
        }
        let actions = params["actions"] as? [[String: Any]] ?? []
        var stepResults = [[String: Any]]()
        var abortedByHuman = false

        for (idx, step) in actions.enumerated() {
            if shouldAbortBatch?() == true {
                abortedByHuman = true
                break
            }
            let rawType = (step["type"] as? String ?? step["action"] as? String ?? "screenshot")
                .trimmingCharacters(in: .whitespacesAndNewlines)
                .lowercased()
            let mapped = rawType == "keypress" ? "keypress" : (rawType == "screenshot" ? "capture" : rawType)
            let isLast = idx == actions.count - 1
            let res = executeSingleAction(action: mapped, params: step, includeScreenshot: false)
            stepResults.append(res)
            if res["ok"] as? Bool == false {
                return [
                    "ok": false,
                    "error": res["error"] as? String ?? "Batch step #\(idx + 1) ('\(mapped)') failed.",
                    "payload": ["executedSteps": stepResults.count, "steps": stepResults]
                ]
            }
            if !isLast && !dryRunMode {
                usleep(45_000) // Allow macOS UI event queue to settle between chained actions
            }
        }

        if abortedByHuman {
            return ["ok": false, "error": "human_has_control: Aborted batched desktop actions because Human Override engaged."]
        }

        let scene = observer.observeActiveScene()
        lastScene = scene
        onSceneObserved?(scene)
        var payload = scene.toDictionary()
        payload["action"] = "execute_batch"
        payload["executedCount"] = stepResults.count
        payload["visionDetail"] = visionDetail
        if let frame = captureLogicalDisplayScreenshot(allowHotCache: false) {
            attach(frame: frame, to: &payload)
        }
        return ["ok": true, "payload": payload, "observedApp": scene.appName, "observedWindow": scene.windowTitle]
    }

    private func executeSingleAction(action: String, params: [String: Any], includeScreenshot: Bool) -> [String: Any] {
        switch action {
        case "capture", "capture_frame", "screenshot", "snapshot", "observe", "env_observe":
            var scene = observer.observeActiveScene()
            let wantScreenshot = (params["includeScreenshot"] as? Bool) ?? includeScreenshot
            let capturedFrame = wantScreenshot ? captureLogicalDisplayScreenshot() : nil
            let requestedMode = (params["mode"] as? String ?? "som").lowercased()
            if (scene.elements.isEmpty || requestedMode == "vision_som"),
               let preview = capturedFrame?.previewImage,
               let cgImg = preview.cgImage(forProposedRect: nil, context: nil, hints: nil) {
                let visualEls = CuaVisualPerception.detectElements(in: cgImg)
                if !visualEls.isEmpty {
                    scene = ObservedDesktopScene(
                        appName: scene.appName,
                        bundleId: scene.bundleId,
                        pid: scene.pid,
                        windowTitle: scene.windowTitle,
                        windowId: scene.windowId,
                        resolution: scene.resolution,
                        cursor: scene.cursor,
                        elements: visualEls,
                        timestampMs: scene.timestampMs,
                        elementsComplete: true
                    )
                }
            }
            lastScene = scene
            onSceneObserved?(scene)
            let sinceLatest = (params["since"] as? String) == "latest"
            let stamp = snapshotLedger.record(scene: scene, sinceLatest: sinceLatest)
            var payload = stampedScenePayload(scene: scene, stamp: stamp)
            payload["mode"] = requestedMode
            payload["visionDetail"] = params["visionDetail"] as? String ?? visionDetail
            payload["axTrusted"] = AXIsProcessTrusted()
            payload["postEventAuthorized"] = CGPreflightPostEventAccess()
            payload["screenCaptureAuthorized"] = CGPreflightScreenCaptureAccess()
            payload["tccPreflight"] = Self.probeTccPreflight()
            if let frame = capturedFrame {
                attach(frame: frame, to: &payload)
            }
            return ["ok": true, "payload": payload, "observedApp": scene.appName, "observedWindow": scene.windowTitle]

        case "list_windows", "windows":
            let windows = observer.listVisibleWindows()
            let scene = observer.observeActiveScene()
            lastScene = scene
            return ["ok": true, "payload": ["activeWindowId": scene.windowId, "targetApp": scene.appName, "windows": windows], "observedApp": scene.appName, "observedWindow": scene.windowTitle]

        case "list_apps", "apps":
            let apps = observer.listRunningApps()
            let scene = observer.observeActiveScene()
            return ["ok": true, "payload": ["activeApp": scene.appName, "apps": apps], "observedApp": scene.appName]

        case "list_elements", "elements", "som", "ax_query", "find_elements":
            let scene = observer.observeActiveScene()
            lastScene = scene
            onSceneObserved?(scene)
            let query = (params["query"] as? String ?? params["label"] as? String ?? "").lowercased()
            let filtered = query.isEmpty ? scene.elements : scene.elements.filter {
                $0.label.lowercased().contains(query) || $0.role.lowercased().contains(query) || $0.id.lowercased().contains(query)
            }
            return [
                "ok": true,
                "payload": ["windowId": scene.windowId, "app": scene.appName, "elements": filtered.map { $0.toDictionary() }],
                "observedApp": scene.appName,
                "observedWindow": scene.windowTitle
            ]

        case "clipboard_read", "get_clipboard":
            if let shielded = observer.activePrivacyShieldedAppName() {
                return ["ok": false, "error": "PRIVACY_SHIELD_ACTIVE_BLOCKED: Refused clipboard_read while Privacy Shielded app '\(shielded)' is frontmost."]
            }
            let text = NSPasteboard.general.string(forType: .string) ?? ""
            return ["ok": true, "payload": ["action": "clipboard_read", "clipboard": text, "length": text.count]]

        case "clipboard_write", "copy_to_clipboard":
            if let shielded = observer.activePrivacyShieldedAppName() {
                return ["ok": false, "error": "PRIVACY_SHIELD_ACTIVE_BLOCKED: Refused clipboard_write while Privacy Shielded app '\(shielded)' is frontmost."]
            }
            let text = params["text"] as? String ?? params["value"] as? String ?? ""
            if !dryRunMode {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
            return ["ok": true, "payload": ["action": "clipboard_write", "length": text.count]]

        case "paste", "paste_text", "clipboard_paste":
            guard dryRunMode || Self.isHidInputAuthorized() else {
                return Self.tccRefusalResponse(for: "paste text")
            }
            if let refusal = guardActionPreconditions(action: action, params: params) {
                return refusal
            }
            let text = params["text"] as? String ?? params["value"] as? String ?? ""
            if !dryRunMode {
                if !text.isEmpty {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(text, forType: .string)
                    usleep(30_000)
                }
                postKeyCombo(key: "v", modifiers: .maskCommand)
                usleep(120_000)
                screenStream?.invalidateHotFrame()
            }
            let scene = observer.observeActiveScene()
            lastScene = scene
            onSceneObserved?(scene)
            var payload = scene.toDictionary()
            payload["action"] = "paste_text"
            payload["pastedLength"] = text.count
            if includeScreenshot {
                attachScreenshotOrHint(to: &payload, allowHotCache: false)
            }
            return ["ok": true, "payload": payload, "observedApp": scene.appName, "observedWindow": scene.windowTitle]

        case "focus_app":
            guard let appName = (params["app"] as? String ?? params["target"] as? String), !appName.isEmpty else {
                return ["ok": false, "error": "Missing 'app' parameter for focus_app."]
            }
            if appName.lowercased().contains("heav3ns-over") {
                return ["ok": false, "error": "Blocked focus_app targeting HEAV3NS-OVER overlay itself."]
            }
            guard let target = NSWorkspace.shared.runningApplications.first(where: {
                ($0.localizedName ?? "").localizedCaseInsensitiveCompare(appName) == .orderedSame ||
                ($0.bundleIdentifier ?? "").localizedCaseInsensitiveContains(appName)
            }) else {
                return ["ok": false, "error": "Running application '\(appName)' not found."]
            }
            if !dryRunMode {
                target.activate(options: [.activateAllWindows])
                screenStream?.invalidateHotFrame()
                usleep(80_000)
            }
            let scene = observer.observeActiveScene()
            lastScene = scene
            onSceneObserved?(scene)
            var payload = scene.toDictionary()
            if includeScreenshot {
                attachScreenshotOrHint(to: &payload, allowHotCache: false)
            }
            return ["ok": true, "payload": payload, "observedApp": target.localizedName ?? appName, "observedWindow": scene.windowTitle]

        case "click", "double_click", "triple_click", "right_click", "hover", "move":
            guard dryRunMode || Self.isHidInputAuthorized() else {
                return Self.tccRefusalResponse(for: "move or click the cursor")
            }
            if let refusal = guardActionPreconditions(action: action, params: params) {
                return refusal
            }
            let targetPid = (params["pid"] as? NSNumber).map { pid_t($0.int32Value) } ?? lastScene?.pid ?? 0
            guard inputAdmission.tryAcquire(pid: targetPid) else {
                return ["ok": false, "error": "input_busy: another desktop action is already executing for pid \(targetPid)."]
            }
            defer { inputAdmission.release(pid: targetPid) }
            let deliveryMode = CuaDeliveryMode.parse((params["delivery_mode"] as? String) ?? (params["deliveryMode"] as? String), fallback: defaultDeliveryMode)
            let clickModifiers: CGEventFlags
            switch Self.parseMouseModifiersStrict(params: params) {
            case .success(let f): clickModifiers = f
            case .failure(let err): return ["ok": false, "error": err.localizedDescription, "payload": ["effect": "refused", "code": "modifier_unsupported"]]
            }
            if !clickModifiers.isEmpty && deliveryMode == .backgroundStrict {
                return ["ok": false, "error": "MODIFIED_GESTURE_UNSUPPORTED: background_strict cannot guarantee modifier flags; escalate to foreground.", "payload": ["effect": "refused", "code": "modified_gesture_unsupported"]]
            }
            let btn = (params["button"] as? String ?? "left").lowercased()
            let effectiveAction = (action == "click" && btn == "right") ? "right_click" : action
            let (pt, rect, label) = resolveTargetPoint(params: params)
            if let overlayBounds = activeOverlayCGBounds?(), overlayBounds.width > 0, overlayBounds.contains(pt) {
                return ["ok": false, "error": "OVERLAY_SELF_CLICK_BLOCKED: resolved target (\(Int(pt.x)), \(Int(pt.y))) falls inside HEAV3NS-OVER overlay bounds."]
            }
            if let rect, rect.width > 0, rect.height > 0 {
                onTargetHighlight?(rect, "\(effectiveAction.replacingOccurrences(of: "_", with: " ").capitalized) \(label)")
            } else {
                onTargetHighlight?(CGRect(x: pt.x - 18, y: pt.y - 18, width: 36, height: 36), "\(effectiveAction.capitalized) (\(Int(pt.x)), \(Int(pt.y)))")
            }
            let isClickAction = effectiveAction != "move" && effectiveAction != "hover"
            onAgentCursorMove?(pt, "\(effectiveAction.replacingOccurrences(of: "_", with: " ").capitalized) \(label)", isClickAction)
            var usedDelivery = "foreground"
            var usedRoute = CuaDeliveryRoute.globalInput.rawValue
            var pointerMoved = true
            var focusChanged = isClickAction
            if !dryRunMode {
                if clickModifiers.isEmpty && deliveryMode != .foreground && effectiveAction == "click" && btn == "left" && attemptBackgroundAxClick(at: pt, pid: targetPid) {
                    usedDelivery = "background"; usedRoute = CuaDeliveryRoute.accessibility.rawValue; pointerMoved = false; focusChanged = false
                } else if clickModifiers.isEmpty && deliveryMode != .foreground && isClickAction && targetPid > 0 && postClickToPid(targetPid, at: pt, buttonName: btn, clickCount: effectiveAction == "double_click" ? 2 : (effectiveAction == "triple_click" ? 3 : 1), modifiers: clickModifiers) {
                    usedDelivery = "background"; usedRoute = CuaDeliveryRoute.syntheticEvents.rawValue; pointerMoved = false; focusChanged = false
                } else if deliveryMode == .backgroundStrict {
                    return ["ok": false, "error": "background_unavailable: Target could not be actuated in strict background mode.", "payload": ["effect": "refused", "delivery": "background", "route": CuaDeliveryRoute.accessibility.rawValue]]
                } else {
                    performMouseAction(effectiveAction, at: pt, buttonName: btn, modifiers: clickModifiers)
                }
                screenStream?.invalidateHotFrame()
            } else if clickModifiers.isEmpty && deliveryMode != .foreground {
                usedDelivery = "background"; usedRoute = CuaDeliveryRoute.accessibility.rawValue; pointerMoved = false; focusChanged = false
            }
            let scene = observer.observeActiveScene()
            lastScene = scene
            onSceneObserved?(scene)
            let stamp = snapshotLedger.record(scene: scene, sinceLatest: false)
            var payload = stampedScenePayload(scene: scene, stamp: stamp)
            payload["action"] = effectiveAction
            payload["clickedAt"] = [Int(pt.x.rounded()), Int(pt.y.rounded())]
            payload["delivery"] = usedDelivery
            payload["route"] = usedRoute
            payload["effect"] = "confirmed"
            payload["focusChanged"] = focusChanged
            payload["pointerMoved"] = pointerMoved
            if includeScreenshot {
                attachScreenshotOrHint(to: &payload, allowHotCache: false)
            }
            return ["ok": true, "payload": payload, "observedApp": scene.appName, "observedWindow": scene.windowTitle]

        case "type", "set_value", "fill":
            guard dryRunMode || Self.isHidInputAuthorized() else {
                return Self.tccRefusalResponse(for: "type text")
            }
            if let refusal = guardActionPreconditions(action: action, params: params) {
                return refusal
            }
            let deliveryMode = CuaDeliveryMode.parse(
                (params["delivery_mode"] as? String) ?? (params["deliveryMode"] as? String),
                fallback: defaultDeliveryMode
            )
            let text = params["text"] as? String ?? params["value"] as? String ?? ""
            let targetPid = (params["pid"] as? NSNumber).map { pid_t($0.int32Value) } ?? lastScene?.pid ?? 0
            var usedDelivery = "foreground"
            var usedRoute = CuaDeliveryRoute.syntheticEvents.rawValue
            var handledBackground = false
            if let (pt, rect, label) = resolveExplicitTarget(params: params), let rect {
                if let overlayBounds = activeOverlayCGBounds?(), overlayBounds.width > 0, overlayBounds.contains(pt) {
                    return ["ok": false, "error": "OVERLAY_SELF_CLICK_BLOCKED: resolved typing target falls inside HEAV3NS-OVER overlay bounds."]
                }
                onTargetHighlight?(rect, "Typing into \(label)")
                if !dryRunMode && deliveryMode != .foreground && (action == "set_value" || action == "fill")
                    && attemptBackgroundAxSetValue(at: pt, pid: targetPid, text: text) {
                    usedDelivery = "background"
                    usedRoute = CuaDeliveryRoute.accessibility.rawValue
                    handledBackground = true
                    screenStream?.invalidateHotFrame()
                } else if !dryRunMode {
                    performMouseAction("click", at: pt, buttonName: "left")
                    usleep(40_000)
                }
            }
            if !handledBackground && !dryRunMode {
                if deliveryMode == .backgroundStrict {
                    return ["ok": false, "error": "background_unavailable: text entry could not be delivered via background AX."]
                }
                if action == "set_value" || action == "fill" {
                    postKeyCombo(key: "a", modifiers: .maskCommand)
                    usleep(20_000)
                }
                typeUnicodeString(text)
                screenStream?.invalidateHotFrame()
            } else if dryRunMode && deliveryMode != .foreground {
                usedDelivery = "background"
                usedRoute = CuaDeliveryRoute.accessibility.rawValue
            }
            let scene = observer.observeActiveScene()
            lastScene = scene
            onSceneObserved?(scene)
            let stamp = snapshotLedger.record(scene: scene, sinceLatest: false)
            var payload = stampedScenePayload(scene: scene, stamp: stamp)
            payload["action"] = action
            payload["typedLength"] = text.count
            payload["delivery"] = usedDelivery
            payload["route"] = usedRoute
            payload["effect"] = "confirmed"
            if includeScreenshot {
                attachScreenshotOrHint(to: &payload, allowHotCache: false)
            }
            return ["ok": true, "payload": payload, "observedApp": scene.appName, "observedWindow": scene.windowTitle]

        case "key", "keypress", "hotkey":
            guard dryRunMode || Self.isHidInputAuthorized() else {
                return Self.tccRefusalResponse(for: "send keyboard shortcuts")
            }
            if let refusal = guardActionPreconditions(action: action, params: params) {
                return refusal
            }
            let chordString: String
            if let keyArray = params["keys"] as? [String], !keyArray.isEmpty {
                chordString = keyArray.joined(separator: "+")
            } else {
                chordString = params["keys"] as? String ?? params["key"] as? String ?? ""
            }
            guard !chordString.isEmpty else {
                return ["ok": false, "error": "Missing 'keys' parameter for keypress action."]
            }
            let parsedChord: (key: String, modifiers: CGEventFlags)
            switch Self.parseKeyChordStrict(chordString) {
            case .success(let pair): parsedChord = pair
            case .failure(let err): return ["ok": false, "error": err.localizedDescription, "payload": ["effect": "refused", "code": "key_or_modifier_unsupported"]]
            }
            if !dryRunMode {
                postKeyCombo(key: parsedChord.key, modifiers: parsedChord.modifiers)
                screenStream?.invalidateHotFrame()
            }
            let scene = observer.observeActiveScene()
            lastScene = scene
            onSceneObserved?(scene)
            var payload = scene.toDictionary()
            payload["action"] = "keypress"
            payload["keys"] = chordString
            if includeScreenshot {
                attachScreenshotOrHint(to: &payload, allowHotCache: false)
            }
            return ["ok": true, "payload": payload, "observedApp": scene.appName, "observedWindow": scene.windowTitle]

        case "scroll":
            guard dryRunMode || Self.isHidInputAuthorized() else {
                return Self.tccRefusalResponse(for: "scroll")
            }
            if let refusal = guardActionPreconditions(action: action, params: params) {
                return refusal
            }
            let scrollModifiers: CGEventFlags
            switch Self.parseMouseModifiersStrict(params: params) {
            case .success(let f): scrollModifiers = f
            case .failure(let err): return ["ok": false, "error": err.localizedDescription, "payload": ["effect": "refused", "code": "modifier_unsupported"]]
            }
            var scrollPt: CGPoint? = nil
            if let x = (params["x"] as? NSNumber)?.doubleValue,
               let y = (params["y"] as? NSNumber)?.doubleValue {
                scrollPt = CGPoint(x: x, y: y)
            }
            let dxPx = Int32(params["scroll_x"] as? Int ?? params["delta_x"] as? Int ?? 0)
            let dyPx: Int32 = {
                if let sy = params["scroll_y"] as? Int ?? params["delta_y"] as? Int {
                    return abs(sy) <= 40 ? Int32(-sy * 36) : Int32(-sy)
                }
                let dir = (params["direction"] as? String ?? "down").lowercased()
                let amt = Int32(params["amount"] as? Int ?? 5)
                return (dir == "up" ? amt : -amt) * 36
            }()
            if !dryRunMode {
                performModifiedSmoothScroll(at: scrollPt, deltaX: dxPx, deltaY: dyPx, modifiers: scrollModifiers)
                screenStream?.invalidateHotFrame()
            }
            var payload: [String: Any] = ["action": "scroll", "delta": [Int(dxPx), Int(dyPx)], "modifiersRaw": scrollModifiers.rawValue]
            if includeScreenshot, let frame = captureLogicalDisplayScreenshot(allowHotCache: false) {
                attach(frame: frame, to: &payload)
            }
            return ["ok": true, "payload": payload]

        case "drag":
            guard dryRunMode || Self.isHidInputAuthorized() else {
                return Self.tccRefusalResponse(for: "drag")
            }
            if let refusal = guardActionPreconditions(action: action, params: params) {
                return refusal
            }
            let dragModifiers: CGEventFlags
            switch Self.parseMouseModifiersStrict(params: params) {
            case .success(let f): dragModifiers = f
            case .failure(let err): return ["ok": false, "error": err.localizedDescription, "payload": ["effect": "refused", "code": "modifier_unsupported"]]
            }
            let points = resolveAndInterpolateDragPath(params: params)
            guard points.count >= 2, let start = points.first, let end = points.last else {
                return ["ok": false, "error": "drag requires 'path', 'from'/'to' coordinates, or 'from_label'/'to_label'/'from_som_id'/'to_som_id' element locators."]
            }
            if !dryRunMode {
                let completed = performCorrelatedDragGesture(points: points, modifiers: dragModifiers)
                screenStream?.invalidateHotFrame()
                if !completed {
                    return ["ok": false, "error": "human_has_control: Drag aborted safely due to Human Override.", "payload": ["effect": "aborted", "code": "human_override_mid_drag"]]
                }
            }
            var payload: [String: Any] = ["action": "drag", "from": [Int(start.x), Int(start.y)], "to": [Int(end.x), Int(end.y)], "waypoints": points.count, "modifiersRaw": dragModifiers.rawValue]
            if includeScreenshot, let frame = captureLogicalDisplayScreenshot(allowHotCache: false) { attach(frame: frame, to: &payload) }
            return ["ok": true, "payload": payload]

        case "wait":
            let ms = min(5000, max(10, params["duration_ms"] as? Int ?? params["ms"] as? Int ?? 500))
            if !dryRunMode { usleep(useconds_t(ms * 1000)) }
            return ["ok": true, "payload": ["action": "wait", "waitedMs": ms]]

        default:
            return ["ok": false, "error": "Unsupported native desktop action '\(action)'."]
        }
    }

    // MARK: - Retina-Exact Logical Screen Capture

    /// Captures the active macOS display using hardware-accelerated `ScreenCaptureKit`
    /// (`SCScreenshotManager.captureImage`), explicitly excluding `HEAV3NS-OVER` by process ID
    /// (in addition to `sharingType = .none`) and rendering directly to 1x logical display coordinates
    /// so `gpt-6.3-astra` click coordinates match macOS `CGEvent` coordinates 1:1 on Retina displays.
    func captureLogicalDisplayScreenshot(allowHotCache: Bool = true) -> CapturedScreenFrame? {
        if dryRunMode || NSClassFromString("XCTestCase") != nil {
            return nil
        }
        // 0ms hot-path from continuous SCStream ring buffer when fresh and allowed (pure observations)
        if allowHotCache, let hot = screenStream?.latestHotFrame(maxAgeSeconds: 1.5) {
            return hot
        }
        guard CGPreflightScreenCaptureAccess() else { return nil }
        let metrics = DisplayTopology.primaryLogicalMetrics()
        let logicalSize = metrics.size
        let scaleFactor = metrics.scale
        let targetW = max(1, Int(logicalSize.width.rounded()))
        let targetH = max(1, Int(logicalSize.height.rounded()))
        let selfPid = ProcessInfo.processInfo.processIdentifier
        let shield = observer.privacyShield

        let semaphore = DispatchSemaphore(value: 0)
        var capturedImage: CGImage?
        Task.detached(priority: .userInitiated) {
            defer { semaphore.signal() }
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                let mainDisplayId = CGMainDisplayID()
                guard let display = content.displays.first(where: { $0.displayID == mainDisplayId }) ?? content.displays.first else {
                    return
                }
                let excludedApps = content.applications.filter { app in
                    app.processID == selfPid || shield.shouldExclude(appName: app.applicationName, bundleIdentifier: app.bundleIdentifier)
                }
                let filter = SCContentFilter(display: display, excludingApplications: excludedApps, exceptingWindows: [])
                let config = SCStreamConfiguration()
                config.width = targetW
                config.height = targetH
                config.showsCursor = true
                config.scalesToFit = true
                capturedImage = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
            } catch {
                capturedImage = nil
            }
        }
        _ = semaphore.wait(timeout: .now() + 2.5)
        guard let scaledImage = capturedImage else { return nil }

        let frame: CapturedScreenFrame? = autoreleasepool {
            let rep = NSBitmapImageRep(cgImage: scaledImage)
            guard let jpegData = rep.representation(using: .jpeg, properties: [.compressionFactor: 0.78]),
                  jpegData.count <= 1_400_000 else {
                return nil
            }
            let preview = NSImage(cgImage: scaledImage, size: NSSize(width: targetW, height: targetH))
            DispatchQueue.main.async { [weak self] in
                self?.onScreenshotCaptured?(preview)
            }
            return CapturedScreenFrame(
                dataUrl: "data:image/jpeg;base64,\(jpegData.base64EncodedString())",
                width: targetW,
                height: targetH,
                backingScaleFactor: scaleFactor,
                previewImage: preview
            )
        }
        return frame
    }

    private func attachScreenshotOrHint(to payload: inout [String: Any], allowHotCache: Bool) {
        if let frame = captureLogicalDisplayScreenshot(allowHotCache: allowHotCache) {
            attach(frame: frame, to: &payload)
            payload["screenRecordingGranted"] = true
        } else {
            let granted = CGPreflightScreenCaptureAccess()
            payload["screenRecordingGranted"] = granted
            if !granted {
                payload["verificationHint"] = "Screen Recording permission is not granted; verify live spreadsheet/app values via keypress Cmd+C followed by clipboard_read."
            }
        }
    }

    private func attach(frame: CapturedScreenFrame, to payload: inout [String: Any]) {
        payload["screenshotDataUrl"] = frame.dataUrl
        payload["screenshotWidth"] = frame.width
        payload["screenshotHeight"] = frame.height
        payload["scaleFactor"] = Double(frame.backingScaleFactor)
        payload["visionDetail"] = visionDetail
    }

    // MARK: - Grounding & Input Synthesis

    static func extractDragPath(params: [String: Any]) -> [CGPoint] {
        if let rawPath = params["path"] as? [[String: Any]], rawPath.count >= 2 {
            return rawPath.compactMap { pt in
                guard let x = (pt["x"] as? NSNumber)?.doubleValue,
                      let y = (pt["y"] as? NSNumber)?.doubleValue else { return nil }
                return CGPoint(x: x, y: y)
            }
        }
        if let fromArr = params["from"] as? [NSNumber], fromArr.count >= 2,
           let toArr = params["to"] as? [NSNumber], toArr.count >= 2 {
            return [
                CGPoint(x: fromArr[0].doubleValue, y: fromArr[1].doubleValue),
                CGPoint(x: toArr[0].doubleValue, y: toArr[1].doubleValue)
            ]
        }
        return []
    }

    func attachScreenshotOrHintPublic(to payload: inout [String: Any], allowHotCache: Bool) {
        attachScreenshotOrHint(to: &payload, allowHotCache: allowHotCache)
    }

    func resolveExplicitTargetPublic(params: [String: Any]) -> (CGPoint, CGRect?, String)? {
        resolveExplicitTarget(params: params)
    }

    func postMouseEventPublic(_ type: CGEventType, at point: CGPoint, button: CGMouseButton, clickCount: Int64) {
        postMouseEvent(type, at: point, button: button, clickCount: clickCount)
    }

    func typeUnicodeStringPublic(_ text: String) {
        typeUnicodeString(text)
    }

    func postKeyComboPublic(key: String, modifiers: CGEventFlags) {
        postKeyCombo(key: key, modifiers: modifiers)
    }

    var currentLastScene: ObservedDesktopScene? { lastScene }

    private func resolveExplicitTarget(params: [String: Any]) -> (CGPoint, CGRect?, String)? {
        if let tok = (params["element_token"] as? String) ?? (params["elementToken"] as? String),
           case .resolved(_, let el) = snapshotLedger.resolveToken(tok) {
            return (CGPoint(x: el.bounds.midX, y: el.bounds.midY), el.bounds, el.label.isEmpty ? el.id : el.label)
        }
        let scene = lastScene ?? observer.observeActiveScene()
        if let som = params["som_id"] as? Int,
           let el = scene.elements.first(where: { $0.somId == som }) {
            return (CGPoint(x: el.bounds.midX, y: el.bounds.midY), el.bounds, el.label.isEmpty ? el.id : el.label)
        }
        let selector = (params["element_id"] as? String ?? params["ref"] as? String ?? params["target_id"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !selector.isEmpty,
           let el = scene.elements.first(where: {
               $0.id.caseInsensitiveCompare(selector) == .orderedSame ||
               $0.label.localizedCaseInsensitiveContains(selector)
           }) {
            return (CGPoint(x: el.bounds.midX, y: el.bounds.midY), el.bounds, el.label.isEmpty ? el.id : el.label)
        }
        return nil
    }

    private func resolveTargetPoint(params: [String: Any]) -> (CGPoint, CGRect?, String) {
        if let explicit = resolveExplicitTarget(params: params) {
            return explicit
        }
        let x = (params["x"] as? NSNumber)?.doubleValue ?? Double(CGEvent(source: nil)?.location.x ?? 400)
        let y = (params["y"] as? NSNumber)?.doubleValue ?? Double(CGEvent(source: nil)?.location.y ?? 300)
        return (CGPoint(x: x, y: y), nil, "point")
    }

    private func performMouseAction(_ action: String, at point: CGPoint, buttonName: String, modifiers: CGEventFlags = []) {
        let src = Self.makePrivateEventSource()
        postMouseEvent(.mouseMoved, at: point, button: .left, clickCount: 1, modifiers: modifiers, source: src)
        usleep(16_000)
        if action == "move" || action == "hover" { return }
        postModifierKeysTransition(modifiers, keyDown: true, source: src)
        defer { postModifierKeysTransition(modifiers, keyDown: false, source: src) }
        switch action {
        case "right_click":
            let evNum = Self.allocateMouseEventNumber()
            postMouseEvent(.rightMouseDown, at: point, button: .right, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
            usleep(16_000)
            postMouseEvent(.rightMouseUp, at: point, button: .right, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
        case "double_click", "triple_click":
            let clicks = action == "triple_click" ? 3 : 2
            for c in 1...clicks {
                let evNum = Self.allocateMouseEventNumber()
                postMouseEvent(.leftMouseDown, at: point, button: .left, clickCount: Int64(c), modifiers: modifiers, source: src, eventNumber: evNum)
                usleep(16_000)
                postMouseEvent(.leftMouseUp, at: point, button: .left, clickCount: Int64(c), modifiers: modifiers, source: src, eventNumber: evNum)
                if c < clicks { usleep(36_000) }
            }
        default:
            let evNum = Self.allocateMouseEventNumber()
            let (dt, ut, b): (CGEventType, CGEventType, CGMouseButton) = (buttonName == "wheel" || buttonName == "middle") ? (.otherMouseDown, .otherMouseUp, .center) : (.leftMouseDown, .leftMouseUp, .left)
            postMouseEvent(dt, at: point, button: b, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
            usleep(16_000)
            postMouseEvent(ut, at: point, button: b, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
        }
    }

    func postMouseEventInternal(_ type: CGEventType, at point: CGPoint, button: CGMouseButton, clickCount: Int64, modifiers: CGEventFlags = [], source: CGEventSource? = nil, eventNumber: Int64? = nil) {
        postMouseEvent(type, at: point, button: button, clickCount: clickCount, modifiers: modifiers, source: source, eventNumber: eventNumber)
    }

    private func postMouseEvent(_ type: CGEventType, at point: CGPoint, button: CGMouseButton, clickCount: Int64, modifiers: CGEventFlags = [], source: CGEventSource? = nil, eventNumber: Int64? = nil) {
        guard let ev = CGEvent(mouseEventSource: source ?? Self.makePrivateEventSource(), mouseType: type, mouseCursorPosition: point, mouseButton: button) else { return }
        ev.flags = modifiers
        if let n = eventNumber { ev.setIntegerValueField(.mouseEventNumber, value: n) }
        ev.setIntegerValueField(.mouseEventButtonNumber, value: Int64(button.rawValue))
        ev.setIntegerValueField(.mouseEventClickState, value: clickCount)
        ev.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
        ev.post(tap: .cghidEventTap)
    }

    private func typeUnicodeString(_ text: String) {
        let src = Self.makePrivateEventSource()
        for scalar in text.unicodeScalars {
            if scalar == "\n" || scalar == "\r" { postKeyCombo(key: "return", modifiers: []); usleep(12_000); continue }
            if scalar == "\t" { postKeyCombo(key: "tab", modifiers: []); usleep(10_000); continue }
            var utf16 = Array(String(scalar).utf16)
            if let down = CGEvent(keyboardEventSource: src, virtualKey: 0, keyDown: true),
               let up = CGEvent(keyboardEventSource: src, virtualKey: 0, keyDown: false) {
                down.flags = []; up.flags = []
                down.keyboardSetUnicodeString(stringLength: utf16.count, unicodeString: &utf16)
                up.keyboardSetUnicodeString(stringLength: utf16.count, unicodeString: &utf16)
                down.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
                up.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
                down.post(tap: .cghidEventTap); usleep(3_000); up.post(tap: .cghidEventTap); usleep(4_000)
            }
        }
    }

    private func postKeyCombo(key: String, modifiers: CGEventFlags) {
        guard let code = Self.virtualKeyCode(for: key) else { return }
        let src = Self.makePrivateEventSource()
        postModifierKeysTransition(modifiers, keyDown: true, source: src)
        defer { postModifierKeysTransition(modifiers, keyDown: false, source: src) }
        if let down = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: true),
           let up = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: false) {
            down.flags = modifiers; up.flags = modifiers
            down.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
            up.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
            down.post(tap: .cghidEventTap); usleep(8_000); up.post(tap: .cghidEventTap)
        }
    }
}
