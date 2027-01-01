// [LAYER: INFRASTRUCTURE]
import ApplicationServices
import AppKit
import CoreGraphics
import Foundation

struct ObservedUIElement: Equatable {
    let id: String
    let somId: Int
    let role: String
    let label: String
    let value: String
    let bounds: CGRect
    let enabled: Bool
    let focused: Bool
    let isSecureField: Bool

    func toDictionary() -> [String: Any] {
        [
            "id": id,
            "somId": somId,
            "role": role,
            "label": label,
            "value": isSecureField ? "[REDACTED]" : value,
            "bounds": [
                Int(bounds.origin.x.rounded()),
                Int(bounds.origin.y.rounded()),
                Int(bounds.size.width.rounded()),
                Int(bounds.size.height.rounded())
            ],
            "enabled": enabled,
            "focused": focused,
            "isSecureField": isSecureField
        ]
    }
}

struct ObservedDesktopScene: Equatable {
    let appName: String
    let bundleId: String
    let pid: pid_t
    let windowTitle: String
    let windowId: String
    let resolution: CGSize
    let cursor: CGPoint
    let elements: [ObservedUIElement]
    let timestampMs: UInt64
    let elementsComplete: Bool

    init(
        appName: String,
        bundleId: String,
        pid: pid_t,
        windowTitle: String,
        windowId: String,
        resolution: CGSize,
        cursor: CGPoint,
        elements: [ObservedUIElement],
        timestampMs: UInt64,
        elementsComplete: Bool = true
    ) {
        self.appName = appName
        self.bundleId = bundleId
        self.pid = pid
        self.windowTitle = windowTitle
        self.windowId = windowId
        self.resolution = resolution
        self.cursor = cursor
        self.elements = elements
        self.timestampMs = timestampMs
        self.elementsComplete = elementsComplete
    }

    func toDictionary() -> [String: Any] {
        [
            "app": appName,
            "targetApp": appName,
            "bundleId": bundleId,
            "pid": Int(pid),
            "windowTitle": windowTitle,
            "windowId": windowId,
            "resolution": [Int(resolution.width.rounded()), Int(resolution.height.rounded())],
            "cursor": [Int(cursor.x.rounded()), Int(cursor.y.rounded())],
            "setOfMarksCount": elements.count,
            "elementsComplete": elementsComplete,
            "elements": elements.map { $0.toDictionary() },
            "timestampMs": timestampMs
        ]
    }
}

/// Real macOS Accessibility (`AXUIElement`) & Window observer that strictly excludes the
/// `HEAV3NS-OVER` overlay process (`selfPID`) so the agent sees only the user's underlying apps.
final class MacOSAccessibilityObserver {
    private let selfPID: pid_t
    private let maxDepth: Int
    private let maxElements: Int
    private let axMessagingTimeoutSeconds: Float = 0.25
    private let walkBudgetSeconds: TimeInterval = 0.45
    private let optInLock = NSLock()
    private var enhancedUiOptedPids: Set<pid_t> = []
    let privacyShield: PrivacyShieldStore
    /// Test hook permitting deterministic Privacy Shield enforcement tests without launching a vault app.
    var testFrontmostAppOverride: (name: String, bundleId: String)? = nil

    private static let chromiumElectronBundleHints: [String] = [
        "com.google.chrome", "company.thebrowser.browser", "com.brave.browser",
        "com.microsoft.edgemac", "com.microsoft.vscode", "com.todesktop",
        "com.tinyspeck.slackmacgap", "com.hnc.discord", "com.figma.desktop",
        "notion.id", "com.electron"
    ]

    static func requiresEnhancedAccessibilityOptIn(bundleId: String) -> Bool {
        let low = bundleId.lowercased()
        guard !low.isEmpty else { return false }
        return chromiumElectronBundleHints.contains { low.contains($0) }
    }

    private static let interactiveRoles: Set<String> = [
        "AXButton", "AXTextField", "AXTextArea", "AXSecureTextField", "AXCheckBox",
        "AXRadioButton", "AXPopUpButton", "AXComboBox", "AXLink", "AXMenuItem",
        "AXMenuButton", "AXTabGroup", "AXSlider", "AXSearchField", "AXSwitch",
        "AXStaticText", "AXRow", "AXCell", "AXWebArea", "AXToolbar", "AXSheet", "AXDialog"
    ]

    init(
        selfPID: pid_t = ProcessInfo.processInfo.processIdentifier,
        maxDepth: Int = 6,
        maxElements: Int = 120,
        privacyShield: PrivacyShieldStore = PrivacyShieldStore()
    ) {
        self.selfPID = selfPID
        self.maxDepth = maxDepth
        self.maxElements = maxElements
        self.privacyShield = privacyShield
    }

    /// Returns the frontmost non-overlay app's name when it is currently protected by Privacy Shield.
    func activePrivacyShieldedAppName() -> String? {
        if let ov = testFrontmostAppOverride {
            return privacyShield.shouldExclude(appName: ov.name, bundleIdentifier: ov.bundleId) ? ov.name : nil
        }
        guard let front = frontmostTargetApplication() else { return nil }
        let name = front.localizedName ?? ""
        let bundle = front.bundleIdentifier ?? ""
        return privacyShield.shouldExclude(appName: name, bundleIdentifier: bundle) ? (name.isEmpty ? bundle : name) : nil
    }

    /// Returns the frontmost non-overlay application on macOS.
    func frontmostTargetApplication() -> NSRunningApplication? {
        if let front = NSWorkspace.shared.frontmostApplication,
           front.processIdentifier != selfPID,
           front.bundleIdentifier != Bundle.main.bundleIdentifier {
            return front
        }
        // If our overlay HUD is currently key, pick the topmost underlying normal window's owner PID
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
            return nil
        }
        for info in list {
            guard let layer = info[kCGWindowLayer as String] as? Int, layer == 0,
                  let ownerPid = info[kCGWindowOwnerPID as String] as? pid_t,
                  ownerPid != selfPID else { continue }
            if let app = NSRunningApplication(processIdentifier: ownerPid) {
                return app
            }
        }
        return nil
    }

    /// Lists visible macOS windows excluding the `HEAV3NS-OVER` overlay process itself.
    func listVisibleWindows() -> [[String: Any]] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
            return []
        }
        var out = [[String: Any]]()
        for info in list {
            guard let ownerPid = info[kCGWindowOwnerPID as String] as? pid_t,
                  ownerPid != selfPID,
                  let layer = info[kCGWindowLayer as String] as? Int, layer == 0 else { continue }
            let winNum = info[kCGWindowNumber as String] as? Int ?? 0
            let appName = info[kCGWindowOwnerName as String] as? String ?? "Unknown"
            let title = info[kCGWindowName as String] as? String ?? ""
            var boundsArr = [0, 0, 0, 0]
            if let bDict = info[kCGWindowBounds as String] as? [String: Any] {
                boundsArr = [
                    Int((bDict["X"] as? Double ?? 0).rounded()),
                    Int((bDict["Y"] as? Double ?? 0).rounded()),
                    Int((bDict["Width"] as? Double ?? 0).rounded()),
                    Int((bDict["Height"] as? Double ?? 0).rounded())
                ]
            }
            out.append([
                "id": "macos-win-\(winNum)",
                "windowNumber": winNum,
                "app": appName,
                "title": title.isEmpty ? appName : title,
                "pid": Int(ownerPid),
                "bounds": boundsArr
            ])
            if out.count >= 40 { break }
        }
        return out
    }

    /// Lists regular running applications excluding `HEAV3NS-OVER` itself.
    func listRunningApps() -> [[String: Any]] {
        NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular && $0.processIdentifier != selfPID }
            .map { app in
                [
                    "app": app.localizedName ?? "Unknown",
                    "bundleId": app.bundleIdentifier ?? "",
                    "pid": Int(app.processIdentifier),
                    "active": app.isActive
                ]
            }
    }

    /// Captures a bounded Accessibility scene for the active underlying macOS application.
    func observeActiveScene() -> ObservedDesktopScene {
        let screenSize = DisplayTopology.primaryLogicalMetrics().size
        let cursorCG = CGEvent(source: nil)?.location ?? .zero
        let nowMs = UInt64(Date().timeIntervalSince1970 * 1000)

        guard let targetApp = frontmostTargetApplication() else {
            return ObservedDesktopScene(
                appName: "Desktop",
                bundleId: "com.apple.finder",
                pid: 0,
                windowTitle: "Desktop",
                windowId: "macos-desktop",
                resolution: screenSize,
                cursor: cursorCG,
                elements: [],
                timestampMs: nowMs
            )
        }

        let appName = targetApp.localizedName ?? "Unknown"
        let bundleId = targetApp.bundleIdentifier ?? ""
        let pid = targetApp.processIdentifier

        if privacyShield.shouldExclude(appName: appName, bundleIdentifier: bundleId) {
            return ObservedDesktopScene(
                appName: "\(appName) [Privacy Shielded]",
                bundleId: bundleId,
                pid: pid,
                windowTitle: "Excluded by Privacy Shield",
                windowId: "macos-shielded-\(pid)",
                resolution: screenSize,
                cursor: cursorCG,
                elements: [],
                timestampMs: nowMs
            )
        }

        guard AXIsProcessTrusted() else {
            return ObservedDesktopScene(
                appName: appName,
                bundleId: bundleId,
                pid: pid,
                windowTitle: appName,
                windowId: "macos-pid-\(pid)",
                resolution: screenSize,
                cursor: cursorCG,
                elements: [],
                timestampMs: nowMs
            )
        }

        let axApp = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(axApp, axMessagingTimeoutSeconds)
        ensureEnhancedAccessibilityIfNeeded(axApp: axApp, pid: pid, bundleId: bundleId)

        var focusedWinRef: CFTypeRef?
        let winErr = AXUIElementCopyAttributeValue(axApp, kAXFocusedWindowAttribute as CFString, &focusedWinRef)
        let rootElement: AXUIElement
        var windowTitle = appName
        if winErr == .success, let ref = focusedWinRef, CFGetTypeID(ref) == AXUIElementGetTypeID() {
            rootElement = unsafeBitCast(ref, to: AXUIElement.self)
            AXUIElementSetMessagingTimeout(rootElement, axMessagingTimeoutSeconds)
            if let t = copyStringAttribute(rootElement, kAXTitleAttribute as CFString), !t.isEmpty {
                windowTitle = t
            }
        } else {
            rootElement = axApp
        }

        var collected = [ObservedUIElement]()
        var truncated = false
        let deadline = CFAbsoluteTimeGetCurrent() + walkBudgetSeconds
        walkElement(rootElement, depth: 0, deadline: deadline, truncated: &truncated, into: &collected)

        return ObservedDesktopScene(
            appName: appName,
            bundleId: bundleId,
            pid: pid,
            windowTitle: windowTitle,
            windowId: "macos-pid-\(pid)",
            resolution: screenSize,
            cursor: cursorCG,
            elements: collected,
            timestampMs: nowMs,
            elementsComplete: !truncated
        )
    }

    private func ensureEnhancedAccessibilityIfNeeded(axApp: AXUIElement, pid: pid_t, bundleId: String) {
        guard Self.requiresEnhancedAccessibilityOptIn(bundleId: bundleId) else { return }
        optInLock.lock()
        if enhancedUiOptedPids.contains(pid) {
            optInLock.unlock()
            return
        }
        if enhancedUiOptedPids.count >= 64 { enhancedUiOptedPids.removeAll() }
        enhancedUiOptedPids.insert(pid)
        optInLock.unlock()
        // Enables Chromium/Electron Accessibility trees on macOS without spawning external processes
        AXUIElementSetAttributeValue(axApp, "AXEnhancedUserInterface" as CFString, kCFBooleanTrue)
        AXUIElementSetAttributeValue(axApp, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    }

    private func walkElement(
        _ element: AXUIElement,
        depth: Int,
        deadline: CFAbsoluteTime,
        truncated: inout Bool,
        into results: inout [ObservedUIElement]
    ) {
        if CFAbsoluteTimeGetCurrent() >= deadline || results.count >= maxElements {
            truncated = true
            return
        }
        guard depth <= maxDepth else { return }

        let role = copyStringAttribute(element, kAXRoleAttribute as CFString) ?? ""

        // REAP Mach-IPC gate: ~85% of macOS AX tree nodes are non-interactive containers
        // (AXGroup, AXScrollArea, AXSplitGroup, AXWebArea). Skip all 8 per-node attribute
        // Mach IPC round-trips unless the role is actually interactive, and check bounds
        // before fetching text/state attributes on hidden/zero-size controls.
        if Self.interactiveRoles.contains(role) {
            autoreleasepool {
                let bounds = copyBounds(element)
                if bounds.width >= 4, bounds.height >= 4 {
                    let isSecure = role == "AXSecureTextField"
                    let title = copyStringAttribute(element, kAXTitleAttribute as CFString) ?? ""
                    let identifier = copyStringAttribute(element, kAXIdentifierAttribute as CFString) ?? ""
                    let label: String
                    if !title.isEmpty {
                        label = title
                    } else {
                        let desc = copyStringAttribute(element, kAXDescriptionAttribute as CFString) ?? ""
                        label = !desc.isEmpty ? desc : identifier
                    }
                    let rawValue = isSecure ? "" : (copyStringAttribute(element, kAXValueAttribute as CFString) ?? "")
                    if !label.isEmpty || !rawValue.isEmpty || role == "AXTextField" || role == "AXTextArea" || isSecure {
                        let enabled = copyBoolAttribute(element, kAXEnabledAttribute as CFString) ?? true
                        let focused = copyBoolAttribute(element, kAXFocusedAttribute as CFString) ?? false
                        let idx = results.count + 1
                        let cleanId = !identifier.isEmpty ? identifier : "ax-\(idx)"
                        results.append(ObservedUIElement(
                            id: cleanId,
                            somId: idx,
                            role: role,
                            label: String(label.prefix(120)),
                            value: String(rawValue.prefix(200)),
                            bounds: bounds,
                            enabled: enabled,
                            focused: focused,
                            isSecureField: isSecure
                        ))
                    }
                }
            }
        }

        var childrenRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &childrenRef) == .success,
              let children = childrenRef as? [AXUIElement] else { return }

        for child in children.prefix(48) {
            if results.count >= maxElements || CFAbsoluteTimeGetCurrent() >= deadline {
                truncated = true
                break
            }
            walkElement(child, depth: depth + 1, deadline: deadline, truncated: &truncated, into: &results)
        }
    }

    private func copyStringAttribute(_ el: AXUIElement, _ attr: CFString) -> String? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(el, attr, &ref) == .success, let value = ref else { return nil }
        if let str = value as? String { return str }
        return nil
    }

    private func copyBoolAttribute(_ el: AXUIElement, _ attr: CFString) -> Bool? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(el, attr, &ref) == .success, let num = ref as? NSNumber else { return nil }
        return num.boolValue
    }

    private func copyBounds(_ el: AXUIElement) -> CGRect {
        var posRef: CFTypeRef?
        var sizeRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(el, kAXPositionAttribute as CFString, &posRef) == .success,
              AXUIElementCopyAttributeValue(el, kAXSizeAttribute as CFString, &sizeRef) == .success,
              let pRef = posRef, let sRef = sizeRef,
              CFGetTypeID(pRef) == AXValueGetTypeID(), CFGetTypeID(sRef) == AXValueGetTypeID() else {
            return .zero
        }
        var pt = CGPoint.zero
        var sz = CGSize.zero
        AXValueGetValue(unsafeBitCast(pRef, to: AXValue.self), .cgPoint, &pt)
        AXValueGetValue(unsafeBitCast(sRef, to: AXValue.self), .cgSize, &sz)
        return CGRect(origin: pt, size: sz)
    }
}
