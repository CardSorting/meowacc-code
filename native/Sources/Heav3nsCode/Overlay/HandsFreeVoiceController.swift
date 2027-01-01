// [LAYER: INFRASTRUCTURE]
import Foundation

enum DirectHudCommandVerdict: Equatable {
    case eligible(label: String)
    case refusedSafetyGuard(reason: String)
    case notEligible
}

enum LocalVoiceCommand: String, Equatable {
    case emergencyStop = "emergency_stop"
    case humanTakeOver = "human_take_over"
    case resumeAgent = "resume_agent"
    case approvePending = "approve_pending"
    case denyPending = "deny_pending"
    case undoLast = "undo_last"
    case expandOverlay = "expand_overlay"
    case collapseOverlay = "collapse_overlay"
    case verifyPhase = "verify_phase"

    var spokenAcknowledgement: String {
        switch self {
        case .emergencyStop: return "Stopped. You have control."
        case .humanTakeOver: return "Paused. You have control."
        case .resumeAgent: return "Resumed."
        case .approvePending: return "Approved."
        case .denyPending: return "Denied."
        case .undoLast: return "Undoing last action."
        case .expandOverlay: return "Overlay expanded."
        case .collapseOverlay: return "Overlay minimized."
        case .verifyPhase: return "Verifying current phase."
        }
    }
}

/// Coordinates hands-free voice dictation, Text-to-Speech narration, 0ms local voice kill-switch/approval
/// interception, barge-in interruption (stops TTS immediately when user speaks), and continuous auto-rearm.
final class HandsFreeVoiceController {
    let dictation: SpeechDictationService
    let synthesis: SpeechSynthesisService

    var handsFreeContinuousMode: Bool = false {
        didSet {
            dictation.autoStopOnSilence = handsFreeContinuousMode
            dictation.silenceAutoCommitSeconds = 1.8
        }
    }
    var readAloudEnabled: Bool = true
    var localeIdentifier: String? = nil

    var onLocalCommand: ((LocalVoiceCommand) -> Void)?
    var onSpokenInstructionCommitted: ((String) -> Void)?
    var onPartialTranscript: ((String) -> Void)?
    var onAudioLevel: ((Float) -> Void)?
    var onVoiceStateChanged: ((SpeechDictationState) -> Void)?

    private var latestPartial: String = ""
    private var pendingRearmAfterSpeech: Bool = false
    private var lastImmediateKillAt: CFAbsoluteTime = 0
    var immediateKillDebounceSeconds: TimeInterval = 1.0

    init(
        dictation: SpeechDictationService = SpeechDictationService(),
        synthesis: SpeechSynthesisService = SpeechSynthesisService()
    ) {
        self.dictation = dictation
        self.synthesis = synthesis
        wireCallbacks()
    }

    deinit { dispose() }

    private func wireCallbacks() {
        dictation.onStateChanged = { [weak self] state in
            self?.onVoiceStateChanged?(state)
        }
        dictation.onAudioLevel = { [weak self] level in
            guard let self else { return }
            // Barge-in: if user speaks loudly while TTS is reading aloud, interrupt TTS immediately.
            if level > 0.28, self.synthesis.state.isActive {
                self.synthesis.stop()
            }
            self.onAudioLevel?(level)
        }
        dictation.onPartialTranscript = { [weak self] partial in
            guard let self else { return }
            self.latestPartial = partial
            self.onPartialTranscript?(partial)
            // Instant 0ms kill-switch even BEFORE silence timeout finishes, with 1s debounce against double-fire!
            if let cmd = Self.parseLocalCommand(partial), cmd == .emergencyStop || cmd == .humanTakeOver {
                let now = CFAbsoluteTimeGetCurrent()
                if now - self.lastImmediateKillAt < self.immediateKillDebounceSeconds {
                    return
                }
                self.lastImmediateKillAt = now
                self.latestPartial = ""
                self.dictation.stop()
                self.synthesis.stop()
                self.onLocalCommand?(cmd)
            }
        }
        dictation.onSegmentCommitted = { [weak self] text in
            self?.handleCommittedTranscript(text)
        }
        dictation.onFinished = { [weak self] in
            guard let self else { return }
            let trimmed = self.latestPartial.trimmingCharacters(in: .whitespacesAndNewlines)
            self.latestPartial = ""
            if !trimmed.isEmpty {
                self.handleCommittedTranscript(trimmed)
            }
        }
        synthesis.onStateChanged = { [weak self] state in
            guard let self else { return }
            if state == .idle, self.pendingRearmAfterSpeech, self.handsFreeContinuousMode {
                self.pendingRearmAfterSpeech = false
                self.startListening()
            }
        }
    }

    func toggleListening() {
        if dictation.state.isBusy {
            dictation.finishAndCommit()
        } else {
            startListening()
        }
    }

    func startListening() {
        if synthesis.state.isActive { synthesis.stop() }
        latestPartial = ""
        dictation.autoStopOnSilence = handsFreeContinuousMode
        dictation.start(localeIdentifier: localeIdentifier, workspaceName: "HEAV3NS-OVER")
    }

    func stopListening() {
        pendingRearmAfterSpeech = false
        latestPartial = ""
        dictation.stop()
    }

    func speakResponse(_ markdown: String, rearmAfterwards: Bool = true) {
        guard readAloudEnabled else {
            if rearmAfterwards && handsFreeContinuousMode { startListening() }
            return
        }
        if dictation.state.isBusy { dictation.stop() }
        pendingRearmAfterSpeech = rearmAfterwards && handsFreeContinuousMode
        let spoke = synthesis.speak(markdown: markdown, localeIdentifier: localeIdentifier)
        if !spoke, pendingRearmAfterSpeech {
            pendingRearmAfterSpeech = false
            startListening()
        }
    }

    /// Processes a committed voice transcript (public for deterministic tests).
    func handleCommittedTranscript(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        latestPartial = ""
        if let cmd = Self.parseLocalCommand(trimmed) {
            onLocalCommand?(cmd)
            return
        }
        onSpokenInstructionCommitted?(trimmed)
    }

    /// Mirrors Rust `parse_local_voice_control_intent` for 0ms host-side voice control without false positives.
    static func parseLocalCommand(_ transcript: String) -> LocalVoiceCommand? {
        let cleaned = transcript.lowercased().map { ch -> Character in
            (ch.isLetter || ch.isNumber || ch == " " || ch == "'") ? ch : " "
        }
        let collapsed = String(cleaned).split(whereSeparator: \.isWhitespace).joined(separator: " ")
        guard !collapsed.isEmpty, collapsed.count <= 48 else { return nil }

        let prefixes = ["hey heavens ", "ok heavens ", "heavens ", "hey lumi ", "lumi ", "overlay ", "agent "]
        var stripped = collapsed
        for prefix in prefixes where stripped.hasPrefix(prefix) {
            stripped = String(stripped.dropFirst(prefix.count))
            break
        }
        stripped = stripped.trimmingCharacters(in: .whitespacesAndNewlines)

        switch stripped {
        case "stop", "stop now", "stop everything", "abort", "cancel", "cancel everything", "halt", "freeze", "emergency stop":
            return .emergencyStop
        case "pause", "pause agent", "take over", "i'll take over", "my turn", "hands off", "hold on":
            return .humanTakeOver
        case "resume", "continue", "carry on", "go ahead", "resume agent":
            return .resumeAgent
        case "approve", "allow", "allow once", "confirm", "yes allow", "yes approve":
            return .approvePending
        case "deny", "reject", "block", "no deny", "don't allow", "do not allow":
            return .denyPending
        case "undo", "undo that", "undo last", "revert", "take that back":
            return .undoLast
        case "show overlay", "expand overlay", "open overlay", "open hud", "show hud":
            return .expandOverlay
        case "hide overlay", "collapse overlay", "minimize overlay", "close hud", "hide hud":
            return .collapseOverlay
        case "verify phase", "verify pass", "next phase", "advance phase":
            return .verifyPhase
        default:
            return nil
        }
    }

    /// Mirrors Rust `parse_direct_hud_command` for 0ms typed & spoken HUD navigation commands
    /// (`"Switch to Budget tab."`, `"Uh, next tab."`, `"Reload page"`) with strict clause-aware denial/correction guards.
    static func classifyDirectHudCommand(_ raw: String) -> DirectHudCommandVerdict {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= 96, !trimmed.hasPrefix("/"), !trimmed.contains("?") else {
            return .notEligible
        }
        let cleaned = trimmed.lowercased().map { ch -> Character in
            (ch.isLetter || ch.isNumber || ch == " " || ch == "'" || ch == "-" || ch == ".") ? ch : " "
        }
        let trimSet = CharacterSet(charactersIn: ".'-")
        let collapsed = String(cleaned)
            .split(whereSeparator: \.isWhitespace)
            .map { String($0).trimmingCharacters(in: trimSet) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
        guard !collapsed.isEmpty else { return .notEligible }
        let padded = " \(collapsed) "

        let unconditionalRefusals = [
            "don't", "dont", "do not", "never", "never mind", "nevermind", "scratch that",
            "forget that", "forget it", "i meant", "sorry", "stay on", "keep this",
            "instead of", "without", "undo", "mistake", "actually"
        ]
        for marker in unconditionalRefusals where padded.contains(" \(marker) ") {
            return .refusedSafetyGuard(reason: "negation_or_correction_guard:\(marker)")
        }
        let leadingAborts: Set<String> = ["no", "not", "cancel", "deny", "reject", "stop", "abort", "wait"]
        if let first = collapsed.split(separator: " ").first, leadingAborts.contains(String(first)) {
            return .refusedSafetyGuard(reason: "leading_denial_guard:\(first)")
        }

        let compounds = [
            "and", "then", "after", "before", "click", "type", "fill", "enter", "submit",
            "export", "download", "upload", "delete", "remove", "search for", "find",
            "summarize", "explain", "compare", "check", "verify", "copy", "paste", "save", "edit", "write", "read", "screenshot", "capture"
        ]
        for marker in compounds where padded.contains(" \(marker) ") {
            return .notEligible
        }

        var s = collapsed
        while true {
            let before = s
            for prefix in ["uh ", "um ", "erm ", "okay ", "ok ", "alright ", "hey heavens ", "ok heavens ", "heavens ", "hey lumi ", "lumi ", "overlay ", "agent ", "please "] {
                if s.hasPrefix(prefix) { s = String(s.dropFirst(prefix.count)).trimmingCharacters(in: .whitespacesAndNewlines) }
            }
            if s.hasSuffix(" please") { s = String(s.dropLast(" please".count)).trimmingCharacters(in: .whitespacesAndNewlines) }
            if s == before { break }
        }
        if let postFirst = s.split(separator: " ").first, leadingAborts.contains(String(postFirst)) {
            return .refusedSafetyGuard(reason: "leading_denial_guard:\(postFirst)")
        }

        if ["next tab", "go to next tab", "switch to next tab", "tab right", "next browser tab"].contains(s) { return .eligible(label: "next_tab") }
        if ["previous tab", "prev tab", "go to previous tab", "go to prev tab", "switch to previous tab", "switch to prev tab", "tab left", "previous browser tab", "prior tab"].contains(s) { return .eligible(label: "previous_tab") }
        if ["last tab", "go to last tab", "switch to last tab"].contains(s) { return .eligible(label: "switch_tab_last") }
        if ["new tab", "open new tab", "open a new tab"].contains(s) { return .eligible(label: "new_tab") }
        if ["reopen tab", "reopen closed tab", "reopen last tab", "reopen last closed tab"].contains(s) { return .eligible(label: "reopen_closed_tab") }
        if ["list tabs", "show tabs", "show open tabs", "open tabs"].contains(s) { return .eligible(label: "list_tabs") }
        if ["go back", "back", "navigate back", "previous page"].contains(s) { return .eligible(label: "history:back") }
        if ["go forward", "forward", "navigate forward", "next page"].contains(s) { return .eligible(label: "history:forward") }
        if ["reload", "reload page", "reload tab", "refresh", "refresh page", "refresh tab"].contains(s) { return .eligible(label: "history:reload") }
        if ["close tab", "close this tab", "close active tab", "close current tab"].contains(s) { return .eligible(label: "close_tab") }
        if ["scroll down", "page down"].contains(s) { return .eligible(label: "scroll:down") }
        if ["scroll up", "page up"].contains(s) { return .eligible(label: "scroll:up") }
        if ["scroll to top", "scroll top", "go to top"].contains(s) { return .eligible(label: "scroll:top") }
        if ["scroll to bottom", "scroll bottom", "go to bottom"].contains(s) { return .eligible(label: "scroll:bottom") }

        var body = s
        var hadVerb = false
        for p in ["switch to the ", "switch to ", "go to the ", "go to ", "jump to the ", "jump to ", "focus the ", "focus ", "select the ", "select ", "open the ", "open ", "show the ", "show "] {
            if body.hasPrefix(p) { body = String(body.dropFirst(p.count)).trimmingCharacters(in: .whitespacesAndNewlines); hadVerb = true; break }
        }
        let ordinals: [String: Int] = ["1": 1, "1st": 1, "first": 1, "one": 1, "2": 2, "2nd": 2, "second": 2, "two": 2, "3": 3, "3rd": 3, "third": 3, "three": 3, "4": 4, "4th": 4, "fourth": 4, "four": 4, "5": 5, "5th": 5, "fifth": 5, "five": 5, "6": 6, "6th": 6, "sixth": 6, "7": 7, "7th": 7, "seventh": 7, "8": 8, "8th": 8, "eighth": 8, "9": 9, "9th": 9, "ninth": 9]
        if body.hasPrefix("tab ") {
            let q = String(body.dropFirst(4)).trimmingCharacters(in: .whitespacesAndNewlines)
            if let idx = ordinals[q] ?? Int(q).flatMap({ (1...32).contains($0) ? $0 : nil }) { return .eligible(label: "switch_tab_index:\(idx)") }
            if !q.isEmpty, q.split(separator: " ").count <= 4 { return .eligible(label: "switch_tab:\(q)") }
        }
        if body.hasSuffix(" tab") {
            let q = String(body.dropLast(4)).trimmingCharacters(in: .whitespacesAndNewlines)
            if let idx = ordinals[q] ?? Int(q).flatMap({ (1...32).contains($0) ? $0 : nil }) { return .eligible(label: "switch_tab_index:\(idx)") }
            if !q.isEmpty, q.split(separator: " ").count <= 4 { return .eligible(label: "switch_tab:\(q)") }
        }
        if hadVerb {
            let apps: [String: String] = ["chrome": "Google Chrome", "google chrome": "Google Chrome", "safari": "Safari", "finder": "Finder", "terminal": "Terminal", "slack": "Slack", "notes": "Notes", "mail": "Mail", "calendar": "Calendar", "messages": "Messages", "vscode": "Visual Studio Code", "vs code": "Visual Studio Code", "visual studio code": "Visual Studio Code", "cursor": "Cursor", "xcode": "Xcode"]
            if let app = apps[body] { return .eligible(label: "focus_app:\(app)") }
        }
        return .notEligible
    }

    func dispose() {
        dictation.dispose()
        synthesis.dispose()
        onLocalCommand = nil
        onSpokenInstructionCommitted = nil
        onPartialTranscript = nil
        onAudioLevel = nil
        onVoiceStateChanged = nil
    }
}
