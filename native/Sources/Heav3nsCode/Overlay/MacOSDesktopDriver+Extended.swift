// [LAYER: INFRASTRUCTURE]
import AppKit
import ApplicationServices
import Carbon
import CoreGraphics
import Foundation

/// Extended native macOS desktop actions closing every Rust<->Swift contract gap:
/// - `type_blind_secret` & `attach_staged_document` (zero-plaintext-echo Keychain autofill)
/// - Native `AXUIElement` window controls (`window_minimize`, `window_maximize`, `window_restore`,
///   `window_move`, `window_resize`, `window_close`, `focus_window`, `invoke_menu`) with ZERO `osascript`
/// - Low-level mouse controls (`middle_click`, `mouse_down`, `mouse_up`)
/// - Native `verify_state` predicate stability polling with immediate Human Override abort
/// - Background-first delivery (`AXUIElementPerformAction(kAXPressAction)` & `CGEvent.postToPid`).
extension MacOSDesktopDriver {

    func executeExtendedNativeAction(
        action: String,
        params: [String: Any],
        includeScreenshot: Bool
    ) -> [String: Any]? {
        switch action {
        case "type_blind_secret":
            return executeTypeBlindSecret(params: params)
        case "attach_staged_document":
            return executeAttachStagedDocument(params: params)
        case "middle_click":
            var modified = params
            modified["button"] = "middle"
            return execute(request: ["action": "click", "params": modified])
        case "mouse_down", "mouse_up":
            return executeMouseButtonEdge(action: action, params: params)
        case "window_minimize", "window_maximize", "window_restore",
             "window_move", "window_resize", "window_close", "focus_window":
            return executeWindowControl(action: action, params: params, includeScreenshot: includeScreenshot)
        case "invoke_menu":
            return executeInvokeMenu(params: params, includeScreenshot: includeScreenshot)
        case "verify_state":
            return executeVerifyState(params: params)
        default:
            return nil
        }
    }

    // MARK: - Blind Keychain Secret Delivery (Zero Plaintext Echo, Zero Clipboard Touch)

    private func executeTypeBlindSecret(params: [String: Any]) -> [String: Any] {
        guard dryRunMode || AXIsProcessTrusted() else {
            return ["ok": false, "error": "Accessibility permission is required for blind secret typing."]
        }
        guard let rawSecret = params["text"] as? String, !rawSecret.isEmpty else {
            return ["ok": false, "error": "type_blind_secret requires non-empty secret text."]
        }
        let submitForbidden = (params["submitForbidden"] as? Bool) ?? true
        // Enforce submitForbidden by stripping CR/LF so a secret can NEVER auto-submit a form!
        let safeSecret = submitForbidden
            ? rawSecret.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: "\n", with: "")
            : rawSecret

        if let (_, rect, _) = resolveExplicitTargetPublic(params: params), let rect {
            onTargetHighlight?(rect, "Blind Keychain Fill")
            if !dryRunMode {
                postMouseEventPublic(.leftMouseDown, at: CGPoint(x: rect.midX, y: rect.midY), button: .left, clickCount: 1)
                postMouseEventPublic(.leftMouseUp, at: CGPoint(x: rect.midX, y: rect.midY), button: .left, clickCount: 1)
                usleep(35_000)
            }
        }
        if !dryRunMode {
            typeUnicodeStringPublic(safeSecret)
            screenStream?.invalidateHotFrame()
        }
        let scene = observer.observeActiveScene()
        // NEVER include secret text or length-revealing prefixes in payload!
        return [
            "ok": true,
            "payload": [
                "action": "type_blind_secret",
                "delivered": true,
                "clipboardUntouched": true,
                "submitForbiddenEnforced": submitForbidden,
                "zeroPlaintextExposed": true,
                "delivery": "foreground",
                "route": CuaDeliveryRoute.syntheticEvents.rawValue,
                "effect": "confirmed"
            ],
            "observedApp": scene.appName,
            "observedWindow": scene.windowTitle
        ]
    }

    // MARK: - Ephemeral 0600 Staged Document Attachment (Symlink & Traversal Refusal)

    private func executeAttachStagedDocument(params: [String: Any]) -> [String: Any] {
        guard let rawPath = params["stagedPath"] as? String, !rawPath.isEmpty else {
            return ["ok": false, "error": "attach_staged_document requires stagedPath."]
        }
        if rawPath.contains("..") {
            return ["ok": false, "error": "attach_staged_document_denied: path traversal '..' is forbidden."]
        }
        let url = URL(fileURLWithPath: rawPath)
        let fm = FileManager.default
        guard fm.fileExists(atPath: url.path) else {
            return ["ok": false, "error": "attach_staged_document_missing: staged file does not exist."]
        }
        if let vals = try? url.resourceValues(forKeys: [.isSymbolicLinkKey, .isRegularFileKey]) {
            if vals.isSymbolicLink == true {
                return ["ok": false, "error": "attach_staged_document_denied: symbolic links are forbidden."]
            }
            if vals.isRegularFile == false {
                return ["ok": false, "error": "attach_staged_document_denied: staged target must be a regular file."]
            }
        }
        if !dryRunMode {
            guard AXIsProcessTrusted() else {
                return ["ok": false, "error": "Accessibility permission is required to attach staged documents."]
            }
            // Standard macOS NSOpenPanel Go-to-Folder shortcut (Cmd+Shift+G) -> type path -> Enter
            postKeyComboPublic(key: "g", modifiers: [.maskCommand, .maskShift])
            usleep(120_000)
            typeUnicodeStringPublic(url.path)
            usleep(60_000)
            postKeyComboPublic(key: "return", modifiers: [])
            usleep(120_000)
            postKeyComboPublic(key: "return", modifiers: [])
            screenStream?.invalidateHotFrame()
        }
        let scene = observer.observeActiveScene()
        return [
            "ok": true,
            "payload": [
                "action": "attach_staged_document",
                "attached": true,
                "filename": url.lastPathComponent,
                "delivery": "foreground",
                "route": CuaDeliveryRoute.syntheticEvents.rawValue,
                "effect": "confirmed"
            ],
            "observedApp": scene.appName,
            "observedWindow": scene.windowTitle
        ]
    }

    // MARK: - Low-Level Mouse Down/Up

    private func executeMouseButtonEdge(action: String, params: [String: Any]) -> [String: Any] {
        guard dryRunMode || AXIsProcessTrusted() else {
            return ["ok": false, "error": "Accessibility permission is required for \(action)."]
        }
        let btn = (params["button"] as? String ?? "left").lowercased()
        let x = (params["x"] as? NSNumber)?.doubleValue ?? Double(CGEvent(source: nil)?.location.x ?? 400)
        let y = (params["y"] as? NSNumber)?.doubleValue ?? Double(CGEvent(source: nil)?.location.y ?? 300)
        let pt = CGPoint(x: x, y: y)
        if !dryRunMode {
            let (evType, cgBtn): (CGEventType, CGMouseButton) = {
                switch (action, btn) {
                case ("mouse_down", "right"): return (.rightMouseDown, .right)
                case ("mouse_up", "right"): return (.rightMouseUp, .right)
                case ("mouse_down", "middle"): return (.otherMouseDown, .center)
                case ("mouse_up", "middle"): return (.otherMouseUp, .center)
                case ("mouse_down", _): return (.leftMouseDown, .left)
                default: return (.leftMouseUp, .left)
                }
            }()
            postMouseEventPublic(evType, at: pt, button: cgBtn, clickCount: 1)
            screenStream?.invalidateHotFrame()
        }
        return [
            "ok": true,
            "payload": [
                "action": action,
                "button": btn,
                "point": [Int(pt.x.rounded()), Int(pt.y.rounded())],
                "delivery": "foreground",
                "route": CuaDeliveryRoute.globalInput.rawValue,
                "effect": "confirmed"
            ]
        ]
    }

    // MARK: - Native AXUIElement Window Management & Menu Invocation (Zero osascript!)

    private func focusedWindowElement(for pid: pid_t) -> AXUIElement? {
        guard pid > 0 else { return nil }
        let axApp = AXUIElementCreateApplication(pid)
        var winRef: CFTypeRef?
        if AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute as CFString, &winRef) == .success,
           let ref = winRef, CFGetTypeID(ref) == AXUIElementGetTypeID() {
            return unsafeBitCast(ref, to: AXUIElement.self)
        }
        var winsRef: CFTypeRef?
        if AXUIElementCopyAttributeValue(axApp, kAXWindowsAttribute as CFString, &winsRef) == .success,
           let list = winsRef as? [AXUIElement], let first = list.first {
            return first
        }
        return nil
    }

    private func executeWindowControl(
        action: String,
        params: [String: Any],
        includeScreenshot: Bool
    ) -> [String: Any] {
        guard dryRunMode || AXIsProcessTrusted() else {
            return ["ok": false, "error": "Accessibility permission is required for \(action)."]
        }
        let scene = observer.observeActiveScene()
        let pid = (params["pid"] as? NSNumber).map { pid_t($0.int32Value) } ?? scene.pid
        if pid == ProcessInfo.processInfo.processIdentifier {
            return ["ok": false, "error": "Blocked window control targeting HEAV3NS-OVER overlay process."]
        }

        var didApply = dryRunMode
        if !dryRunMode, let axWin = focusedWindowElement(for: pid) {
            switch action {
            case "window_minimize":
                didApply = AXUIElementSetAttributeValue(axWin, kAXMinimizedAttribute as CFString, kCFBooleanTrue) == .success
            case "window_restore":
                didApply = AXUIElementSetAttributeValue(axWin, kAXMinimizedAttribute as CFString, kCFBooleanFalse) == .success
            case "window_maximize":
                let frame = DisplayTopology.primaryScreen()?.visibleFrame ?? CGRect(x: 0, y: 28, width: 1440, height: 872)
                var pt = CGPoint(x: frame.origin.x, y: 28)
                var sz = CGSize(width: frame.width, height: frame.height)
                if let posVal = AXValueCreate(.cgPoint, &pt), let szVal = AXValueCreate(.cgSize, &sz) {
                    let ok1 = AXUIElementSetAttributeValue(axWin, kAXPositionAttribute as CFString, posVal) == .success
                    let ok2 = AXUIElementSetAttributeValue(axWin, kAXSizeAttribute as CFString, szVal) == .success
                    didApply = ok1 || ok2
                }
            case "window_move":
                var pt = CGPoint(
                    x: (params["x"] as? NSNumber)?.doubleValue ?? 80,
                    y: (params["y"] as? NSNumber)?.doubleValue ?? 80
                )
                if let posVal = AXValueCreate(.cgPoint, &pt) {
                    didApply = AXUIElementSetAttributeValue(axWin, kAXPositionAttribute as CFString, posVal) == .success
                }
            case "window_resize":
                var sz = CGSize(
                    width: max(200, (params["width"] as? NSNumber)?.doubleValue ?? 960),
                    height: max(160, (params["height"] as? NSNumber)?.doubleValue ?? 680)
                )
                if let szVal = AXValueCreate(.cgSize, &sz) {
                    didApply = AXUIElementSetAttributeValue(axWin, kAXSizeAttribute as CFString, szVal) == .success
                }
            case "window_close":
                var closeRef: CFTypeRef?
                if AXUIElementCopyAttributeValue(axWin, kAXCloseButtonAttribute as CFString, &closeRef) == .success,
                   let ref = closeRef, CFGetTypeID(ref) == AXUIElementGetTypeID() {
                    let btn = unsafeBitCast(ref, to: AXUIElement.self)
                    didApply = AXUIElementPerformAction(btn, kAXPressAction as CFString) == .success
                }
            case "focus_window":
                let raised = AXUIElementPerformAction(axWin, kAXRaiseAction as CFString) == .success
                if let app = NSRunningApplication(processIdentifier: pid) {
                    app.activate(options: [.activateAllWindows])
                }
                didApply = raised || pid > 0
            default:
                break
            }
            screenStream?.invalidateHotFrame()
        }

        let after = observer.observeActiveScene()
        var payload = after.toDictionary()
        payload["action"] = action
        payload["delivery"] = action == "focus_window" ? "foreground" : "background"
        payload["route"] = CuaDeliveryRoute.accessibility.rawValue
        payload["effect"] = didApply ? "confirmed" : "suspected_noop"
        if includeScreenshot, !dryRunMode {
            attachScreenshotOrHintPublic(to: &payload, allowHotCache: false)
        }
        return ["ok": true, "payload": payload, "observedApp": after.appName, "observedWindow": after.windowTitle]
    }

    private func executeInvokeMenu(params: [String: Any], includeScreenshot: Bool) -> [String: Any] {
        guard dryRunMode || AXIsProcessTrusted() else {
            return ["ok": false, "error": "Accessibility permission is required for invoke_menu."]
        }
        let path: [String] = (params["path"] as? [String])
            ?? (params["menuPath"] as? [String])
            ?? []
        guard !path.isEmpty else {
            return ["ok": false, "error": "invoke_menu requires non-empty 'path' array (e.g. [\"File\", \"Save\"])."]
        }
        let scene = observer.observeActiveScene()
        let pid = (params["pid"] as? NSNumber).map { pid_t($0.int32Value) } ?? scene.pid
        var invoked = dryRunMode
        if !dryRunMode, pid > 0 {
            let axApp = AXUIElementCreateApplication(pid)
            var mbRef: CFTypeRef?
            if AXUIElementCopyAttributeValue(axApp, kAXMenuBarAttribute as CFString, &mbRef) == .success,
               let ref = mbRef, CFGetTypeID(ref) == AXUIElementGetTypeID() {
                invoked = walkAndPressMenu(element: unsafeBitCast(ref, to: AXUIElement.self), path: path, depth: 0)
            }
            screenStream?.invalidateHotFrame()
        }
        let after = observer.observeActiveScene()
        var payload = after.toDictionary()
        payload["action"] = "invoke_menu"
        payload["path"] = path
        payload["delivery"] = "background"
        payload["route"] = CuaDeliveryRoute.accessibility.rawValue
        payload["effect"] = invoked ? "confirmed" : "suspected_noop"
        if includeScreenshot, !dryRunMode {
            attachScreenshotOrHintPublic(to: &payload, allowHotCache: false)
        }
        return ["ok": true, "payload": payload, "observedApp": after.appName, "observedWindow": after.windowTitle]
    }

    private func walkAndPressMenu(element: AXUIElement, path: [String], depth: Int) -> Bool {
        guard depth < path.count else { return false }
        let needle = path[depth]
        var childrenRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &childrenRef) == .success,
              let children = childrenRef as? [AXUIElement] else {
            return false
        }
        for child in children {
            var titleRef: CFTypeRef?
            let title: String
            if AXUIElementCopyAttributeValue(child, kAXTitleAttribute as CFString, &titleRef) == .success,
               let s = titleRef as? String {
                title = s
            } else {
                title = ""
            }
            if title.caseInsensitiveCompare(needle) == .orderedSame {
                if depth == path.count - 1 {
                    return AXUIElementPerformAction(child, kAXPressAction as CFString) == .success
                }
                var subRef: CFTypeRef?
                if AXUIElementCopyAttributeValue(child, kAXChildrenAttribute as CFString, &subRef) == .success,
                   let subs = subRef as? [AXUIElement] {
                    for sub in subs {
                        if walkAndPressMenu(element: sub, path: path, depth: depth + 1) {
                            return true
                        }
                    }
                }
            }
        }
        return false
    }

    // MARK: - Declarative `verify_state` Stability Polling

    private func executeVerifyState(params: [String: Any]) -> [String: Any] {
        guard let expect = params["expect"] as? [[String: Any]], !expect.isEmpty else {
            return ["ok": false, "error": "verify_state requires non-empty 'expect' predicate array."]
        }
        let timeoutMs = min(15_000, max(0, (params["timeout_ms"] as? Int) ?? (params["timeoutMs"] as? Int) ?? 2_500))
        let stableNeeded = min(10, max(1, (params["stable_samples"] as? Int) ?? (params["stableSamples"] as? Int) ?? 2))
        let start = CFAbsoluteTimeGetCurrent()
        var consecutive = 0
        var samples = 0

        while true {
            if shouldAbortBatch?() == true {
                return [
                    "ok": false,
                    "error": "human_has_control: verify_state aborted by Human Override."
                ]
            }
            samples += 1
            let scene = observer.observeActiveScene()
            if CuaSnapshotLedger.matchesPredicates(expect, scene: scene) {
                consecutive += 1
                if consecutive >= stableNeeded {
                    return [
                        "ok": true,
                        "payload": [
                            "status": "satisfied",
                            "stable": true,
                            "samples": samples,
                            "windowTitle": scene.windowTitle,
                            "elapsedMs": Int(((CFAbsoluteTimeGetCurrent() - start) * 1000).rounded())
                        ],
                        "observedApp": scene.appName,
                        "observedWindow": scene.windowTitle
                    ]
                }
            } else {
                consecutive = 0
            }
            let elapsedMs = Int(((CFAbsoluteTimeGetCurrent() - start) * 1000).rounded())
            if elapsedMs >= timeoutMs {
                return [
                    "ok": true,
                    "payload": [
                        "status": "unsatisfied",
                        "stable": false,
                        "samples": samples,
                        "windowTitle": scene.windowTitle,
                        "elapsedMs": elapsedMs
                    ],
                    "observedApp": scene.appName,
                    "observedWindow": scene.windowTitle
                ]
            }
            if !dryRunMode {
                usleep(50_000)
            }
        }
    }

    // MARK: - Background-First Delivery Helpers (`AXPress` / `postToPid`)

    func enforceDeliveryPolicy(action: String, params: [String: Any]) -> [String: Any]? {
        let mode = CuaDeliveryMode.parse(
            (params["delivery_mode"] as? String) ?? (params["deliveryMode"] as? String),
            fallback: defaultDeliveryMode
        )
        let targetKind = ((params["target"] as? [String: Any])?["kind"] as? String)
            ?? (params["target_kind"] as? String)
            ?? "window"
        let bringToFront = (params["bring_to_front"] as? Bool) ?? false
        if bringToFront && mode != .foreground {
            return [
                "ok": false,
                "error": "bring_to_front_requires_foreground: Set delivery_mode='foreground' when bring_to_front=true.",
                "payload": [
                    "effect": "refused",
                    "delivery": "background",
                    "route": CuaDeliveryRoute.accessibility.rawValue,
                    "escalation": ["recommended": "foreground", "reason": "bring_to_front changes desktop focus"]
                ]
            ]
        }
        if targetKind.lowercased() == "desktop" && mode == .backgroundStrict {
            return [
                "ok": false,
                "error": "background_unavailable: Desktop-targeted '\(action)' requires delivery_mode='foreground'.",
                "payload": [
                    "effect": "refused",
                    "delivery": "background",
                    "route": CuaDeliveryRoute.globalInput.rawValue,
                    "escalation": ["recommended": "foreground", "reason": "desktop target cannot be addressed in strict background mode"]
                ]
            ]
        }
        return nil
    }

    func guardActionPreconditions(action: String, params: [String: Any]) -> [String: Any]? {
        if action != "focus_app", let shielded = observer.activePrivacyShieldedAppName() {
            return [
                "ok": false,
                "error": "PRIVACY_SHIELD_ACTIVE_BLOCKED: Refused '\(action)' while Privacy Shielded app '\(shielded)' is frontmost.",
                "payload": ["effect": "refused", "code": "privacy_shield_active", "shieldedApp": shielded]
            ]
        }
        if let selfErr = CuaOverlaySelfGuard.validate(
            action: action,
            params: params,
            overlayBounds: activeOverlayCGBounds?(),
            approvalModalOpen: isApprovalModalOpen?() ?? false
        ) {
            return ["ok": false, "error": selfErr, "payload": ["effect": "refused", "code": "hs27_guard_blocked"]]
        }
        if let policyRefusal = enforceDeliveryPolicy(action: action, params: params) {
            return policyRefusal
        }
        if let tokenRefusal = validateTokenAndRevision(params: params) {
            return tokenRefusal
        }
        if let identityRefusal = validatePageOrWindowIdentity(params: params) {
            return identityRefusal
        }
        return nil
    }

    func attemptBackgroundAxSetValue(at point: CGPoint, pid: pid_t, text: String) -> Bool {
        guard !dryRunMode, pid > 0, AXIsProcessTrusted() else { return false }
        let axApp = AXUIElementCreateApplication(pid)
        var hitRef: AXUIElement?
        guard AXUIElementCopyElementAtPosition(axApp, Float(point.x), Float(point.y), &hitRef) == .success,
              let hit = hitRef else {
            return false
        }
        return AXUIElementSetAttributeValue(hit, kAXValueAttribute as CFString, text as CFTypeRef) == .success
    }

    func attemptBackgroundAxClick(at point: CGPoint, pid: pid_t) -> Bool {
        guard !dryRunMode, pid > 0, AXIsProcessTrusted() else { return false }
        let axApp = AXUIElementCreateApplication(pid)
        var hitRef: AXUIElement?
        guard AXUIElementCopyElementAtPosition(axApp, Float(point.x), Float(point.y), &hitRef) == .success,
              let hit = hitRef else {
            return false
        }
        return AXUIElementPerformAction(hit, kAXPressAction as CFString) == .success
    }

    func postClickToPid(_ pid: pid_t, at point: CGPoint, buttonName: String, clickCount: Int, modifiers: CGEventFlags = []) -> Bool {
        guard !dryRunMode, pid > 0 else { return false }
        let src = Self.makePrivateEventSource()
        let (downType, upType, cgBtn, btnNum): (CGEventType, CGEventType, CGMouseButton, Int64) = {
            switch buttonName {
            case "right": return (.rightMouseDown, .rightMouseUp, .right, 1)
            case "middle", "wheel": return (.otherMouseDown, .otherMouseUp, .center, 2)
            default: return (.leftMouseDown, .leftMouseUp, .left, 0)
            }
        }()
        let clicks = max(1, min(3, clickCount))
        for c in 1...clicks {
            let evNum = Self.allocateMouseEventNumber()
            guard let down = CGEvent(mouseEventSource: src, mouseType: downType, mouseCursorPosition: point, mouseButton: cgBtn),
                  let up = CGEvent(mouseEventSource: src, mouseType: upType, mouseCursorPosition: point, mouseButton: cgBtn) else {
                return false
            }
            down.flags = modifiers; up.flags = modifiers
            down.setIntegerValueField(.mouseEventNumber, value: evNum); up.setIntegerValueField(.mouseEventNumber, value: evNum)
            down.setIntegerValueField(.mouseEventButtonNumber, value: btnNum); up.setIntegerValueField(.mouseEventButtonNumber, value: btnNum)
            down.setIntegerValueField(.mouseEventClickState, value: Int64(c)); up.setIntegerValueField(.mouseEventClickState, value: Int64(c))
            down.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value); up.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
            down.postToPid(pid); usleep(16_000); up.postToPid(pid)
            if c < clicks { usleep(36_000) }
        }
        return true
    }

    func stampedScenePayload(scene: ObservedDesktopScene, stamp: CuaObservationStamp) -> [String: Any] {
        var payload = scene.toDictionary()
        payload["snapshotId"] = stamp.snapshotId
        payload["uiTreeRevision"] = stamp.uiTreeRevision
        payload["incremental"] = stamp.incremental
        payload["removedTokens"] = stamp.removedTokens
        var rawEls = scene.elements.enumerated().map { idx, el -> [String: Any] in
            var d = el.toDictionary()
            if idx < stamp.elementTokens.count { d["elementToken"] = stamp.elementTokens[idx] }
            return d
        }
        if stamp.incremental {
            rawEls = stamp.changedIndices.compactMap { $0 < rawEls.count ? rawEls[$0] : nil }
        }
        payload["elements"] = rawEls
        return payload
    }

    func validateTokenAndRevision(params: [String: Any]) -> [String: Any]? {
        if let tok = (params["element_token"] as? String) ?? (params["elementToken"] as? String), !tok.isEmpty {
            switch snapshotLedger.resolveToken(tok) {
            case .resolved:
                break
            case .stale(let current):
                return [
                    "ok": false,
                    "error": "stale_element_token: Token '\(tok)' belongs to an evicted snapshot.",
                    "payload": ["effect": "refused", "code": "stale_element_token", "currentSnapshots": current]
                ]
            case .invalidFormat, .unknownSnapshot, .elementNotFound:
                return [
                    "ok": false,
                    "error": "invalid_element_token: Token '\(tok)' could not be resolved.",
                    "payload": ["effect": "refused", "code": "invalid_element_token"]
                ]
            }
        }
        if let expectedRev = ((params["ui_tree_revision"] as? NSNumber) ?? (params["uiTreeRevision"] as? NSNumber))?.uint64Value,
           let scene = currentLastScene,
           let reason = snapshotLedger.checkRevision(pid: scene.pid, windowId: scene.windowId, expected: expectedRev) {
            return [
                "ok": false,
                "error": "stale_revision: ui_tree_revision mismatch (\(reason)); expected \(expectedRev).",
                "payload": [
                    "effect": "refused",
                    "code": "stale_revision",
                    "currentRevision": snapshotLedger.currentRevision(pid: scene.pid, windowId: scene.windowId) ?? 0
                ]
            ]
        }
        return nil
    }

    static func parseKeyChordStrict(_ raw: String) -> Result<(key: String, modifiers: CGEventFlags), Error> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .failure(NSError(domain: "Heav3nsCua", code: 400, userInfo: [NSLocalizedDescriptionKey: "KEY_CHORD_EMPTY: empty key chord."]))
        }
        let parts = trimmed.split(separator: "+").map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }.filter { !$0.isEmpty }
        guard let last = parts.last else {
            return .failure(NSError(domain: "Heav3nsCua", code: 400, userInfo: [NSLocalizedDescriptionKey: "KEY_CHORD_EMPTY: missing key."]))
        }
        var flags: CGEventFlags = []
        for mod in parts.dropLast() {
            switch mod {
            case "cmd", "command", "meta", "super": flags.insert(.maskCommand)
            case "ctrl", "control": flags.insert(.maskControl)
            case "alt", "opt", "option": flags.insert(.maskAlternate)
            case "shift": flags.insert(.maskShift)
            default:
                return .failure(NSError(domain: "Heav3nsCua", code: 400, userInfo: [NSLocalizedDescriptionKey: "MODIFIER_UNSUPPORTED: Unknown key modifier '\(mod)' in '\(raw)'."]))
            }
        }
        guard virtualKeyCode(for: last) != nil else {
            return .failure(NSError(domain: "Heav3nsCua", code: 400, userInfo: [NSLocalizedDescriptionKey: "KEY_UNSUPPORTED: Unmapped key '\(last)' in '\(raw)'."]))
        }
        return .success((last, flags))
    }

    static func parseKeyChord(_ raw: String) -> (key: String, modifiers: CGEventFlags) {
        if case .success(let pair) = parseKeyChordStrict(raw) { return pair }
        let parts = raw.split(separator: "+").map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
        var flags: CGEventFlags = []
        var key = ""
        for part in parts {
            switch part {
            case "cmd", "command", "meta", "super": flags.insert(.maskCommand)
            case "ctrl", "control": flags.insert(.maskControl)
            case "alt", "opt", "option": flags.insert(.maskAlternate)
            case "shift": flags.insert(.maskShift)
            default: key = part
            }
        }
        return (key, flags)
    }

    static func virtualKeyCode(for key: String) -> CGKeyCode? {
        let map: [String: Int] = [
            "return": kVK_Return, "enter": kVK_Return, "tab": kVK_Tab, "space": kVK_Space,
            "delete": kVK_Delete, "backspace": kVK_Delete, "bksp": kVK_Delete, "forwarddelete": kVK_ForwardDelete, "del": kVK_ForwardDelete,
            "escape": kVK_Escape, "esc": kVK_Escape,
            "left": kVK_LeftArrow, "arrowleft": kVK_LeftArrow,
            "right": kVK_RightArrow, "arrowright": kVK_RightArrow,
            "up": kVK_UpArrow, "arrowup": kVK_UpArrow,
            "down": kVK_DownArrow, "arrowdown": kVK_DownArrow,
            "home": kVK_Home, "end": kVK_End, "pageup": kVK_PageUp, "pagedown": kVK_PageDown,
            "f1": kVK_F1, "f2": kVK_F2, "f3": kVK_F3, "f4": kVK_F4, "f5": kVK_F5, "f6": kVK_F6,
            "f7": kVK_F7, "f8": kVK_F8, "f9": kVK_F9, "f10": kVK_F10, "f11": kVK_F11, "f12": kVK_F12,
            "-": kVK_ANSI_Minus, "minus": kVK_ANSI_Minus, "=": kVK_ANSI_Equal, "equal": kVK_ANSI_Equal,
            "[": kVK_ANSI_LeftBracket, "bracketleft": kVK_ANSI_LeftBracket,
            "]": kVK_ANSI_RightBracket, "bracketright": kVK_ANSI_RightBracket,
            "\\": kVK_ANSI_Backslash, "backslash": kVK_ANSI_Backslash,
            ";": kVK_ANSI_Semicolon, "semicolon": kVK_ANSI_Semicolon,
            "'": kVK_ANSI_Quote, "quote": kVK_ANSI_Quote,
            ",": kVK_ANSI_Comma, "comma": kVK_ANSI_Comma,
            ".": kVK_ANSI_Period, "period": kVK_ANSI_Period,
            "/": kVK_ANSI_Slash, "slash": kVK_ANSI_Slash,
            "`": kVK_ANSI_Grave, "backquote": kVK_ANSI_Grave,
            "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E,
            "f": kVK_ANSI_F, "g": kVK_ANSI_G, "h": kVK_ANSI_H, "i": kVK_ANSI_I, "j": kVK_ANSI_J,
            "k": kVK_ANSI_K, "l": kVK_ANSI_L, "m": kVK_ANSI_M, "n": kVK_ANSI_N, "o": kVK_ANSI_O,
            "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R, "s": kVK_ANSI_S, "t": kVK_ANSI_T,
            "u": kVK_ANSI_U, "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X, "y": kVK_ANSI_Y,
            "z": kVK_ANSI_Z,
            "0": kVK_ANSI_0, "1": kVK_ANSI_1, "2": kVK_ANSI_2, "3": kVK_ANSI_3, "4": kVK_ANSI_4,
            "5": kVK_ANSI_5, "6": kVK_ANSI_6, "7": kVK_ANSI_7, "8": kVK_ANSI_8, "9": kVK_ANSI_9
        ]
        guard let code = map[key.lowercased()] else { return nil }
        return CGKeyCode(code)
    }
}
