// [LAYER: INFRASTRUCTURE]
import AppKit
import Carbon
import CoreGraphics
import Foundation

/// Dedicated Pass 24–25 input-fidelity, private `CGEventSource`, `.flagsChanged` modifier
/// transitions, element-to-element drag trajectory interpolation, and page/window identity
/// revalidation helpers for `MacOSDesktopDriver`.
extension MacOSDesktopDriver {

    private static let mouseEventNumberLock = NSLock()
    private static var nextMouseEventNumber: Int64 = 1

    static func allocateMouseEventNumber() -> Int64 {
        mouseEventNumberLock.lock(); defer { mouseEventNumberLock.unlock() }
        let n = nextMouseEventNumber
        nextMouseEventNumber += 1
        return n
    }

    static func makePrivateEventSource() -> CGEventSource? {
        CGEventSource(stateID: .privateState)
    }

    private static func flagBit(for vk: CGKeyCode) -> CGEventFlags {
        switch Int(vk) {
        case kVK_Option: return .maskAlternate
        case kVK_Control: return .maskControl
        case kVK_Shift: return .maskShift
        case kVK_Command: return .maskCommand
        default: return []
        }
    }

    /// Revalidates live active window/app identity against caller-supplied expectations before
    /// dispatching mutating desktop input (eliminates wrong-tab/wrong-window actions after drift).
    func validatePageOrWindowIdentity(params: [String: Any]) -> [String: Any]? {
        if (params["allow_page_change"] as? Bool) == true || (params["allowPageChange"] as? Bool) == true {
            return nil
        }
        let expApp = ((params["expected_app"] as? String) ?? (params["expectedApp"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let expTitle = ((params["expected_window_title"] as? String) ?? (params["expectedWindowTitle"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let expWinId = ((params["expected_window_id"] as? String) ?? (params["expectedWindowId"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !expApp.isEmpty || !expTitle.isEmpty || !expWinId.isEmpty else { return nil }
        let live = observer.observeActiveScene()
        if !expApp.isEmpty && live.appName.localizedCaseInsensitiveCompare(expApp) != .orderedSame {
            return [
                "ok": false,
                "error": "PAGE_IDENTITY_CHANGED: Active app changed from '\(expApp)' to '\(live.appName)'. Re-observe before acting.",
                "payload": ["effect": "refused", "code": "page_identity_changed", "expectedApp": expApp, "actualApp": live.appName]
            ]
        }
        if !expWinId.isEmpty && live.windowId != expWinId {
            return [
                "ok": false,
                "error": "PAGE_TAB_CHANGED: Active window changed from '\(expWinId)' to '\(live.windowId)'. Re-observe before acting.",
                "payload": ["effect": "refused", "code": "page_tab_changed", "expectedWindowId": expWinId, "actualWindowId": live.windowId]
            ]
        }
        if !expTitle.isEmpty && !live.windowTitle.localizedCaseInsensitiveContains(expTitle) {
            return [
                "ok": false,
                "error": "PAGE_IDENTITY_CHANGED: Active window title drifted from '\(expTitle)' to '\(live.windowTitle)'. Re-observe before acting.",
                "payload": ["effect": "refused", "code": "page_identity_changed", "expectedTitle": expTitle, "actualTitle": live.windowTitle]
            ]
        }
        return nil
    }

    /// Strictly parses modifier tokens for mouse gestures (`modifiers: ["alt","shift"]`, `"Alt+Shift"`,
    /// or boolean flags). Refuses unknown modifiers fail-closed instead of silently downgrading.
    static func parseMouseModifiersStrict(params: [String: Any]) -> Result<CGEventFlags, Error> {
        var flags: CGEventFlags = []
        var tokens = [String]()
        if let arr = params["modifiers"] as? [String] {
            tokens.append(contentsOf: arr)
        } else if let str = params["modifiers"] as? String, !str.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            tokens.append(contentsOf: str.split { $0 == "+" || $0 == "," || $0 == " " }.map(String.init))
        }
        for raw in tokens {
            let t = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if t.isEmpty { continue }
            switch t {
            case "alt", "opt", "option": flags.insert(.maskAlternate)
            case "cmd", "command", "meta", "super": flags.insert(.maskCommand)
            case "ctrl", "control": flags.insert(.maskControl)
            case "shift": flags.insert(.maskShift)
            default:
                return .failure(NSError(domain: "Heav3nsCua", code: 400, userInfo: [
                    NSLocalizedDescriptionKey: "MODIFIER_UNSUPPORTED: Unknown mouse modifier '\(t)'. Allowed: alt/option, cmd/meta, ctrl, shift."
                ]))
            }
        }
        if (params["alt"] as? Bool) == true || (params["option"] as? Bool) == true { flags.insert(.maskAlternate) }
        if (params["cmd"] as? Bool) == true || (params["meta"] as? Bool) == true { flags.insert(.maskCommand) }
        if (params["ctrl"] as? Bool) == true || (params["control"] as? Bool) == true { flags.insert(.maskControl) }
        if (params["shift"] as? Bool) == true { flags.insert(.maskShift) }
        return .success(flags)
    }

    /// Maps active `CGEventFlags` to ordered physical macOS modifier virtual keycodes.
    static func modifierVirtualKeyCodes(for flags: CGEventFlags) -> [CGKeyCode] {
        var vks = [CGKeyCode]()
        if flags.contains(.maskControl) { vks.append(CGKeyCode(kVK_Control)) }
        if flags.contains(.maskAlternate) { vks.append(CGKeyCode(kVK_Option)) }
        if flags.contains(.maskShift) { vks.append(CGKeyCode(kVK_Shift)) }
        if flags.contains(.maskCommand) { vks.append(CGKeyCode(kVK_Command)) }
        return vks
    }

    /// Emits spec-compliant macOS `.flagsChanged` cumulative modifier transitions on a private
    /// `CGEventSource` so AppKit, Chromium, and Electron never drop `Alt`/Option shortcuts.
    func postModifierKeysTransition(_ flags: CGEventFlags, keyDown: Bool, source: CGEventSource? = nil) {
        let vks = Self.modifierVirtualKeyCodes(for: flags)
        guard !vks.isEmpty else { return }
        let src = source ?? Self.makePrivateEventSource()
        var running: CGEventFlags = keyDown ? [] : flags
        let ordered = keyDown ? vks : Array(vks.reversed())
        for vk in ordered {
            let bit = Self.flagBit(for: vk)
            if keyDown { running.insert(bit) } else { running.remove(bit) }
            if let ev = CGEvent(keyboardEventSource: src, virtualKey: vk, keyDown: keyDown) {
                ev.type = .flagsChanged
                ev.flags = running
                ev.setIntegerValueField(.eventSourceUserData, value: AgentSyntheticEventTag.value)
                ev.post(tap: .cghidEventTap)
            }
        }
        usleep(6_000)
    }

    /// Plans breakaway-initiating minimum-jerk interpolated drag waypoints between two points
    /// (supports element-to-element drag by resolving `from_*` / `to_*` locators).
    func resolveAndInterpolateDragPath(params: [String: Any]) -> [CGPoint] {
        let explicit = Self.extractDragPath(params: params)
        if explicit.count > 2 {
            return explicit
        }
        let pair: (CGPoint, CGPoint)? = {
            if explicit.count == 2 {
                return (explicit[0], explicit[1])
            }
            let fromSub = Self.extractEndpointSubParams(params: params, side: "from")
            let toSub = Self.extractEndpointSubParams(params: params, side: "to")
            guard let f = resolveExplicitTargetPublic(params: fromSub) ?? Self.extractPointOnly(fromSub),
                  let t = resolveExplicitTargetPublic(params: toSub) ?? Self.extractPointOnly(toSub) else {
                return nil
            }
            return (f.0, t.0)
        }()
        guard let (start, end) = pair else { return [] }
        let dx = end.x - start.x
        let dy = end.y - start.y
        let dist = hypot(dx, dy)
        guard dist >= 1.0 else { return [] }
        let steps = min(24, max(8, Int((dist / 36.0).rounded())))
        var pts = [start]
        if dist > 8.0 {
            pts.append(CGPoint(x: start.x + (dx / dist) * 6.0, y: start.y + (dy / dist) * 6.0))
        }
        for i in 1...steps {
            let u = Double(i) / Double(steps)
            let e = u * u * u * (10.0 + u * (-15.0 + 6.0 * u))
            pts.append(i == steps ? end : CGPoint(x: start.x + dx * e, y: start.y + dy * e))
        }
        return pts
    }

    private static func extractEndpointSubParams(params: [String: Any], side: String) -> [String: Any] {
        var sub = (params[side] as? [String: Any]) ?? [:]
        if let arr = params[side] as? [NSNumber], arr.count >= 2 {
            sub["x"] = arr[0]; sub["y"] = arr[1]
        }
        for (snake, camel) in [("element_token", "ElementToken"), ("som_id", "SomId"), ("element_id", "ElementId"), ("label", "Label"), ("ref", "Ref"), ("x", "X"), ("y", "Y")] {
            if let v = params["\(side)_\(snake)"] ?? params["\(side)\(camel)"] {
                sub[snake] = v
            }
        }
        return sub
    }

    private static func extractPointOnly(_ sub: [String: Any]) -> (CGPoint, CGRect?, String)? {
        guard let x = (sub["x"] as? NSNumber)?.doubleValue,
              let y = (sub["y"] as? NSNumber)?.doubleValue else { return nil }
        return (CGPoint(x: x, y: y), nil, "point")
    }

    /// Executes a continuous smooth trackpad scroll gesture with explicit `.flagsChanged` modifier
    /// bracketing on a private `CGEventSource` (never silently drops modifiers).
    func performModifiedSmoothScroll(at point: CGPoint?, deltaX: Int32, deltaY: Int32, modifiers: CGEventFlags) {
        let src = Self.makePrivateEventSource()
        if let pt = point {
            postMouseEventInternal(.mouseMoved, at: pt, button: .left, clickCount: 1, modifiers: modifiers, source: src, eventNumber: nil)
        }
        postModifierKeysTransition(modifiers, keyDown: true, source: src)
        defer { postModifierKeysTransition(modifiers, keyDown: false, source: src) }
        CuaCursorMotion.postSmoothTrackpadScroll(
            at: point,
            deltaX: deltaX,
            deltaY: deltaY,
            modifiers: modifiers,
            source: src,
            shouldAbort: shouldAbortBatch
        )
    }

    /// Checks both macOS Accessibility (`AXIsProcessTrusted`) and Quartz HID PostEvent
    /// (`CGPreflightPostEventAccess`) fail-closed before posting synthetic events.
    static func isHidInputAuthorized() -> Bool {
        AXIsProcessTrusted() && CGPreflightPostEventAccess()
    }

    /// Returns a structured fail-closed TCC refusal response with official Apple System Settings
    /// deep-link and zero-TCC Chrome CDP fallback guidance (never bypasses TCC).
    static func tccRefusalResponse(for actionVerb: String) -> [String: Any] {
        let tcc = probeTccPreflight()
        return [
            "ok": false,
            "error": "MACOS_ACCESSIBILITY_PERMISSION_REQUIRED: Accessibility & PostEvent permissions are required to \(actionVerb). Grant access in System Settings -> Privacy & Security -> Accessibility, or route web tasks through zero-TCC browser_use (Chrome CDP).",
            "payload": [
                "effect": "refused",
                "code": "macos_accessibility_permission_required",
                "settingsDeepLink": "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                "zeroTccFallback": "browser_use (Chrome CDP)",
                "tccPreflight": tcc
            ]
        ]
    }

    /// Returns a structured sanctioned macOS TCC pre-flight snapshot with System Settings guidance.
    static func probeTccPreflight() -> [String: Any] {
        let ax = AXIsProcessTrusted()
        let post = CGPreflightPostEventAccess()
        let listen = CGPreflightListenEventAccess()
        let screen = CGPreflightScreenCaptureAccess()
        var remediation = [String]()
        var deepLinks = [String]()
        if !ax || !post {
            deepLinks.append("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            remediation.append("Enable Accessibility in System Settings -> Privacy & Security -> Accessibility (or route web tasks via zero-TCC Chrome CDP).")
        }
        if !listen {
            deepLinks.append("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
            remediation.append("Enable Input Monitoring in System Settings -> Privacy & Security -> Input Monitoring.")
        }
        if !screen {
            deepLinks.append("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            remediation.append("Enable Screen Recording in System Settings -> Privacy & Security -> Screen Recording.")
        }
        return [
            "accessibilityTrusted": ax,
            "postEventGranted": post,
            "listenEventGranted": listen,
            "screenCaptureGranted": screen,
            "readyForHidDispatch": ax && post,
            "readyForWindowServerLoopback": ax && post && listen,
            "settingsDeepLinks": deepLinks,
            "zeroTccCapabilities": ["chrome_cdp_browser_automation", "clipboard_read_write", "app_activation_nsworkspace"],
            "remediation": remediation
        ]
    }

    /// Executes a zero-side-effect live macOS WindowServer `CGEvent.post(tap: .cghidEventTap)` ->
    /// `CGEvent.tapCreate(tap: .cghidEventTap, ...)` loopback self-test (`E4`).
    /// Strictly respects macOS TCC (returns `windowServerLoopbackVerified: false` if unauthorized)
    /// and swallows ONLY events bearing this invocation's unique 64-bit diagnostic `probeTag`.
    static func runWindowServerLoopbackProbe() -> [String: Any] {
        let tcc = probeTccPreflight()
        guard (tcc["readyForWindowServerLoopback"] as? Bool) == true else {
            return ["evidenceLevel": "E3_tcc_unavailable", "tcc": tcc, "windowServerLoopbackVerified": false]
        }
        final class Box: @unchecked Sendable {
            let probeTag: Int64
            let lock = NSLock()
            var captured: [(type: CGEventType, flags: UInt64, clickState: Int64, evNum: Int64, keycode: Int64, isCont: Int64, phase: Int64)] = []
            var tapPort: CFMachPort?
            var runLoop: CFRunLoop?
            var tapFailed = false
            init(tag: Int64) { self.probeTag = tag }
        }
        let pidPart = Int64(ProcessInfo.processInfo.processIdentifier & 0xFFFF) << 16
        let seqPart = allocateMouseEventNumber() & 0xFFFF
        let probeTag: Int64 = (0x4845_4158 << 32) | pidPart | seqPart
        let box = Box(tag: probeTag)
        let cursor = CGEvent(source: nil)?.location ?? CGPoint(x: 240, y: 240)
        let readySem = DispatchSemaphore(value: 0)
        let doneSem = DispatchSemaphore(value: 0)

        let mask: CGEventMask = (1 << CGEventType.leftMouseDown.rawValue)
            | (1 << CGEventType.leftMouseUp.rawValue)
            | (1 << CGEventType.leftMouseDragged.rawValue)
            | (1 << CGEventType.keyDown.rawValue)
            | (1 << CGEventType.keyUp.rawValue)
            | (1 << CGEventType.flagsChanged.rawValue)
            | (1 << CGEventType.scrollWheel.rawValue)

        let thread = Thread {
            let rawBox = Unmanaged.passUnretained(box).toOpaque()
            defer { doneSem.signal() }
            let cb: CGEventTapCallBack = { _, type, event, refcon in
                guard let refcon else { return Unmanaged.passUnretained(event) }
                let b = Unmanaged<Box>.fromOpaque(refcon).takeUnretainedValue()
                if type == .tapDisabledByTimeout, let port = b.tapPort {
                    CGEvent.tapEnable(tap: port, enable: true)
                    return Unmanaged.passUnretained(event)
                }
                if event.getIntegerValueField(.eventSourceUserData) == b.probeTag {
                    let isCont = CGEventField(rawValue: 88).map { event.getIntegerValueField($0) } ?? 0
                    let phase = CGEventField(rawValue: 99).map { event.getIntegerValueField($0) } ?? 0
                    b.lock.lock()
                    b.captured.append((
                        type,
                        event.flags.rawValue,
                        event.getIntegerValueField(.mouseEventClickState),
                        event.getIntegerValueField(.mouseEventNumber),
                        event.getIntegerValueField(.keyboardEventKeycode),
                        isCont,
                        phase
                    ))
                    b.lock.unlock()
                    return nil // swallow ONLY tagged probe event before any app window sees it!
                }
                return Unmanaged.passUnretained(event)
            }
            guard let port = CGEvent.tapCreate(
                tap: .cghidEventTap,
                place: .headInsertEventTap,
                options: .defaultTap,
                eventsOfInterest: mask,
                callback: cb,
                userInfo: rawBox
            ) else {
                box.tapFailed = true
                readySem.signal()
                return
            }
            box.tapPort = port
            let src = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0)
            let rl = CFRunLoopGetCurrent()
            box.runLoop = rl
            CFRunLoopAddSource(rl, src, .commonModes)
            CGEvent.tapEnable(tap: port, enable: true)
            readySem.signal()
            CFRunLoopRunInMode(.defaultMode, 0.75, false)
            CGEvent.tapEnable(tap: port, enable: false)
            CFMachPortInvalidate(port)
        }
        thread.start()
        _ = readySem.wait(timeout: .now() + 0.4)
        if box.tapFailed {
            _ = doneSem.wait(timeout: .now() + 0.5)
            return ["evidenceLevel": "E3_tap_create_refused", "tcc": tcc, "windowServerLoopbackVerified": false]
        }

        let src = makePrivateEventSource()
        let altShift: CGEventFlags = [.maskAlternate, .maskShift]
        func postFlag(_ vk: CGKeyCode, down: Bool, flags: CGEventFlags) {
            if let ev = CGEvent(keyboardEventSource: src, virtualKey: vk, keyDown: down) {
                ev.type = .flagsChanged; ev.flags = flags
                ev.setIntegerValueField(.eventSourceUserData, value: probeTag)
                ev.post(tap: .cghidEventTap)
            }
        }
        func postMouse(_ type: CGEventType, clickState: Int64, evNum: Int64, flags: CGEventFlags) {
            if let ev = CGEvent(mouseEventSource: src, mouseType: type, mouseCursorPosition: cursor, mouseButton: .left) {
                ev.flags = flags
                ev.setIntegerValueField(.eventSourceUserData, value: probeTag)
                ev.setIntegerValueField(.mouseEventNumber, value: evNum)
                ev.setIntegerValueField(.mouseEventClickState, value: clickState)
                ev.post(tap: .cghidEventTap)
            }
        }
        // Double-click Alt+Shift, Alt+Left key chord, correlated drag, modified continuous scroll
        postFlag(CGKeyCode(kVK_Option), down: true, flags: .maskAlternate)
        postFlag(CGKeyCode(kVK_Shift), down: true, flags: altShift)
        postMouse(.leftMouseDown, clickState: 1, evNum: 901, flags: altShift)
        postMouse(.leftMouseUp, clickState: 1, evNum: 901, flags: altShift)
        postMouse(.leftMouseDown, clickState: 2, evNum: 902, flags: altShift)
        postMouse(.leftMouseUp, clickState: 2, evNum: 902, flags: altShift)
        postFlag(CGKeyCode(kVK_Shift), down: false, flags: .maskAlternate)
        postFlag(CGKeyCode(kVK_Option), down: false, flags: [])
        if let kd = CGEvent(keyboardEventSource: src, virtualKey: CGKeyCode(kVK_LeftArrow), keyDown: true),
           let ku = CGEvent(keyboardEventSource: src, virtualKey: CGKeyCode(kVK_LeftArrow), keyDown: false) {
            kd.flags = .maskAlternate; ku.flags = .maskAlternate
            kd.setIntegerValueField(.eventSourceUserData, value: probeTag)
            ku.setIntegerValueField(.eventSourceUserData, value: probeTag)
            kd.post(tap: .cghidEventTap); ku.post(tap: .cghidEventTap)
        }
        postMouse(.leftMouseDown, clickState: 1, evNum: 903, flags: .maskAlternate)
        postMouse(.leftMouseDragged, clickState: 1, evNum: 903, flags: .maskAlternate)
        postMouse(.leftMouseUp, clickState: 1, evNum: 903, flags: .maskAlternate)
        for (dy, ph): (Int32, Int64) in [(-12, 1), (-24, 2), (-12, 4)] {
            if let sv = CGEvent(scrollWheelEvent2Source: src, units: .pixel, wheelCount: 2, wheel1: dy, wheel2: 0, wheel3: 0) {
                sv.flags = .maskAlternate; sv.location = cursor
                sv.setIntegerValueField(.eventSourceUserData, value: probeTag)
                if let f = CGEventField(rawValue: 88) { sv.setIntegerValueField(f, value: 1) }
                if let f = CGEventField(rawValue: 99) { sv.setIntegerValueField(f, value: ph) }
                sv.post(tap: .cghidEventTap)
            }
        }

        let deadline = Date().addingTimeInterval(0.45)
        while Date() < deadline {
            box.lock.lock(); let c = box.captured.count; box.lock.unlock()
            if c >= 16 { break }
            usleep(10_000)
        }
        if let rl = box.runLoop { CFRunLoopStop(rl) }
        _ = doneSem.wait(timeout: .now() + 0.5)

        box.lock.lock(); let evs = box.captured; box.lock.unlock()
        let dcOk = evs.contains { $0.type == .leftMouseDown && $0.clickState == 2 && $0.evNum == 902 && ($0.flags & altShift.rawValue) == altShift.rawValue }
        let altLeftOk = evs.contains { $0.type == .keyDown && $0.keycode == Int64(kVK_LeftArrow) && ($0.flags & CGEventFlags.maskAlternate.rawValue) != 0 }
        let flagsOk = evs.contains { $0.type == .flagsChanged && ($0.flags & CGEventFlags.maskAlternate.rawValue) != 0 }
        let dragOk = [CGEventType.leftMouseDown, .leftMouseDragged, .leftMouseUp].allSatisfy { ty in
            evs.contains { $0.type == ty && $0.evNum == 903 && ($0.flags & CGEventFlags.maskAlternate.rawValue) != 0 }
        }
        let scrollOk = [Int64(1), 2, 4].allSatisfy { ph in
            evs.contains { $0.type == .scrollWheel && $0.isCont == 1 && $0.phase == ph && ($0.flags & CGEventFlags.maskAlternate.rawValue) != 0 }
        }
        let allOk = dcOk && altLeftOk && flagsOk && dragOk && scrollOk
        return [
            "evidenceLevel": allOk ? "E4_live_windowserver_tap_verified" : "E4_partial",
            "tcc": tcc,
            "windowServerLoopbackVerified": allOk,
            "capturedCount": evs.count,
            "doubleClickAltShiftVerified": dcOk,
            "altLeftShortcutVerified": altLeftOk,
            "flagsChangedTransitionsVerified": flagsOk,
            "dragCorrelatedEventNumberVerified": dragOk,
            "modifiedSmoothScrollVerified": scrollOk
        ]
    }

    /// Executes a breakaway-interpolated drag gesture with a single private `CGEventSource`,
    /// correlated monotonic `mouseEventNumber`, `defer`-protected modifier release, and mid-drag
    /// Human Override safe abort (immediately releases the mouse button at the last reached point).
    /// Returns `true` if completed, or `false` if safely aborted mid-drag due to Human Override.
    func performCorrelatedDragGesture(points: [CGPoint], modifiers: CGEventFlags) -> Bool {
        guard let start = points.first, let end = points.last else { return false }
        let src = Self.makePrivateEventSource()
        let evNum = Self.allocateMouseEventNumber()
        postMouseEventInternal(.mouseMoved, at: start, button: .left, clickCount: 1, modifiers: modifiers, source: src, eventNumber: nil)
        postModifierKeysTransition(modifiers, keyDown: true, source: src)
        defer { postModifierKeysTransition(modifiers, keyDown: false, source: src) }
        postMouseEventInternal(.leftMouseDown, at: start, button: .left, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
        usleep(20_000)
        var lastPt = start
        for pt in points.dropFirst() {
            if shouldAbortBatch?() == true {
                postMouseEventInternal(.leftMouseUp, at: lastPt, button: .left, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
                return false
            }
            usleep(12_000)
            postMouseEventInternal(.leftMouseDragged, at: pt, button: .left, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
            lastPt = pt
        }
        usleep(22_000)
        postMouseEventInternal(.leftMouseUp, at: end, button: .left, clickCount: 1, modifiers: modifiers, source: src, eventNumber: evNum)
        return true
    }
}
