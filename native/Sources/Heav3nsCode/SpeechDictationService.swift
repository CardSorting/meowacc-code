// [LAYER: INFRASTRUCTURE]
import AVFoundation
import Foundation
import Speech

enum SpeechDictationError: Equatable, Error {
    case microphoneDenied
    case speechRecognitionDenied
    case recognizerUnavailable
    case audioInputUnavailable(String)
    case recognitionFailed(String)

    var userMessage: String {
        switch self {
        case .microphoneDenied:
            return "Microphone access is turned off for MEOWACC. Enable it in System Settings → Privacy & Security → Microphone."
        case .speechRecognitionDenied:
            return "Speech Recognition is turned off for MEOWACC. Enable it in System Settings → Privacy & Security → Speech Recognition."
        case .recognizerUnavailable:
            return "macOS Speech Recognition is currently unavailable for this locale. Check your connection or Dictation settings."
        case .audioInputUnavailable(let detail):
            return "No active microphone input was available (\(detail)). Check your macOS Sound Input device and try again."
        case .recognitionFailed(let detail):
            return "Voice dictation stopped: \(detail)"
        }
    }

    var privacySettingsURL: URL? {
        switch self {
        case .microphoneDenied:
            return URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        case .speechRecognitionDenied:
            return URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition")
        default:
            return nil
        }
    }
}

enum SpeechDictationState: Equatable {
    case idle
    case requestingPermission
    case listening(elapsedSeconds: Int, onDevice: Bool)
    case finalizing
    case error(SpeechDictationError)

    var isListening: Bool {
        if case .listening = self { return true }
        return false
    }

    var isBusy: Bool {
        switch self {
        case .requestingPermission, .listening, .finalizing: return true
        default: return false
        }
    }
}

/// Resilient native macOS Speech-to-Text service backed by `AVAudioEngine` + `SFSpeechRecognizer`.
/// Features software-engineering contextual vocabulary biasing, soft trailing-word finalization,
/// hardware format-safe tap installation (`format: nil`), optional VAD silence auto-commit,
/// >60s seamless segment rollover, route-change notifications, and generation-gated cancellation.
final class SpeechDictationService {
    var onStateChanged: ((SpeechDictationState) -> Void)?
    var onPartialTranscript: ((String) -> Void)?
    var onSegmentCommitted: ((String) -> Void)?
    var onFinished: (() -> Void)?
    var onAudioLevel: ((Float) -> Void)?
    var onRouteChanged: (() -> Void)?

    var autoStopOnSilence: Bool = false
    var silenceAutoCommitSeconds: TimeInterval = 2.5

    private(set) var state: SpeechDictationState = .idle {
        didSet {
            guard state != oldValue else { return }
            onStateChanged?(state)
        }
    }

    private var audioEngine: AVAudioEngine?
    private var speechRecognizer: SFSpeechRecognizer?
    private let requestLock = NSLock()
    private var recognitionRequest: SFSpeechAudioBufferRecognitionRequest?
    private var recognitionTask: SFSpeechRecognitionTask?
    private var configChangeObserver: NSObjectProtocol?
    private var elapsedTimer: Timer?
    private var finalizeTimer: Timer?
    private var startedAt: Date?
    private var onDeviceActive: Bool = false
    private var contextualTerms: [String] = SpeechDeveloperVocabulary.baseTerms
    private var vadTracker = SpeechVoiceActivityTracker()
    private var sawPartialTranscriptInSession: Bool = false
    private var sessionGeneration: UInt64 = 0
    private var lastLevelDispatch: TimeInterval = 0
    private var tapInstalled: Bool = false
    private let maxContinuousSeconds: Int = 300

    init() {}

    deinit { dispose() }

    func dispose() {
        hardStop(resetToIdle: true)
        onStateChanged = nil
        onPartialTranscript = nil
        onSegmentCommitted = nil
        onFinished = nil
        onAudioLevel = nil
        onRouteChanged = nil
    }

    static func supportedLocaleIdentifiers() -> [String] {
        let preferred = ["en-US", "en-GB", "es-ES", "es-MX", "fr-FR", "de-DE", "ja-JP", "zh-CN", "ko-KR", "pt-BR", "it-IT"]
        let installed = Set(SFSpeechRecognizer.supportedLocales().map(\.identifier))
        let curated = preferred.filter { installed.contains($0) }
        return curated.isEmpty ? Array(installed).sorted().prefix(12).map { $0 } : curated
    }

    func start(localeIdentifier: String? = nil, workspaceName: String? = nil) {
        if state.isBusy { return }
        sessionGeneration &+= 1
        let gen = sessionGeneration
        contextualTerms = SpeechDeveloperVocabulary.contextualStrings(workspaceName: workspaceName)
        vadTracker.reset()
        sawPartialTranscriptInSession = false
        state = .requestingPermission

        let resolvedLocale: Locale = {
            if let id = localeIdentifier, !id.isEmpty { return Locale(identifier: id) }
            return .autoupdatingCurrent
        }()

        requestPermissions { [weak self] result in
            DispatchQueue.main.async {
                guard let self, self.sessionGeneration == gen else { return }
                switch result {
                case .success:
                    self.beginCapture(locale: resolvedLocale, generation: gen)
                case .failure(let err):
                    self.state = .error(err)
                }
            }
        }
    }

    /// Soft stop: stops microphone capture immediately and flushes trailing buffered audio
    /// (up to 450ms) so the user's final spoken words are never cut off.
    func finishAndCommit() {
        guard state.isListening else {
            hardStop(resetToIdle: true)
            return
        }
        let gen = sessionGeneration
        teardownAudioHardwareOnly()
        state = .finalizing

        requestLock.lock()
        let activeReq = recognitionRequest
        requestLock.unlock()
        activeReq?.endAudio()

        finalizeTimer?.invalidate()
        finalizeTimer = Timer.scheduledTimer(withTimeInterval: 0.45, repeats: false) { [weak self] _ in
            guard let self, self.sessionGeneration == gen else { return }
            self.completeFinalization()
        }
    }

    /// Immediate synchronous stop (used on Cancel, Enter-to-send, conversation switch, or close).
    func stop() {
        hardStop(resetToIdle: true)
    }

    // MARK: - Permissions

    private func requestPermissions(completion: @escaping (Result<Void, SpeechDictationError>) -> Void) {
        let micStatus = AVCaptureDevice.authorizationStatus(for: .audio)
        switch micStatus {
        case .denied, .restricted:
            completion(.failure(.microphoneDenied))
            return
        case .authorized:
            requestSpeechAuthorization(completion: completion)
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] granted in
                guard let self else { return }
                if !granted { completion(.failure(.microphoneDenied)); return }
                self.requestSpeechAuthorization(completion: completion)
            }
        @unknown default:
            completion(.failure(.microphoneDenied))
        }
    }

    private func requestSpeechAuthorization(completion: @escaping (Result<Void, SpeechDictationError>) -> Void) {
        switch SFSpeechRecognizer.authorizationStatus() {
        case .authorized:
            completion(.success(()))
        case .denied, .restricted:
            completion(.failure(.speechRecognitionDenied))
        case .notDetermined:
            SFSpeechRecognizer.requestAuthorization { status in
                if status == .authorized { completion(.success(())) }
                else { completion(.failure(.speechRecognitionDenied)) }
            }
        @unknown default:
            completion(.failure(.speechRecognitionDenied))
        }
    }

    // MARK: - Audio Capture & Recognition Pipeline

    private func beginCapture(locale: Locale, generation: UInt64) {
        guard let recognizer = SFSpeechRecognizer(locale: locale) ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US")),
              recognizer.isAvailable else {
            state = .error(.recognizerUnavailable)
            return
        }

        let engine = AVAudioEngine()
        let inputNode = engine.inputNode
        let format = inputNode.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            state = .error(.audioInputUnavailable("zero sample rate or channel count"))
            return
        }

        speechRecognizer = recognizer
        audioEngine = engine
        onDeviceActive = recognizer.supportsOnDeviceRecognition
        startedAt = Date()

        startRecognitionSegment(recognizer: recognizer, forceNetwork: false, generation: generation)

        // Pass `format: nil` after validating outputFormat to avoid Bluetooth HFP/macOS bus format mismatch exceptions.
        inputNode.installTap(onBus: 0, bufferSize: 1024, format: nil) { [weak self] buffer, _ in
            guard let self else { return }
            self.requestLock.lock()
            let activeReq = self.recognitionRequest
            self.requestLock.unlock()
            activeReq?.append(buffer)

            if let channelData = buffer.floatChannelData?[0] {
                let level = SpeechTranscriptComposer.normalizedRMSLevel(from: channelData, count: Int(buffer.frameLength))
                let now = Date().timeIntervalSinceReferenceDate
                if now - self.lastLevelDispatch >= 0.045 {
                    self.lastLevelDispatch = now
                    DispatchQueue.main.async { [weak self] in
                        guard let self, self.sessionGeneration == generation, self.state.isListening else { return }
                        self.onAudioLevel?(level)
                        self.vadTracker.observe(level: level, hasTranscriptText: self.sawPartialTranscriptInSession, at: now)
                        if self.autoStopOnSilence && self.vadTracker.shouldAutoCommit(at: now, silenceTimeoutSeconds: self.silenceAutoCommitSeconds) {
                            self.finishAndCommit()
                        }
                    }
                }
            }
        }
        tapInstalled = true

        configChangeObserver = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange,
            object: engine,
            queue: .main
        ) { [weak self] _ in
            guard let self, self.sessionGeneration == generation, self.state.isListening else { return }
            self.hardStop(resetToIdle: true)
            self.onRouteChanged?()
        }

        engine.prepare()
        do {
            try engine.start()
        } catch {
            hardStop(resetToIdle: false)
            state = .error(.audioInputUnavailable(error.localizedDescription))
            return
        }

        state = .listening(elapsedSeconds: 0, onDevice: onDeviceActive)
        elapsedTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            guard let self, self.sessionGeneration == generation, let startedAt = self.startedAt else { return }
            let elapsed = Int(Date().timeIntervalSince(startedAt))
            if elapsed >= self.maxContinuousSeconds {
                self.finishAndCommit()
                return
            }
            if self.state.isListening {
                self.state = .listening(elapsedSeconds: elapsed, onDevice: self.onDeviceActive)
            }
        }
    }

    private func startRecognitionSegment(recognizer: SFSpeechRecognizer, forceNetwork: Bool, generation: UInt64) {
        recognitionTask?.cancel()
        recognitionTask = nil

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        request.taskHint = .dictation
        request.contextualStrings = contextualTerms
        if #available(macOS 13.0, *) { request.addsPunctuation = true }
        request.requiresOnDeviceRecognition = !forceNetwork && recognizer.supportsOnDeviceRecognition

        requestLock.lock()
        let oldReq = recognitionRequest
        recognitionRequest = request
        requestLock.unlock()
        oldReq?.endAudio()

        recognitionTask = recognizer.recognitionTask(with: request) { [weak self] result, error in
            DispatchQueue.main.async {
                guard let self, self.sessionGeneration == generation else { return }
                if let result {
                    let transcript = result.bestTranscription.formattedString
                    if !transcript.isEmpty { self.sawPartialTranscriptInSession = true }
                    if result.isFinal {
                        self.onSegmentCommitted?(transcript)
                        if self.state == .finalizing {
                            self.completeFinalization()
                        } else if self.state.isListening, let rec = self.speechRecognizer {
                            self.startRecognitionSegment(recognizer: rec, forceNetwork: !self.onDeviceActive, generation: generation)
                        }
                    } else {
                        self.onPartialTranscript?(transcript)
                    }
                    return
                }

                if let error {
                    let nsErr = error as NSError
                    if self.state == .finalizing {
                        self.completeFinalization()
                        return
                    }
                    if !self.state.isListening || nsErr.code == 216 || nsErr.code == 203 || nsErr.code == 1110 {
                        return
                    }
                    if !forceNetwork && self.onDeviceActive, let rec = self.speechRecognizer {
                        self.onDeviceActive = false
                        self.startRecognitionSegment(recognizer: rec, forceNetwork: true, generation: generation)
                        return
                    }
                    self.hardStop(resetToIdle: false)
                    self.state = .error(.recognitionFailed(error.localizedDescription))
                }
            }
        }
    }

    private func completeFinalization() {
        finalizeTimer?.invalidate()
        finalizeTimer = nil
        hardStop(resetToIdle: true)
        onFinished?()
    }

    private func teardownAudioHardwareOnly() {
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        startedAt = nil

        if let observer = configChangeObserver {
            NotificationCenter.default.removeObserver(observer)
            configChangeObserver = nil
        }
        if let engine = audioEngine {
            if tapInstalled {
                engine.inputNode.removeTap(onBus: 0)
                tapInstalled = false
            }
            if engine.isRunning { engine.stop() }
            audioEngine = nil
        }
        onAudioLevel?(0)
    }

    private func hardStop(resetToIdle: Bool) {
        sessionGeneration &+= 1
        finalizeTimer?.invalidate()
        finalizeTimer = nil
        teardownAudioHardwareOnly()

        requestLock.lock()
        let finishingReq = recognitionRequest
        recognitionRequest = nil
        requestLock.unlock()
        finishingReq?.endAudio()
        recognitionTask?.cancel()
        recognitionTask = nil
        speechRecognizer = nil

        if resetToIdle && state != .idle {
            state = .idle
        }
    }
}
