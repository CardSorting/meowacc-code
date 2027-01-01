// [LAYER: UI]
import AppKit
import Foundation

/// Floating top-layer macOS display overlay panel (`NSWindow.Level.statusBar`, `sharingType = .none`,
/// `.nonactivatingPanel`) that smoothly morphs between the compact Ambient Pill and the expanded
/// Command & Hands-Free HUD while preserving manual drag position, clamping safely across display
/// reconfigurations, isolating hidden view Auto Layout constraints, and never spuriously collapsing.
final class OverlayPanelWindow: NSObject, NSWindowDelegate {
    let panel: FloatingHUDPanel
    let pillView = OverlayPillView()
    let hudView = OverlayHUDContentView()

    private let effectView = NSVisualEffectView()
    private let pillSize = NSSize(width: 432, height: 58)
    private let pillActiveSize = NSSize(width: 512, height: 74)
    private let pillApprovalSize = NSSize(width: 512, height: 108)
    private let hudSize = NSSize(width: 652, height: 520)
    private var lastExpanded = false
    private var lastAnchor: OverlayAnchorEdge = .topCenter
    private var lastTargetSize: NSSize = .zero
    private var lastFieldPromptId: String? = nil
    private var hasInitializedLayout = false
    private var hasUserDraggedPosition = false
    private var isMorphing = false
    private var isProgrammaticMove = false
    private var morphGeneration: UInt64 = 0
    private var suppressAutoCollapseUntil: Date = .distantPast
    private var activeViewConstraints: [NSLayoutConstraint] = []
    private var pendingResignWorkItem: DispatchWorkItem?
    private var screenObserver: NSObjectProtocol?

    var onCollapseRequested: (() -> Void)?
    var onExplicitCollapse: (() -> Void)?
    var onShortcutTab: ((OverlayTab) -> Void)?
    var onShortcutStop: (() -> Void)?
    var onShortcutObserve: (() -> Void)?
    var onShortcutCycleMode: (() -> Void)?
    var onShortcutApprove: (() -> Void)?
    var onShortcutDeny: (() -> Void)?
    var onOverlayBoundsChanged: ((CGRect?) -> Void)?

    override init() {
        let screenFrame = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let initialFrame = OverlayAnchorEdge.topCenter.frame(for: pillSize, in: screenFrame)
        panel = FloatingHUDPanel(
            contentRect: initialFrame,
            styleMask: [.borderless, .nonactivatingPanel, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        super.init()
        configurePanel()
        observeScreenChanges()
    }

    deinit { dispose() }

    private func configurePanel() {
        panel.title = "HEAV3NS-OVER HUD"
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .statusBar
        panel.sharingType = .none // Excluded from ScreenCaptureKit & CGWindowList screenshots
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        panel.isMovableByWindowBackground = true
        panel.hidesOnDeactivate = false
        panel.becomesKeyOnlyIfNeeded = false
        panel.minSize = NSSize(width: 280, height: 38)
        panel.maxSize = NSSize(width: 900, height: 760)
        panel.delegate = self
        panel.onCancelCollapse = { [weak self] in
            guard let self else { return }
            if self.lastFieldPromptId != nil && !self.lastExpanded {
                self.pillView.cancelActiveFieldPrompt()
                return
            }
            guard self.lastExpanded else { return }
            self.onExplicitCollapse?()
        }
        panel.onCommandShortcut = { [weak self] key in
            switch key {
            case "1": self?.onShortcutTab?(.operate); return true
            case "2": self?.onShortcutTab?(.vision); return true
            case "3": self?.onShortcutTab?(.safety); return true
            case "4": self?.onShortcutTab?(.settings); return true
            case "k":
                self?.onShortcutTab?(.operate)
                self?.hudView.focusComposer()
                return true
            case "w":
                if self?.lastExpanded == true {
                    self?.onExplicitCollapse?()
                    return true
                }
                return false
            case "m": self?.onShortcutCycleMode?(); return true
            case ".": self?.onShortcutStop?(); return true
            case "o": self?.onShortcutObserve?(); return true
            case "\r": self?.onShortcutApprove?(); return true
            case "\u{8}", "\u{7f}": self?.onShortcutDeny?(); return true
            default: return false
            }
        }

        effectView.material = .hudWindow
        effectView.blendingMode = .behindWindow
        effectView.state = .active
        effectView.wantsLayer = true
        effectView.layer?.cornerRadius = 21
        effectView.layer?.masksToBounds = true
        effectView.layer?.borderWidth = 1.0
        effectView.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.35).cgColor

        pillView.translatesAutoresizingMaskIntoConstraints = false
        hudView.translatesAutoresizingMaskIntoConstraints = false

        panel.contentView = effectView
        mountActiveView(expanded: false)
    }

    private func observeScreenChanges() {
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.clampPanelToVisibleScreen()
        }
    }

    /// Mounts ONLY the active view (`pillView` or `hudView`) inside `effectView`, removing the inactive
    /// view from the view hierarchy so its Auto Layout minimum-size constraints can NEVER fight `panel.frame`.
    private func mountActiveView(expanded: Bool) {
        let active: NSView = expanded ? hudView : pillView
        let inactive: NSView = expanded ? pillView : hudView
        if active.superview === effectView && inactive.superview == nil {
            return
        }
        NSLayoutConstraint.deactivate(activeViewConstraints)
        activeViewConstraints.removeAll()
        inactive.removeFromSuperview()
        if active.superview !== effectView {
            effectView.addSubview(active)
        }
        active.isHidden = false
        activeViewConstraints = [
            active.leadingAnchor.constraint(equalTo: effectView.leadingAnchor),
            active.trailingAnchor.constraint(equalTo: effectView.trailingAnchor),
            active.topAnchor.constraint(equalTo: effectView.topAnchor),
            active.bottomAnchor.constraint(equalTo: effectView.bottomAnchor)
        ]
        NSLayoutConstraint.activate(activeViewConstraints)
    }

    /// Strictly clamps any requested panel size inside `visibleFrame` with `margin` so even on
    /// narrow displays, split-screen views, or long prompts the overlay banner can NEVER overflow off-screen.
    static func clampedTargetSize(
        _ targetSize: NSSize,
        in visibleFrame: NSRect,
        margin: CGFloat = 14
    ) -> NSSize {
        let maxW = max(300, visibleFrame.width - margin * 2)
        let maxH = max(44, visibleFrame.height - margin * 2)
        return NSSize(
            width: min(max(300, targetSize.width), maxW).rounded(),
            height: min(max(44, targetSize.height), maxH).rounded()
        )
    }

    /// Computes a clean, bounded height for a missing-field prompt based on question length.
    static func fieldPromptTargetSize(for prompt: ExternalMissingFieldPrompt) -> NSSize {
        let chars = prompt.question.trimmingCharacters(in: .whitespacesAndNewlines).count
        let estLines = max(1, min(5, Int(ceil(Double(max(1, chars)) / 62.0))))
        let height: CGFloat = 168 + CGFloat(estLines) * 16
        return NSSize(width: 520, height: min(258, height))
    }

    /// Pure geometry helper computing a smooth morph target frame that preserves a user-dragged center/top edge
    /// while staying strictly clamped inside `visibleFrame` with `margin`.
    static func clampedMorphFrame(
        currentFrame: NSRect,
        targetSize: NSSize,
        anchor: OverlayAnchorEdge,
        visibleFrame: NSRect,
        preserveDraggedOrigin: Bool,
        margin: CGFloat = 14
    ) -> NSRect {
        let safeSize = clampedTargetSize(targetSize, in: visibleFrame, margin: margin)
        guard preserveDraggedOrigin else {
            return anchor.frame(for: safeSize, in: visibleFrame, margin: margin)
        }
        let proposedX = currentFrame.midX - safeSize.width / 2
        let proposedY: CGFloat = (anchor == .bottomCenter)
            ? currentFrame.minY
            : (currentFrame.maxY - safeSize.height)
        let minX = visibleFrame.minX + margin
        let maxX = max(minX, visibleFrame.maxX - safeSize.width - margin)
        let minY = visibleFrame.minY + margin
        let maxY = max(minY, visibleFrame.maxY - safeSize.height - margin)
        let clampedX = min(max(proposedX, minX), maxX).rounded()
        let clampedY = min(max(proposedY, minY), maxY).rounded()
        return NSRect(x: clampedX, y: clampedY, width: safeSize.width, height: safeSize.height)
    }

    func clampPanelToVisibleScreen() {
        let visible = (panel.screen ?? NSScreen.main)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let maxAllowed = Self.clampedTargetSize(NSSize(width: 900, height: 760), in: visible)
        panel.maxSize = maxAllowed
        let clamped = Self.clampedMorphFrame(
            currentFrame: panel.frame,
            targetSize: panel.frame.size,
            anchor: lastAnchor,
            visibleFrame: visible,
            preserveDraggedOrigin: true
        )
        if abs(clamped.origin.x - panel.frame.origin.x) > 1
            || abs(clamped.origin.y - panel.frame.origin.y) > 1
            || abs(clamped.width - panel.frame.width) > 1
            || abs(clamped.height - panel.frame.height) > 1 {
            isProgrammaticMove = true
            panel.setFrame(clamped, display: true)
            isProgrammaticMove = false
            notifyOverlayBounds()
        }
    }

    /// Exposed for unit testing: returns true iff only `hudView` (when expanded) or `pillView` (when collapsed) is mounted.
    var mountedSubviewCount: Int { effectView.subviews.count }
    var isHudViewMounted: Bool { hudView.superview === effectView }
    var isPillViewMounted: Bool { pillView.superview === effectView }

    func currentCGOverlayBounds() -> CGRect? {
        guard panel.isVisible else { return nil }
        let primaryH = DisplayTopology.primaryLogicalMetrics().size.height
        return DisplayTopology.appKitRectToCG(panel.frame, primaryHeight: primaryH)
    }

    func notifyOverlayBounds() {
        onOverlayBoundsChanged?(currentCGOverlayBounds())
    }

    func showOverlay() {
        panel.orderFrontRegardless()
        notifyOverlayBounds()
    }

    func hideOverlay() {
        panel.orderOut(nil)
        onOverlayBoundsChanged?(nil)
    }

    func apply(state: OverlayStateStore) {
        let visible = (panel.screen ?? NSScreen.main)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let expanded = state.isExpanded
        let rawTargetSize: NSSize = {
            if expanded { return hudSize }
            if let fp = state.pendingFieldPrompt { return Self.fieldPromptTargetSize(for: fp) }
            if state.pendingApproval != nil { return pillApprovalSize }
            if state.isAnyAgentControlling || state.humanOverrideActive || state.externalPresence != nil {
                return pillActiveSize
            }
            return pillSize
        }()
        let targetSize = Self.clampedTargetSize(rawTargetSize, in: visible)
        panel.maxSize = Self.clampedTargetSize(NSSize(width: 900, height: 760), in: visible)

        // Semantic perimeter tinting so ownership state is immediately legible at a glance
        if state.humanOverrideActive {
            effectView.layer?.borderWidth = 1.4
            effectView.layer?.borderColor = NSColor.systemIndigo.withAlphaComponent(0.65).cgColor
        } else if state.pendingApproval != nil || state.isAwaitingUserFieldInput {
            effectView.layer?.borderWidth = 1.5
            effectView.layer?.borderColor = NSColor.systemOrange.withAlphaComponent(0.78).cgColor
        } else if state.isAnyAgentControlling {
            effectView.layer?.borderWidth = 1.4
            effectView.layer?.borderColor = NSColor.controlAccentColor.withAlphaComponent(0.68).cgColor
        } else {
            effectView.layer?.borderWidth = 1.0
            effectView.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.35).cgColor
        }

        // Update only the active view's controls (avoids churn on unmounted views)
        if expanded {
            hudView.apply(state: state)
        } else {
            pillView.apply(state: state)
        }

        let modeChanged = !hasInitializedLayout || (expanded != lastExpanded)
        let sizeTargetChanged = !hasInitializedLayout
            || abs(lastTargetSize.width - targetSize.width) > 0.5
            || abs(lastTargetSize.height - targetSize.height) > 0.5
            || abs(panel.frame.width - targetSize.width) > 1.5
            || abs(panel.frame.height - targetSize.height) > 1.5
        let anchorChanged = !hasInitializedLayout || (lastAnchor != state.anchorEdge)
        let newFieldPromptId = state.pendingFieldPrompt?.requestId
        let fieldPromptChanged = newFieldPromptId != lastFieldPromptId

        guard modeChanged || sizeTargetChanged || anchorChanged || fieldPromptChanged else {
            return
        }

        let wasInitialized = hasInitializedLayout
        if anchorChanged && wasInitialized {
            // Explicit anchor change in Settings snaps cleanly to the new screen edge
            hasUserDraggedPosition = false
        }

        hasInitializedLayout = true
        lastExpanded = expanded
        lastTargetSize = targetSize
        lastAnchor = state.anchorEdge
        lastFieldPromptId = newFieldPromptId

        if expanded {
            suppressAutoCollapseUntil = Date().addingTimeInterval(0.65)
            pendingResignWorkItem?.cancel()
            pendingResignWorkItem = nil
        }

        // Unmount the inactive view FIRST so Auto Layout cannot stretch or clamp the transition frame.
        if !expanded {
            hudView.setApiKeyRevealed(false)
        }
        mountActiveView(expanded: expanded)
        effectView.layer?.cornerRadius = expanded ? 16 : (state.pendingFieldPrompt != nil ? 18 : 20)

        let targetFrame = Self.clampedMorphFrame(
            currentFrame: panel.frame,
            targetSize: targetSize,
            anchor: state.anchorEdge,
            visibleFrame: visible,
            preserveDraggedOrigin: hasUserDraggedPosition && !anchorChanged
        )

        morphGeneration &+= 1
        let gen = morphGeneration
        if !wasInitialized {
            isProgrammaticMove = true
            panel.setFrame(targetFrame, display: true)
            isProgrammaticMove = false
            notifyOverlayBounds()
        } else {
            isMorphing = true
            isProgrammaticMove = true
            NSAnimationContext.runAnimationGroup({ ctx in
                ctx.duration = 0.16
                ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
                panel.animator().setFrame(targetFrame, display: true)
            }, completionHandler: { [weak self] in
                guard let self, self.morphGeneration == gen else { return }
                self.isMorphing = false
                self.isProgrammaticMove = false
                self.notifyOverlayBounds()
            })
        }

        if expanded {
            NSApp?.activate(ignoringOtherApps: true)
            panel.makeKeyAndOrderFront(nil)
            DispatchQueue.main.async { [weak self] in
                guard let self, self.lastExpanded else { return }
                self.hudView.focusComposer()
            }
        } else if state.pendingFieldPrompt != nil {
            NSApp?.activate(ignoringOtherApps: true)
            panel.makeKeyAndOrderFront(nil)
            DispatchQueue.main.async { [weak self] in
                self?.pillView.focusFieldPromptInput()
            }
        } else {
            panel.orderFrontRegardless()
        }
    }

    func windowDidMove(_ notification: Notification) {
        if !isProgrammaticMove && !isMorphing && hasInitializedLayout {
            hasUserDraggedPosition = true
            notifyOverlayBounds()
        }
    }

    /// Pure decision helper determining whether a `windowDidResignKey` notification should collapse the HUD.
    /// Prevents spurious collapses during morph transitions, expand grace windows, or open popup menus/sheets.
    func shouldAutoCollapseOnResignKey(
        now: Date = Date(),
        hasChildOrModalWindow: Bool = false
    ) -> Bool {
        guard lastExpanded else { return false }
        if isMorphing || now < suppressAutoCollapseUntil || hasChildOrModalWindow {
            return false
        }
        return true
    }

    func windowDidResignKey(_ notification: Notification) {
        hudView.setApiKeyRevealed(false)
        let hasChildOrModal = NSApp?.modalWindow != nil
            || panel.attachedSheet != nil
            || !(panel.childWindows?.isEmpty ?? true)
        guard shouldAutoCollapseOnResignKey(hasChildOrModalWindow: hasChildOrModal) else {
            return
        }
        // Debounce briefly so transient AppKit focus handoffs (e.g., opening an NSPopUpButton menu) never collapse the HUD.
        pendingResignWorkItem?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            let stillHasChildOrModal = NSApp?.modalWindow != nil
                || self.panel.attachedSheet != nil
                || !(self.panel.childWindows?.isEmpty ?? true)
            guard !self.panel.isKeyWindow,
                  self.shouldAutoCollapseOnResignKey(hasChildOrModalWindow: stillHasChildOrModal) else {
                return
            }
            self.onCollapseRequested?()
        }
        pendingResignWorkItem = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
    }

    func dispose() {
        pendingResignWorkItem?.cancel()
        pendingResignWorkItem = nil
        if let obs = screenObserver {
            NotificationCenter.default.removeObserver(obs)
            screenObserver = nil
        }
        panel.delegate = nil
        panel.orderOut(nil)
        hudView.alertBanner.dispose()
        hudView.xaiAuthSection.dispose()
        onOverlayBoundsChanged = nil
        onCollapseRequested = nil
        onExplicitCollapse = nil
    }
}

/// Custom `NSPanel` subclass permitting key focus when expanded while staying non-activating in pill mode
/// and providing familiar macOS keyboard navigation (`⌘1–4` tabs, `⌘K` composer, `⌘W`/`Esc` collapse, `⌘.` stop, `⌘O` observe).
final class FloatingHUDPanel: NSPanel {
    var onCommandShortcut: ((String) -> Bool)?
    var onCancelCollapse: (() -> Void)?

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func cancelOperation(_ sender: Any?) {
        onCancelCollapse?()
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.modifierFlags.contains(.command),
           let chars = event.charactersIgnoringModifiers?.lowercased(),
           onCommandShortcut?(chars) == true {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}
