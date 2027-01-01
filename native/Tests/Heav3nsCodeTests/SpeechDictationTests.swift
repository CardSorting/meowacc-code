// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

final class SpeechDictationTests: XCTestCase {
    func testTranscriptComposerInsertsAtCursorWithSmartSpacingAndMultiSegmentRollover() {
        var composer = SpeechTranscriptComposer()

        // 1. Empty composer
        composer.begin(existingText: "", selectedRange: NSRange(location: 0, length: 0))
        let u1 = composer.applyPartial("refactor the auth module")
        XCTAssertEqual(u1.text, "refactor the auth module")
        XCTAssertEqual(u1.cursorUTF16, 24)

        // 2. Multi-segment rollover (>60s continuous speech) preserves committed words cleanly
        _ = composer.commitCurrentSegment("refactor the auth module.")
        let u2 = composer.applyPartial("Also add unit tests.")
        XCTAssertEqual(u2.text, "refactor the auth module. Also add unit tests.")
        XCTAssertEqual(composer.finishCommit().text, "refactor the auth module. Also add unit tests.")
        XCTAssertFalse(composer.isActive)

        // 3. Mid-sentence insertion with smart spacing & punctuation awareness
        composer.begin(existingText: "Please fixthis bug.", selectedRange: NSRange(location: 10, length: 0))
        let mid = composer.applyPartial("quickly")
        XCTAssertEqual(mid.text, "Please fix quickly this bug.")

        // 4. Inside parentheses avoids ugly extra spaces
        composer.begin(existingText: "Check () now", selectedRange: NSRange(location: 7, length: 0))
        XCTAssertEqual(composer.applyPartial("logs").text, "Check (logs) now")

        // 5. Replacing selected text & canceling restores exact pre-dictation draft and selection
        let original = "Keep 🚀 this draft intact"
        let sel = NSRange(location: 8, length: 4)
        composer.begin(existingText: original, selectedRange: sel)
        _ = composer.applyPartial("temporary spoken words")
        let restored = composer.cancel()
        XCTAssertEqual(restored.text, original)
        XCTAssertEqual(restored.selection, sel)
        XCTAssertFalse(composer.isActive)

        // 6. Out-of-bounds UTF-16 selection clamps safely without crashing
        composer.begin(existingText: "hi", selectedRange: NSRange(location: 999, length: 50))
        XCTAssertEqual(composer.applyPartial("there").text, "hi there")
    }

    func testAudioRMSNormalizationAndElapsedFormatting() {
        let silence: [Float] = [0, 0, 0, 0]
        XCTAssertEqual(silence.withUnsafeBufferPointer { SpeechTranscriptComposer.normalizedRMSLevel(from: $0.baseAddress!, count: $0.count) }, 0, accuracy: 0.001)

        let loud: [Float] = [0.6, -0.6, 0.55, -0.58]
        let loudLevel = loud.withUnsafeBufferPointer { SpeechTranscriptComposer.normalizedRMSLevel(from: $0.baseAddress!, count: $0.count) }
        XCTAssertGreaterThan(loudLevel, 0.85)
        XCTAssertLessThanOrEqual(loudLevel, 1.0)

        let nonFinite: [Float] = [.nan, .infinity, 0]
        XCTAssertEqual(nonFinite.withUnsafeBufferPointer { SpeechTranscriptComposer.normalizedRMSLevel(from: $0.baseAddress!, count: $0.count) }, 0, accuracy: 0.001)

        XCTAssertEqual(SpeechTranscriptComposer.formatElapsed(0), "0:00")
        XCTAssertEqual(SpeechTranscriptComposer.formatElapsed(65), "1:05")
        XCTAssertEqual(SpeechTranscriptComposer.formatElapsed(-4), "0:00")
    }

    func testDictationErrorPrivacyRecoveryURLsAndInlineControls() {
        XCTAssertEqual(
            SpeechDictationError.microphoneDenied.privacySettingsURL?.absoluteString,
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        )
        XCTAssertEqual(
            SpeechDictationError.speechRecognitionDenied.privacySettingsURL?.absoluteString,
            "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition"
        )
        XCTAssertNil(SpeechDictationError.recognizerUnavailable.privacySettingsURL)

        let pill = DictationInlineStatusPill(frame: NSRect(x: 0, y: 0, width: 220, height: 24))
        defer { pill.dispose() }
        XCTAssertTrue(pill.isHidden)

        pill.update(dictation: .requestingPermission, synthesis: .idle)
        XCTAssertFalse(pill.isHidden)

        pill.update(dictation: .listening(elapsedSeconds: 12, onDevice: true), synthesis: .idle)
        XCTAssertFalse(pill.isHidden)
        pill.waveform.pushLevel(0.75)
        if let rep = pill.waveform.bitmapImageRepForCachingDisplay(in: pill.waveform.bounds) {
            pill.waveform.cacheDisplay(in: pill.waveform.bounds, to: rep)
        }
        pill.waveform.reduceMotionOverride = true
        pill.waveform.pushLevel(0.4)

        pill.update(dictation: .finalizing, synthesis: .idle)
        XCTAssertFalse(pill.isHidden)

        // Idle dictation with active TTS read-aloud displays the TTS pill cleanly
        pill.update(dictation: .idle, synthesis: .speaking(preview: "All tests passed."))
        XCTAssertFalse(pill.isHidden)
        pill.update(dictation: .idle, synthesis: .paused(preview: "All tests passed."))
        XCTAssertFalse(pill.isHidden)

        pill.update(dictation: .idle, synthesis: .idle)
        XCTAssertTrue(pill.isHidden)
    }

    func testMarkdownToSpeechSanitizerDeveloperVocabAndVADSilenceLogic() {
        let md = """
        ### Build Summary
        - Updated [WorkspaceWindow.swift](file:///Users/dev/WorkspaceWindow.swift) and **verified** `cargo test`.
        ```swift
        let secret = 42
        ```
        See https://example.com/docs for details.
        """
        let spoken = SpeechTextSanitizer.sanitizeForSpeech(md)
        XCTAssertTrue(spoken.contains("Build Summary"))
        XCTAssertTrue(spoken.contains("WorkspaceWindow.swift"))
        XCTAssertTrue(spoken.contains("swift code block omitted."))
        XCTAssertFalse(spoken.contains("file://"))
        XCTAssertFalse(spoken.contains("https://"))
        XCTAssertFalse(spoken.contains("```"))
        XCTAssertFalse(spoken.contains("**"))
        XCTAssertFalse(spoken.contains("let secret"))

        // Developer vocabulary includes core terms + workspace tokens
        let vocab = SpeechDeveloperVocabulary.contextualStrings(workspaceName: "HEAV3NS-MICRO")
        XCTAssertTrue(vocab.contains("MEOWACC"))
        XCTAssertTrue(vocab.contains("HEAV3NS-MICRO"))
        XCTAssertTrue(vocab.contains("MICRO"))

        // VAD never triggers before user begins speaking; triggers after 2.5s of quiet post-speech
        var vad = SpeechVoiceActivityTracker(speechLevelThreshold: 0.16)
        vad.observe(level: 0.02, hasTranscriptText: false, at: 0.0)
        XCTAssertFalse(vad.shouldAutoCommit(at: 10.0, silenceTimeoutSeconds: 2.5))
        vad.observe(level: 0.45, hasTranscriptText: true, at: 10.5)
        XCTAssertTrue(vad.hasDetectedSpeech)
        XCTAssertFalse(vad.shouldAutoCommit(at: 12.0, silenceTimeoutSeconds: 2.5))
        XCTAssertTrue(vad.shouldAutoCommit(at: 13.1, silenceTimeoutSeconds: 2.5))
    }

    func testSpeechSynthesisServiceLifecycleRateClampingAndVoiceSelection() {
        let tts = SpeechSynthesisService()
        defer { tts.dispose() }
        XCTAssertEqual(tts.state, .idle)
        XCTAssertNotNil(SpeechSynthesisService.bestAvailableVoice(localeIdentifier: "en-US"))

        tts.rateMultiplier = 5.0
        XCTAssertEqual(tts.rateMultiplier, 1.6, accuracy: 0.001)
        tts.rateMultiplier = 0.1
        XCTAssertEqual(tts.rateMultiplier, 0.7, accuracy: 0.001)

        XCTAssertFalse(tts.speak(markdown: "   "))
        XCTAssertTrue(tts.speak(markdown: "**All 384 tests passed.**"))
        XCTAssertTrue(tts.state.isActive)
        XCTAssertFalse(tts.state.isPaused)

        tts.togglePause()
        XCTAssertTrue(tts.state.isPaused)
        tts.togglePause()
        XCTAssertFalse(tts.state.isPaused)

        tts.stop()
        XCTAssertEqual(tts.state, .idle)
    }

    func testManualEditDuringDictationReAnchorsAndReadAloudIntegratesWithWorkspace() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-voice-e2e-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let ws = WorkspaceWindow(
            folder: dir,
            draftStore: WorkspaceDraftStore(folder: dir, root: dir),
            viewportStore: WorkspaceViewportStore(folder: dir)
        )
        defer { ws.dispose() }

        // 1. Manual keystroke during active dictation re-anchors cleanly without being overwritten
        ws.composer.string = "Hello"
        ws.transcriptComposer.begin(existingText: "Hello", selectedRange: NSRange(location: 5, length: 0))
        _ = ws.transcriptComposer.applyPartial("world")
        ws.composer.string = "Hello typed-manually"
        ws.composer.setSelectedRange(NSRange(location: 20, length: 0))
        ws.handleManualComposerEditDuringDictation()
        let nextPartial = ws.transcriptComposer.applyPartial("more voice")
        XCTAssertEqual(nextPartial.text, "Hello typed-manually more voice")

        // 2. Right-click voice context menu exposes Language and Read-Aloud Speed submenus
        let menu = try XCTUnwrap(ws.micButton.buildContextMenu?())
        XCTAssertTrue(menu.items.contains { $0.title == "Dictation Language" })
        XCTAssertTrue(menu.items.contains { $0.title == "Read-Aloud Speed" })

        // 3. Read Latest Assistant Reply finds assistant row, activates TTS pill, and Esc stops cleanly
        ws.rows = [
            ws.welcomeRow,
            TranscriptRow(id: "u1", title: "You", text: "Run tests", activity: false),
            TranscriptRow(id: "a1", title: "MEOWACC", text: "All tests **passed** cleanly!", activity: false)
        ]
        ws.readLatestAssistantReply()
        XCTAssertTrue(ws.isSpeechSynthesisActive)
        XCTAssertFalse(ws.dictationPill.isHidden)
        ws.cancelOperation(nil)
        XCTAssertFalse(ws.isSpeechSynthesisActive)
        XCTAssertTrue(ws.dictationPill.isHidden)
    }

    func testWorkspaceWindowComposerHasMicButtonAndRestoresDraftOnCancel() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-stt-ws-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let ws = WorkspaceWindow(
            folder: dir,
            draftStore: WorkspaceDraftStore(folder: dir, root: dir),
            viewportStore: WorkspaceViewportStore(folder: dir)
        )
        defer { ws.dispose() }

        XCTAssertFalse(ws.micButton.isHidden)
        XCTAssertTrue(ws.dictationPill.isHidden)
        XCTAssertTrue(ws.dictationPrivacyButton.isHidden)

        // Simulate active dictation session & verify cancelVoiceDictation restores exact prior draft
        ws.composer.string = "Original prompt"
        ws.transcriptComposer.begin(existingText: ws.composer.string, selectedRange: NSRange(location: 15, length: 0))
        let partial = ws.transcriptComposer.applyPartial("spoken addendum")
        ws.composer.string = partial.text
        XCTAssertEqual(ws.composer.string, "Original prompt spoken addendum")

        ws.cancelVoiceDictation()
        XCTAssertEqual(ws.composer.string, "Original prompt")
        XCTAssertFalse(ws.transcriptComposer.isActive)
    }

    func testInfoPlistAndEntitlementsDeclareHardenedMicrophoneAndSpeechPermissions() throws {
        // Guardrail: prevent future refactors from dropping macOS TCC keys or audio-input entitlement
        let packageRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let plistText = try String(contentsOf: packageRoot.appendingPathComponent("Info.plist"), encoding: .utf8)
        XCTAssertTrue(plistText.contains("NSMicrophoneUsageDescription"))
        XCTAssertTrue(plistText.contains("NSSpeechRecognitionUsageDescription"))

        let entText = try String(contentsOf: packageRoot.appendingPathComponent("App.entitlements"), encoding: .utf8)
        XCTAssertTrue(entText.contains("com.apple.security.device.audio-input"))
    }
}
