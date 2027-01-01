// [LAYER: INFRASTRUCTURE]
import AVFoundation
import ApplicationServices
import AppKit
import Foundation
import Speech

enum PermissionStatus: String, Equatable {
    case granted
    case denied
    case notDetermined

    var displayLabel: String {
        switch self {
        case .granted: return "Granted"
        case .denied: return "Needs Access"
        case .notDetermined: return "Not Requested"
        }
    }
}

struct MacOSPermissionsSnapshot: Equatable {
    let accessibility: PermissionStatus
    let inputMonitoring: PermissionStatus
    let screenRecording: PermissionStatus
    let microphone: PermissionStatus
    let speechRecognition: PermissionStatus

    init(
        accessibility: PermissionStatus,
        inputMonitoring: PermissionStatus = .notDetermined,
        screenRecording: PermissionStatus,
        microphone: PermissionStatus,
        speechRecognition: PermissionStatus
    ) {
        self.accessibility = accessibility
        self.inputMonitoring = inputMonitoring
        self.screenRecording = screenRecording
        self.microphone = microphone
        self.speechRecognition = speechRecognition
    }

    var allDesktopGranted: Bool {
        accessibility == .granted && screenRecording == .granted
    }

    var allDesktopWithInputMonitoringGranted: Bool {
        accessibility == .granted && inputMonitoring == .granted && screenRecording == .granted
    }

    /// Next missing desktop permission key in recommended opt-in order (`accessibility` -> `input_monitoring` -> `screen`).
    var nextMissingDesktopPermissionKey: String? {
        if accessibility != .granted { return "accessibility" }
        if inputMonitoring != .granted { return "input_monitoring" }
        if screenRecording != .granted { return "screen" }
        return nil
    }

    var allVoiceGranted: Bool {
        microphone == .granted && speechRecognition == .granted
    }

    var missingCount: Int {
        [accessibility, inputMonitoring, screenRecording, microphone, speechRecognition]
            .filter { $0 != .granted }
            .count
    }
}

/// Inspects live macOS TCC permission states (Accessibility, Input Monitoring, Screen Recording,
/// Microphone, Speech Recognition), triggers official Apple consent prompts, and opens exact
/// macOS System Settings panes with live auto-refresh polling.
final class MacOSPermissionsManager {
    private var pollTimer: Timer?

    deinit {
        pollTimer?.invalidate()
    }

    func snapshot() -> MacOSPermissionsSnapshot {
        let ax: PermissionStatus = (AXIsProcessTrusted() && CGPreflightPostEventAccess()) ? .granted : .denied
        let listen: PermissionStatus = CGPreflightListenEventAccess() ? .granted : .denied
        let screen: PermissionStatus = CGPreflightScreenCaptureAccess() ? .granted : .denied

        let mic: PermissionStatus = {
            switch AVCaptureDevice.authorizationStatus(for: .audio) {
            case .authorized: return .granted
            case .notDetermined: return .notDetermined
            default: return .denied
            }
        }()

        let speech: PermissionStatus = {
            switch SFSpeechRecognizer.authorizationStatus() {
            case .authorized: return .granted
            case .notDetermined: return .notDetermined
            default: return .denied
            }
        }()

        return MacOSPermissionsSnapshot(
            accessibility: ax,
            inputMonitoring: listen,
            screenRecording: screen,
            microphone: mic,
            speechRecognition: speech
        )
    }

    func requestAccessibilityPrompt() {
        let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
        _ = CGRequestPostEventAccess()
    }

    func requestInputMonitoringPrompt() {
        _ = CGRequestListenEventAccess()
    }

    func requestScreenRecordingPrompt() {
        _ = CGRequestScreenCaptureAccess()
    }

    func requestMicrophoneAccess(completion: @escaping (Bool) -> Void) {
        AVCaptureDevice.requestAccess(for: .audio) { granted in
            DispatchQueue.main.async { completion(granted) }
        }
    }

    func requestSpeechAccess(completion: @escaping (Bool) -> Void) {
        SFSpeechRecognizer.requestAuthorization { status in
            DispatchQueue.main.async { completion(status == .authorized) }
        }
    }

    /// Triggers Apple's official native consent dialog first (so macOS registers the app in the
    /// System Settings Privacy list automatically), then opens the exact System Settings pane if
    /// still not granted. Also supports `"enable_all_desktop"` and `"reveal_app"`.
    func requestAndOpen(kind: String, onUpdate: ((MacOSPermissionsSnapshot) -> Void)? = nil) {
        if kind == "reveal_app" {
            NSWorkspace.shared.activateFileViewerSelecting([Bundle.main.bundleURL])
            return
        }
        let targetKind = (kind == "enable_all_desktop")
            ? (snapshot().nextMissingDesktopPermissionKey ?? "accessibility")
            : kind
        switch targetKind {
        case "accessibility":
            requestAccessibilityPrompt()
            if !(AXIsProcessTrusted() && CGPreflightPostEventAccess()) {
                openSystemSettingsPane(for: "accessibility")
            }
        case "input_monitoring", "listen_event":
            requestInputMonitoringPrompt()
            if !CGPreflightListenEventAccess() {
                openSystemSettingsPane(for: "input_monitoring")
            }
        case "screen":
            requestScreenRecordingPrompt()
            if !CGPreflightScreenCaptureAccess() {
                openSystemSettingsPane(for: "screen")
            }
        case "microphone":
            requestMicrophoneAccess { [weak self] granted in
                if !granted { self?.openSystemSettingsPane(for: "microphone") }
                if let snap = self?.snapshot() { onUpdate?(snap) }
            }
        case "speech":
            requestSpeechAccess { [weak self] granted in
                if !granted { self?.openSystemSettingsPane(for: "speech") }
                if let snap = self?.snapshot() { onUpdate?(snap) }
            }
        default:
            openSystemSettingsPane(for: targetKind)
        }
        if let onUpdate {
            onUpdate(snapshot())
            startLivePolling(onChange: onUpdate)
        }
    }

    /// Watches live TCC status for up to 20s after opening System Settings so toggling a switch
    /// flips the Overlay badge to green immediately without requiring manual Refresh.
    func startLivePolling(onChange: @escaping (MacOSPermissionsSnapshot) -> Void) {
        guard NSClassFromString("XCTestCase") == nil else { return }
        pollTimer?.invalidate()
        var last = snapshot()
        var ticks = 0
        pollTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] timer in
            guard let self else { timer.invalidate(); return }
            ticks += 1
            let cur = self.snapshot()
            if cur != last {
                last = cur
                onChange(cur)
            }
            if ticks >= 20 || cur.allDesktopWithInputMonitoringGranted {
                timer.invalidate()
                self.pollTimer = nil
            }
        }
    }

    func stopLivePolling() {
        pollTimer?.invalidate()
        pollTimer = nil
    }

    func openSystemSettingsPane(for kind: String) {
        let urlString: String
        switch kind {
        case "accessibility":
            urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        case "input_monitoring", "listen_event":
            urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        case "screen":
            urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        case "microphone":
            urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        case "speech":
            urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition"
        default:
            urlString = "x-apple.systempreferences:com.apple.preference.security"
        }
        if let url = URL(string: urlString) {
            NSWorkspace.shared.open(url)
        }
    }
}
