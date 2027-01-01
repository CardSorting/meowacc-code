// [LAYER: INFRASTRUCTURE]
import AppKit
import CoreGraphics
import Foundation

/// Monitors physical human mouse and keyboard input across macOS while the agent is actively operating
/// the desktop. Synthetic events tagged with `AgentSyntheticEventTag.value` (`0x48454156`) are ignored,
/// so intentional physical movement (>48pt) or any physical key press (`Esc` = panic stop) immediately
/// yields control back to the user without ever fighting the cursor.
final class HumanOverrideMonitor {
    var onHumanOverrideTriggered: ((String) -> Void)?
    var isEnabled: Bool = true
    var isAgentActivelyOperating: Bool = false
    var mouseTravelThresholdPoints: CGFloat = 48.0

    private var globalMonitor: Any?
    private var localMonitor: Any?
    private var lastMouseLocation: CGPoint?
    private var accumulatedTravel: CGFloat = 0
    private var lastEscapeTimestamp: TimeInterval = 0
    private let syntheticLock = NSLock()
    private var activeSyntheticDepth: Int = 0
    private var syntheticCooldownUntil: CFAbsoluteTime = 0
    var doubleEscapeWindowSeconds: TimeInterval = 0.45

    deinit { dispose() }

    /// Marks the start of an agent-emitted CGEvent sequence so macOS WindowServer global/local
    /// monitors (which can strip `eventSourceUserData`) never mistake the agent's own clicks/keys for human input.
    func beginSyntheticAction() {
        syntheticLock.lock()
        activeSyntheticDepth += 1
        syntheticLock.unlock()
    }

    /// Marks the end of an agent-emitted CGEvent sequence with a short drain cooldown for queued WindowServer events.
    func endSyntheticAction(cooldownSeconds: TimeInterval = 0.25) {
        syntheticLock.lock()
        activeSyntheticDepth = max(0, activeSyntheticDepth - 1)
        syntheticCooldownUntil = max(syntheticCooldownUntil, CFAbsoluteTimeGetCurrent() + cooldownSeconds)
        syntheticLock.unlock()
    }

    func isSuppressingSyntheticEvents(now: CFAbsoluteTime = CFAbsoluteTimeGetCurrent()) -> Bool {
        syntheticLock.lock()
        let suppressed = activeSyntheticDepth > 0 || now < syntheticCooldownUntil
        syntheticLock.unlock()
        return suppressed
    }

    func start() {
        guard globalMonitor == nil else { return }
        globalMonitor = NSEvent.addGlobalMonitorForEvents(
            matching: [.mouseMoved, .leftMouseDown, .rightMouseDown, .keyDown]
        ) { [weak self] event in
            self?.inspect(event: event)
        }
        localMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown]) { [weak self] event in
            guard let self else { return event }
            let userData = event.cgEvent?.getIntegerValueField(.eventSourceUserData) ?? 0
            let isSynthetic = (userData == AgentSyntheticEventTag.value) || self.isSuppressingSyntheticEvents()
            if !isSynthetic, event.keyCode == 53, self.isAgentActivelyOperating {
                self.trigger(reason: "escape_panic_stop")
            }
            return event
        }
    }

    func resetTravelAccumulator() {
        lastMouseLocation = nil
        accumulatedTravel = 0
    }

    /// Evaluates an event (purely testable via `evaluateEvent(...)`).
    func inspect(event: NSEvent) {
        let userData = event.cgEvent?.getIntegerValueField(.eventSourceUserData) ?? 0
        let isSynthetic = (userData == AgentSyntheticEventTag.value) || isSuppressingSyntheticEvents()
        evaluateInput(
            isSyntheticAgentEvent: isSynthetic,
            isKeyDown: event.type == .keyDown,
            keyCode: event.keyCode,
            isMouseClick: event.type == .leftMouseDown || event.type == .rightMouseDown,
            mouseLocation: event.type == .mouseMoved ? NSEvent.mouseLocation : nil
        )
    }

    /// Pure deterministic decision core for unit testing and live NSEvent processing.
    /// Supports physical mouse takeover (>threshold), physical clicks, single-Escape during active
    /// operation, and universal Double-Tap Escape (`Esc Esc` within 450ms) panic stop.
    @discardableResult
    func evaluateInput(
        isSyntheticAgentEvent: Bool,
        isKeyDown: Bool,
        keyCode: UInt16,
        isMouseClick: Bool,
        mouseLocation: CGPoint?,
        timestamp: TimeInterval = Date().timeIntervalSinceReferenceDate
    ) -> String? {
        guard isEnabled, !isSyntheticAgentEvent else {
            return nil
        }
        // Double-tap Escape works universally even when between tool steps
        if isKeyDown && keyCode == 53 {
            if isAgentActivelyOperating {
                lastEscapeTimestamp = timestamp
                trigger(reason: "escape_panic_stop")
                return "escape_panic_stop"
            }
            if timestamp - lastEscapeTimestamp <= doubleEscapeWindowSeconds {
                lastEscapeTimestamp = 0
                trigger(reason: "double_escape_panic_stop")
                return "double_escape_panic_stop"
            }
            lastEscapeTimestamp = timestamp
            return nil
        }
        guard isAgentActivelyOperating else {
            return nil
        }
        if isKeyDown {
            trigger(reason: "physical_keyboard_input")
            return "physical_keyboard_input"
        }
        if isMouseClick {
            trigger(reason: "physical_mouse_click")
            return "physical_mouse_click"
        }
        if let loc = mouseLocation {
            if let prev = lastMouseLocation {
                accumulatedTravel += hypot(loc.x - prev.x, loc.y - prev.y)
            }
            lastMouseLocation = loc
            if accumulatedTravel >= mouseTravelThresholdPoints {
                resetTravelAccumulator()
                trigger(reason: "physical_mouse_takeover")
                return "physical_mouse_takeover"
            }
        }
        return nil
    }

    private func trigger(reason: String) {
        isAgentActivelyOperating = false
        resetTravelAccumulator()
        DispatchQueue.main.async { [weak self] in
            self?.onHumanOverrideTriggered?(reason)
        }
    }

    func stop() {
        if let gm = globalMonitor { NSEvent.removeMonitor(gm); globalMonitor = nil }
        if let lm = localMonitor { NSEvent.removeMonitor(lm); localMonitor = nil }
        resetTravelAccumulator()
    }

    func dispose() {
        stop()
        onHumanOverrideTriggered = nil
    }
}
