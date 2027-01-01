// [LAYER: UI]
import AppKit
import Foundation

extension WorkspaceWindow {
    private static let voiceLocaleKey = "meowacc.voice.locale"
    private static let voiceAutoStopKey = "meowacc.voice.autoStopOnSilence"
    private static let voiceAutoReadKey = "meowacc.voice.autoReadReplies"
    private static let voiceTtsRateKey = "meowacc.voice.ttsRate"

    var isVoiceDictationActive: Bool { dictationService.state.isBusy }
    var isSpeechSynthesisActive: Bool { speechSynthesisService.state.isActive }

    var preferredDictationLocale: String? {
        get { UserDefaults.standard.string(forKey: Self.voiceLocaleKey) }
        set {
            if let newValue, !newValue.isEmpty { UserDefaults.standard.set(newValue, forKey: Self.voiceLocaleKey) }
            else { UserDefaults.standard.removeObject(forKey: Self.voiceLocaleKey) }
        }
    }

    var voiceAutoStopEnabled: Bool {
        get { UserDefaults.standard.bool(forKey: Self.voiceAutoStopKey) }
        set {
            UserDefaults.standard.set(newValue, forKey: Self.voiceAutoStopKey)
            dictationService.autoStopOnSilence = newValue
        }
    }

    var voiceAutoReadRepliesEnabled: Bool {
        get { UserDefaults.standard.bool(forKey: Self.voiceAutoReadKey) }
        set { UserDefaults.standard.set(newValue, forKey: Self.voiceAutoReadKey) }
    }

    var voiceReadAloudRate: Float {
        get {
            let saved = UserDefaults.standard.float(forKey: Self.voiceTtsRateKey)
            return saved > 0.5 ? saved : 1.0
        }
        set {
            UserDefaults.standard.set(newValue, forKey: Self.voiceTtsRateKey)
            speechSynthesisService.rateMultiplier = newValue
        }
    }

    func setupVoiceDictation() {
        dictationService.autoStopOnSilence = voiceAutoStopEnabled
        speechSynthesisService.rateMultiplier = voiceReadAloudRate

        micButton.target = self
        micButton.action = #selector(toggleVoiceDictation)
        micButton.bezelStyle = .rounded
        micButton.image = NSImage(systemSymbolName: "mic", accessibilityDescription: "Voice Dictation")
        micButton.imagePosition = .imageOnly
        micButton.toolTip = "Dictate prompt with voice (⇧⌘V) · Right-click for language & read-aloud options"
        micButton.setAccessibilityLabel("Start voice dictation. Right-click for language and read-aloud options.")
        micButton.setContentHuggingPriority(.required, for: .horizontal)
        micButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        micButton.buildContextMenu = { [weak self] in self?.buildVoiceOptionsMenu() ?? NSMenu() }

        dictationPill.onCancelDictation = { [weak self] in self?.cancelVoiceDictation() }
        dictationPill.onTogglePauseTTS = { [weak self] in self?.speechSynthesisService.togglePause() }
        dictationPill.onStopTTS = { [weak self] in self?.stopReadAloud() }

        dictationPrivacyButton.target = self
        dictationPrivacyButton.action = #selector(openDictationPrivacySettings)
        dictationPrivacyButton.bezelStyle = .rounded
        dictationPrivacyButton.controlSize = .small
        dictationPrivacyButton.isHidden = true

        dictationService.onStateChanged = { [weak self] state in self?.handleDictationStateChanged(state) }
        dictationService.onPartialTranscript = { [weak self] partial in self?.applyDictationPartial(partial) }
        dictationService.onSegmentCommitted = { [weak self] finalSeg in self?.applyDictationCommittedSegment(finalSeg) }
        dictationService.onFinished = { [weak self] in self?.finalizeTranscriptCommitAfterSoftStop() }
        dictationService.onAudioLevel = { [weak self] level in self?.dictationPill.waveform.pushLevel(level) }
        dictationService.onRouteChanged = { [weak self] in
            guard let self else { return }
            self.finalizeTranscriptCommitAfterSoftStop()
            self.showNotice("Audio input device changed — your dictated text was kept.")
        }

        speechSynthesisService.onStateChanged = { [weak self] _ in
            guard let self else { return }
            self.updateVoiceChrome()
        }
    }

    func teardownVoiceDictation() {
        dictationService.dispose()
        speechSynthesisService.dispose()
        dictationPill.dispose()
        micButton.dispose()
        pendingDictationPrivacyURL = nil
    }

    @objc func toggleVoiceDictation() {
        guard !closing else { return }
        if dictationService.state.isListening {
            // Soft finalize preserves trailing spoken words (~450ms flush) before committing
            dictationService.finishAndCommit()
            return
        }
        if dictationService.state.isBusy {
            commitVoiceDictationImmediately()
            return
        }
        // Echo guard: stop any active TTS playback before opening microphone
        if speechSynthesisService.state.isActive {
            speechSynthesisService.stop()
        }
        if centerChessOpen || centerInspectorOpen {
            focusComposer()
        } else {
            window?.makeFirstResponder(composer)
        }
        pendingDictationPrivacyURL = nil
        dictationPrivacyButton.isHidden = true
        transcriptComposer.begin(existingText: composer.string, selectedRange: composer.selectedRange())
        dictationService.start(localeIdentifier: preferredDictationLocale, workspaceName: folder.lastPathComponent)
    }

    /// Instant synchronous commit used when pressing Enter to send, switching conversations, or opening Chess.
    func commitVoiceDictationImmediately() {
        guard dictationService.state.isBusy || transcriptComposer.isActive else { return }
        dictationService.stop()
        finalizeTranscriptCommitAfterSoftStop()
    }

    private func finalizeTranscriptCommitAfterSoftStop() {
        if transcriptComposer.isActive {
            let finalUpdate = transcriptComposer.finishCommit()
            applyComposerDictationUpdate(finalUpdate)
            saveDraft()
        }
        updateVoiceChrome()
        announceDictationAccessibility("Voice dictation finished.")
    }

    @objc func cancelVoiceDictation() {
        guard dictationService.state.isBusy || transcriptComposer.isActive else { return }
        dictationService.stop()
        if transcriptComposer.isActive {
            let restored = transcriptComposer.cancel()
            isApplyingDictationMutation = true
            composer.string = restored.text
            composer.setSelectedRange(restored.selection)
            isApplyingDictationMutation = false
            updateComposerLayout(animated: true)
            saveDraft()
        }
        updateVoiceChrome()
        announceDictationAccessibility("Voice dictation cancelled. Previous draft restored.")
    }

    /// Prevents late speech partial callbacks from overwriting manual keystrokes the user makes while dictating.
    func handleManualComposerEditDuringDictation() {
        guard !isApplyingDictationMutation, transcriptComposer.isActive else { return }
        transcriptComposer.begin(existingText: composer.string, selectedRange: composer.selectedRange())
    }

    @objc func readLatestAssistantReply() {
        if speechSynthesisService.state.isActive {
            speechSynthesisService.stop()
            return
        }
        guard let text = latestAssistantMessageText(), !text.isEmpty else {
            showNotice("There is no assistant response to read aloud yet.")
            return
        }
        // Echo guard: finish dictation cleanly before speaking aloud
        commitVoiceDictationImmediately()
        _ = speechSynthesisService.speak(markdown: text, localeIdentifier: preferredDictationLocale)
    }

    @objc func stopReadAloud() {
        speechSynthesisService.stop()
    }

    func latestAssistantMessageText() -> String? {
        for row in rows.reversed() {
            if !row.activity && row.id != "welcome" && row.title != "You" && !row.title.hasPrefix("Side question") {
                let trimmed = row.text.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty { return trimmed }
            }
        }
        return nil
    }

    @objc func openDictationPrivacySettings() {
        if let url = pendingDictationPrivacyURL { NSWorkspace.shared.open(url) }
    }

    private func handleDictationStateChanged(_ state: SpeechDictationState) {
        updateVoiceChrome()
        switch state {
        case .listening(let elapsed, _):
            if elapsed == 0 { announceDictationAccessibility("Listening for voice dictation.") }
        case .error(let err):
            if transcriptComposer.isActive {
                let finalUpdate = transcriptComposer.finishCommit()
                applyComposerDictationUpdate(finalUpdate)
                saveDraft()
            }
            showNotice(err.userMessage, dictationPrivacyURL: err.privacySettingsURL)
        case .idle, .requestingPermission, .finalizing:
            break
        }
    }

    private func applyDictationPartial(_ partial: String) {
        guard transcriptComposer.isActive else { return }
        applyComposerDictationUpdate(transcriptComposer.applyPartial(partial))
    }

    private func applyDictationCommittedSegment(_ segment: String) {
        guard transcriptComposer.isActive else { return }
        applyComposerDictationUpdate(transcriptComposer.commitCurrentSegment(segment))
        saveDraft()
    }

    private func applyComposerDictationUpdate(_ update: SpeechTranscriptComposer.Update) {
        isApplyingDictationMutation = true
        if composer.string != update.text {
            composer.string = update.text
        }
        let maxLen = (composer.string as NSString).length
        let clampedCursor = max(0, min(update.cursorUTF16, maxLen))
        composer.setSelectedRange(NSRange(location: clampedCursor, length: 0))
        composer.scrollRangeToVisible(NSRange(location: clampedCursor, length: 0))
        isApplyingDictationMutation = false
        updateComposerLayout(animated: true)
        updateStatus()
    }

    func updateVoiceChrome() {
        let dState = dictationService.state
        let sState = speechSynthesisService.state
        let showVoicePill = dState.isBusy || sState.isActive
        dictationPill.update(dictation: dState, synthesis: sState)
        dictationSpacer.isHidden = !showVoicePill
        status.isHidden = showVoicePill

        switch dState {
        case .listening:
            micButton.isEnabled = true
            micButton.image = NSImage(systemSymbolName: "stop.circle.fill", accessibilityDescription: "Finish Voice Dictation")
            micButton.bezelColor = .systemRed
            micButton.toolTip = "Finish dictation and keep text (⇧⌘V · Esc to cancel · Enter to send)"
            micButton.setAccessibilityLabel("Finish voice dictation")
            composerSurface.layer?.borderColor = NSColor.systemRed.withAlphaComponent(0.58).cgColor
            composerSurface.layer?.borderWidth = 1.4
        case .requestingPermission, .finalizing:
            micButton.isEnabled = false
            micButton.image = NSImage(systemSymbolName: "mic.badge.ellipsis", accessibilityDescription: "Voice Dictation Busy")
            micButton.bezelColor = nil
        case .idle, .error:
            micButton.isEnabled = true
            micButton.image = NSImage(systemSymbolName: "mic", accessibilityDescription: "Voice Dictation")
            micButton.bezelColor = nil
            micButton.toolTip = "Dictate prompt with voice (⇧⌘V) · Right-click for language & read-aloud options"
            micButton.setAccessibilityLabel("Start voice dictation")
            composerSurface.layer?.borderColor = NSColor.separatorColor.cgColor
            composerSurface.layer?.borderWidth = 1.0
        }
    }

    private func buildVoiceOptionsMenu() -> NSMenu {
        let menu = NSMenu(title: "Voice & Speech")
        let dictateItem = NSMenuItem(
            title: isVoiceDictationActive ? "Finish Dictation (⇧⌘V)" : "Start Voice Dictation (⇧⌘V)",
            action: #selector(toggleVoiceDictation),
            keyEquivalent: ""
        )
        dictateItem.target = self
        menu.addItem(dictateItem)

        let autoStopItem = NSMenuItem(title: "Auto-Stop After 2.5s Pause", action: #selector(toggleVoiceAutoStop), keyEquivalent: "")
        autoStopItem.target = self
        autoStopItem.state = voiceAutoStopEnabled ? .on : .off
        menu.addItem(autoStopItem)

        let langItem = NSMenuItem(title: "Dictation Language", action: nil, keyEquivalent: "")
        let langSub = NSMenu(title: "Dictation Language")
        let sysItem = NSMenuItem(title: "System Default", action: #selector(selectDictationLocale(_:)), keyEquivalent: "")
        sysItem.target = self; sysItem.representedObject = ""; sysItem.state = (preferredDictationLocale == nil) ? .on : .off
        langSub.addItem(sysItem)
        langSub.addItem(.separator())
        for id in SpeechDictationService.supportedLocaleIdentifiers() {
            let display = Locale.current.localizedString(forIdentifier: id) ?? id
            let item = NSMenuItem(title: "\(display) (\(id))", action: #selector(selectDictationLocale(_:)), keyEquivalent: "")
            item.target = self; item.representedObject = id; item.state = (preferredDictationLocale == id) ? .on : .off
            langSub.addItem(item)
        }
        langItem.submenu = langSub
        menu.addItem(langItem)

        menu.addItem(.separator())
        let readItem = NSMenuItem(
            title: isSpeechSynthesisActive ? "Stop Reading Aloud (⌥⌘S)" : "Read Latest Reply Aloud (⌥⌘S)",
            action: #selector(readLatestAssistantReply),
            keyEquivalent: ""
        )
        readItem.target = self
        menu.addItem(readItem)

        let speedItem = NSMenuItem(title: "Read-Aloud Speed", action: nil, keyEquivalent: "")
        let speedSub = NSMenu(title: "Read-Aloud Speed")
        for (label, mult) in [("0.85× Relaxed", Float(0.85)), ("1.0× Natural", Float(1.0)), ("1.25× Brisk", Float(1.25)), ("1.5× Fast", Float(1.5))] {
            let item = NSMenuItem(title: label, action: #selector(selectReadAloudRate(_:)), keyEquivalent: "")
            item.target = self; item.representedObject = NSNumber(value: mult)
            item.state = abs(voiceReadAloudRate - mult) < 0.05 ? .on : .off
            speedSub.addItem(item)
        }
        speedItem.submenu = speedSub
        menu.addItem(speedItem)
        return menu
    }

    @objc private func toggleVoiceAutoStop() {
        voiceAutoStopEnabled.toggle()
        showNotice(voiceAutoStopEnabled ? "Hands-free auto-stop enabled (commits after 2.5s pause)." : "Manual voice dictation stop enabled.")
    }

    @objc private func selectDictationLocale(_ sender: NSMenuItem) {
        let id = sender.representedObject as? String ?? ""
        preferredDictationLocale = id.isEmpty ? nil : id
        let label = id.isEmpty ? "System Default" : (Locale.current.localizedString(forIdentifier: id) ?? id)
        showNotice("Dictation language set to \(label).")
    }

    @objc private func selectReadAloudRate(_ sender: NSMenuItem) {
        guard let rate = (sender.representedObject as? NSNumber)?.floatValue else { return }
        voiceReadAloudRate = rate
        showNotice("Read-aloud speed set to \(String(format: "%.2g×", rate)).")
    }

    private func announceDictationAccessibility(_ message: String) {
        guard window?.isKeyWindow == true else { return }
        NSAccessibility.post(
            element: composer,
            notification: .announcementRequested,
            userInfo: [.announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue]
        )
    }
}
