// [LAYER: INFRASTRUCTURE]
import AVFoundation
import Foundation

enum SpeechSynthesisState: Equatable {
    case idle
    case speaking(preview: String)
    case paused(preview: String)

    var isActive: Bool {
        switch self {
        case .speaking, .paused: return true
        case .idle: return false
        }
    }

    var isPaused: Bool {
        if case .paused = self { return true }
        return false
    }
}

/// Native zero-dependency macOS Text-to-Speech (Read-Aloud) engine powered by `AVSpeechSynthesizer`.
/// Automatically sanitizes Markdown/code blocks into crisp human prose, selects Apple's highest-quality
/// installed voice (.premium > .enhanced > .default), supports pause/resume/rate control, and stays
/// strictly silent in headless tests.
final class SpeechSynthesisService: NSObject, AVSpeechSynthesizerDelegate {
    var onStateChanged: ((SpeechSynthesisState) -> Void)?

    var rateMultiplier: Float = 1.0 {
        didSet { rateMultiplier = max(0.7, min(1.6, rateMultiplier)) }
    }

    private(set) var state: SpeechSynthesisState = .idle {
        didSet {
            guard state != oldValue else { return }
            onStateChanged?(state)
        }
    }

    private lazy var synthesizer: AVSpeechSynthesizer = {
        let s = AVSpeechSynthesizer()
        s.delegate = self
        return s
    }()
    private var synthesizerInitialized = false
    private var currentPreview: String = ""

    override init() {
        super.init()
    }

    deinit { dispose() }

    func dispose() {
        stop()
        if synthesizerInitialized {
            synthesizer.delegate = nil
        }
        onStateChanged = nil
    }

    /// Speaks sanitized Markdown text using the best available macOS voice for the active locale.
    @discardableResult
    func speak(markdown: String, localeIdentifier: String? = nil) -> Bool {
        let clean = SpeechTextSanitizer.sanitizeForSpeech(markdown)
        guard !clean.isEmpty else { return false }

        let preview = String(clean.prefix(46)) + (clean.count > 46 ? "…" : "")
        currentPreview = preview

        // Never play live audio during headless XCTest or integration-probe runs
        if ProcessInfo.processInfo.arguments.contains("--integration-probe") || NSClassFromString("XCTestCase") != nil {
            state = .speaking(preview: preview)
            return true
        }

        synthesizerInitialized = true
        if synthesizer.isSpeaking || synthesizer.isPaused {
            synthesizer.stopSpeaking(at: .immediate)
        }

        let utterance = AVSpeechUtterance(string: clean)
        utterance.voice = Self.bestAvailableVoice(localeIdentifier: localeIdentifier)
        let scaledRate = AVSpeechUtteranceDefaultSpeechRate * rateMultiplier
        utterance.rate = max(AVSpeechUtteranceMinimumSpeechRate, min(AVSpeechUtteranceMaximumSpeechRate, scaledRate))
        utterance.pitchMultiplier = 1.0
        utterance.volume = 0.92
        state = .speaking(preview: preview)
        synthesizer.speak(utterance)
        return true
    }

    func togglePause() {
        guard state.isActive else { return }
        if ProcessInfo.processInfo.arguments.contains("--integration-probe") || NSClassFromString("XCTestCase") != nil {
            state = state.isPaused ? .speaking(preview: currentPreview) : .paused(preview: currentPreview)
            return
        }
        guard synthesizerInitialized else { return }
        if synthesizer.isPaused {
            synthesizer.continueSpeaking()
            state = .speaking(preview: currentPreview)
        } else if synthesizer.isSpeaking {
            synthesizer.pauseSpeaking(at: .word)
            state = .paused(preview: currentPreview)
        }
    }

    func stop() {
        if synthesizerInitialized && (synthesizer.isSpeaking || synthesizer.isPaused) {
            synthesizer.stopSpeaking(at: .immediate)
        }
        currentPreview = ""
        if state != .idle { state = .idle }
    }

    /// Picks the highest-quality installed voice for the requested locale (Premium > Enhanced > Default).
    static func bestAvailableVoice(localeIdentifier: String? = nil) -> AVSpeechSynthesisVoice? {
        let targetLang = (localeIdentifier?.isEmpty == false ? localeIdentifier! : Locale.autoupdatingCurrent.identifier)
            .replacingOccurrences(of: "_", with: "-")
        let langPrefix = String(targetLang.prefix(2)).lowercased()
        let voices = AVSpeechSynthesisVoice.speechVoices().filter {
            $0.language.lowercased().hasPrefix(langPrefix)
        }
        let sorted = voices.sorted { lhs, rhs in
            let lExact = lhs.language.caseInsensitiveCompare(targetLang) == .orderedSame ? 1 : 0
            let rExact = rhs.language.caseInsensitiveCompare(targetLang) == .orderedSame ? 1 : 0
            if lExact != rExact { return lExact > rExact }
            return lhs.quality.rawValue > rhs.quality.rawValue
        }
        return sorted.first ?? AVSpeechSynthesisVoice(language: targetLang) ?? AVSpeechSynthesisVoice(language: "en-US")
    }

    // MARK: - AVSpeechSynthesizerDelegate

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.currentPreview = ""
            self.state = .idle
        }
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.currentPreview = ""
            self.state = .idle
        }
    }
}
