// [LAYER: UI]
import AppKit
import Foundation

/// Dynamic Island / Screen Sharing / 1Password-inspired floating Control & Reassurance Banner.
/// - Strictly screen-clamped: every text field has low horizontal compression resistance and explicit
///   truncation or bounded word wrapping so long prompts can NEVER push the panel past screen bounds.
/// - Always purpose-clear: even in compressed standby mode, shows a crisp semantic role badge
///   (`AGENT OVERLAY`, `AGENT DRIVING`, `PAUSED · INPUT`, `YOU HAVE CONTROL`), live action headline,
///   a plain-English purpose/status second line, and explicit one-click `Take Over` / `Resume` / `Hide ×` controls.
final class OverlayPillView: NSView, NSTextFieldDelegate {
    var onToggleExpand: (() -> Void)?
    var onToggleMic: (() -> Void)?
    var onTogglePause: (() -> Void)?
    var onCycleFocusMode: (() -> Void)?
    var onEmergencyStop: (() -> Void)?
    var onHideOverlay: (() -> Void)?
    var onApprovePending: (() -> Void)?
    var onDenyPending: (() -> Void)?
    var onSubmitFieldPrompt: ((String, String) -> Void)?
    var onSkipFieldPrompt: ((String) -> Void)?
    var onExtendFieldPrompt: ((String) -> Void)?
    var onFieldPromptTyping: ((String) -> Void)?

    private let statusDot = NSView()
    private let waveformView = MiniWaveformView()
    private let roleBadgeLabel = NSTextField(labelWithString: " AGENT OVERLAY ")
    private let headlineLabel = NSTextField(labelWithString: "Ready · Idle")
    private let stepChipLabel = NSTextField(labelWithString: "")
    private let modeBadgeLabel = NSTextField(labelWithString: "")
    private let takeOverPillButton = NSButton(title: "Take Over", target: nil, action: nil)
    private let resumePillButton = NSButton(title: "Resume", target: nil, action: nil)
    private let focusModeButton = NSButton()
    private let micButton = NSButton()
    private let pauseButton = NSButton()
    private let stopButton = NSButton()
    private let expandButton = NSButton()
    private let hideButton = NSButton()

    private let reassuranceStrip = NSStackView()
    private let reassuranceIcon = NSImageView()
    private let reassuranceLabel = NSTextField(labelWithString: "")

    private let approvalStrip = NSStackView()
    private let approvalLabel = NSTextField(labelWithString: "")
    private let allowButton = NSButton(title: "Allow", target: nil, action: nil)
    private let denyButton = NSButton(title: "Deny", target: nil, action: nil)

    private let fieldPromptContainer = NSStackView()
    private let fieldPromptTitle = NSTextField(labelWithString: "")
    private let fieldPromptTimerLabel = NSTextField(labelWithString: "")
    private let fieldPromptExtendButton = NSButton(title: "+2m", target: nil, action: nil)
    private let fieldPromptQuestionLabel = NSTextField(wrappingLabelWithString: "")
    private let fieldPromptStorageNote = NSTextField(labelWithString: "")
    private let fieldPromptPlainInput = NSTextField()
    private let fieldPromptSecureInput = NSSecureTextField()
    private let fieldPromptSaveButton = NSButton(title: "Save & Fill", target: nil, action: nil)
    private let fieldPromptSkipButton = NSButton(title: "Skip", target: nil, action: nil)
    private var activeFieldPromptId: String? = nil
    private var activeFieldPromptMasked: Bool = false
    private var lastTypingSignalAt: Date = .distantPast

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) not supported") }

    override func layout() {
        super.layout()
        let wrapWidth = max(220, bounds.width - 28)
        if abs(fieldPromptQuestionLabel.preferredMaxLayoutWidth - wrapWidth) > 1 {
            fieldPromptQuestionLabel.preferredMaxLayoutWidth = wrapWidth
        }
    }

    private func buildLayout() {
        wantsLayer = true

        statusDot.wantsLayer = true
        statusDot.layer?.cornerRadius = 4.5
        statusDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            statusDot.widthAnchor.constraint(equalToConstant: 9),
            statusDot.heightAnchor.constraint(equalToConstant: 9)
        ])

        waveformView.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            waveformView.widthAnchor.constraint(equalToConstant: 24),
            waveformView.heightAnchor.constraint(equalToConstant: 16)
        ])
        waveformView.isHidden = true

        roleBadgeLabel.font = NSFont.systemFont(ofSize: 9.5, weight: .bold)
        roleBadgeLabel.textColor = .secondaryLabelColor
        roleBadgeLabel.wantsLayer = true
        roleBadgeLabel.layer?.cornerRadius = 5
        roleBadgeLabel.layer?.backgroundColor = NSColor.labelColor.withAlphaComponent(0.08).cgColor
        roleBadgeLabel.maximumNumberOfLines = 1
        roleBadgeLabel.usesSingleLineMode = true
        roleBadgeLabel.lineBreakMode = .byTruncatingTail
        roleBadgeLabel.setContentCompressionResistancePriority(.defaultHigh, for: .horizontal)
        roleBadgeLabel.setContentHuggingPriority(.required, for: .horizontal)

        headlineLabel.font = NSFont.systemFont(ofSize: 12.5, weight: .semibold)
        headlineLabel.textColor = .labelColor
        headlineLabel.maximumNumberOfLines = 1
        headlineLabel.usesSingleLineMode = true
        headlineLabel.lineBreakMode = .byTruncatingTail
        headlineLabel.cell?.truncatesLastVisibleLine = true
        headlineLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        headlineLabel.setContentHuggingPriority(.defaultLow, for: .horizontal)

        stepChipLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .medium)
        stepChipLabel.textColor = .controlAccentColor
        stepChipLabel.wantsLayer = true
        stepChipLabel.layer?.cornerRadius = 5
        stepChipLabel.layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.14).cgColor
        stepChipLabel.maximumNumberOfLines = 1
        stepChipLabel.usesSingleLineMode = true
        stepChipLabel.lineBreakMode = .byTruncatingTail
        stepChipLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        stepChipLabel.isHidden = true

        modeBadgeLabel.font = NSFont.systemFont(ofSize: 10, weight: .semibold)
        modeBadgeLabel.textColor = .secondaryLabelColor
        modeBadgeLabel.wantsLayer = true
        modeBadgeLabel.layer?.cornerRadius = 5
        modeBadgeLabel.layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.14).cgColor
        modeBadgeLabel.maximumNumberOfLines = 1
        modeBadgeLabel.usesSingleLineMode = true
        modeBadgeLabel.lineBreakMode = .byTruncatingTail
        modeBadgeLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        modeBadgeLabel.isHidden = true

        configureIconButton(focusModeButton, symbol: "viewfinder", tip: "Cycle Focus Screen (Edge Glow · Spotlight · Minimal)", action: #selector(handleFocusMode))
        configureIconButton(micButton, symbol: "mic.fill", tip: "Toggle Voice (⌥V)", action: #selector(handleMic))
        configureIconButton(pauseButton, symbol: "pause.fill", tip: "Pause / Take Over", action: #selector(handlePause))
        configureIconButton(stopButton, symbol: "stop.fill", tip: "Emergency Stop (⌃⌥Esc)", action: #selector(handleStop))
        configureIconButton(expandButton, symbol: "chevron.down", tip: "Open Agent Controls HUD (⌥Space)", action: #selector(handleExpand))
        configureIconButton(hideButton, symbol: "xmark", tip: "Hide Overlay Banner (auto-reappears when an agent acts or via ⌥Space)", action: #selector(handleHide))

        takeOverPillButton.bezelStyle = .rounded
        takeOverPillButton.controlSize = .mini
        takeOverPillButton.image = NSImage(systemSymbolName: "hand.raised.fill", accessibilityDescription: "Take Over")
        takeOverPillButton.imagePosition = .imageLeading
        takeOverPillButton.contentTintColor = .systemOrange
        takeOverPillButton.toolTip = "Pause agent and reclaim control immediately (Esc×2)"
        takeOverPillButton.target = self
        takeOverPillButton.action = #selector(handlePause)
        takeOverPillButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        takeOverPillButton.isHidden = true

        resumePillButton.bezelStyle = .rounded
        resumePillButton.controlSize = .mini
        resumePillButton.image = NSImage(systemSymbolName: "play.fill", accessibilityDescription: "Resume")
        resumePillButton.imagePosition = .imageLeading
        resumePillButton.contentTintColor = .systemIndigo
        resumePillButton.target = self
        resumePillButton.action = #selector(handlePause)
        resumePillButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        resumePillButton.isHidden = true

        stopButton.contentTintColor = .systemRed
        stopButton.isHidden = true

        let topRow = NSStackView(views: [
            statusDot, waveformView, roleBadgeLabel, headlineLabel, stepChipLabel, modeBadgeLabel,
            takeOverPillButton, resumePillButton, focusModeButton, micButton, pauseButton, stopButton, expandButton, hideButton
        ])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.spacing = 6
        topRow.edgeInsets = NSEdgeInsets(top: 7, left: 12, bottom: 4, right: 10)
        topRow.setHuggingPriority(.defaultLow, for: .horizontal)

        reassuranceIcon.image = NSImage(systemSymbolName: "cursorarrow.motionlines", accessibilityDescription: "Live Agent Status")
        reassuranceIcon.contentTintColor = .secondaryLabelColor
        reassuranceIcon.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            reassuranceIcon.widthAnchor.constraint(equalToConstant: 12),
            reassuranceIcon.heightAnchor.constraint(equalToConstant: 12)
        ])
        reassuranceLabel.font = NSFont.systemFont(ofSize: 11, weight: .regular)
        reassuranceLabel.textColor = .secondaryLabelColor
        reassuranceLabel.maximumNumberOfLines = 1
        reassuranceLabel.usesSingleLineMode = true
        reassuranceLabel.lineBreakMode = .byTruncatingTail
        reassuranceLabel.cell?.truncatesLastVisibleLine = true
        reassuranceLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        reassuranceLabel.setContentHuggingPriority(.defaultLow, for: .horizontal)

        reassuranceStrip.setViews([reassuranceIcon, reassuranceLabel], in: .leading)
        reassuranceStrip.orientation = .horizontal
        reassuranceStrip.alignment = .centerY
        reassuranceStrip.spacing = 6
        reassuranceStrip.edgeInsets = NSEdgeInsets(top: 0, left: 13, bottom: 7, right: 12)

        approvalLabel.font = NSFont.systemFont(ofSize: 11.5, weight: .regular)
        approvalLabel.textColor = .secondaryLabelColor
        approvalLabel.maximumNumberOfLines = 2
        approvalLabel.lineBreakMode = .byTruncatingTail
        approvalLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        allowButton.bezelStyle = .rounded
        allowButton.controlSize = .small
        allowButton.target = self
        allowButton.action = #selector(handleAllow)
        denyButton.bezelStyle = .rounded
        denyButton.controlSize = .small
        denyButton.target = self
        denyButton.action = #selector(handleDeny)

        approvalStrip.setViews([approvalLabel, allowButton, denyButton], in: .leading)
        approvalStrip.orientation = .horizontal
        approvalStrip.alignment = .centerY
        approvalStrip.spacing = 6
        approvalStrip.edgeInsets = NSEdgeInsets(top: 0, left: 12, bottom: 7, right: 10)
        approvalStrip.isHidden = true

        // 1Password / Raycast-style Bounded Multi-Line Missing-Field Prompt
        fieldPromptTitle.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        fieldPromptTitle.textColor = .labelColor
        fieldPromptTitle.maximumNumberOfLines = 1
        fieldPromptTitle.usesSingleLineMode = true
        fieldPromptTitle.lineBreakMode = .byTruncatingTail
        fieldPromptTitle.cell?.truncatesLastVisibleLine = true
        fieldPromptTitle.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        fieldPromptTitle.setContentHuggingPriority(.defaultLow, for: .horizontal)

        fieldPromptTimerLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .semibold)
        fieldPromptTimerLabel.textColor = .systemOrange
        fieldPromptTimerLabel.wantsLayer = true
        fieldPromptTimerLabel.layer?.cornerRadius = 5
        fieldPromptTimerLabel.layer?.backgroundColor = NSColor.systemOrange.withAlphaComponent(0.16).cgColor
        fieldPromptTimerLabel.maximumNumberOfLines = 1
        fieldPromptTimerLabel.usesSingleLineMode = true
        fieldPromptTimerLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        fieldPromptTimerLabel.setContentHuggingPriority(.required, for: .horizontal)

        fieldPromptExtendButton.bezelStyle = .rounded
        fieldPromptExtendButton.controlSize = .mini
        fieldPromptExtendButton.toolTip = "Add 2 more minutes while you review or type"
        fieldPromptExtendButton.target = self
        fieldPromptExtendButton.action = #selector(handleFieldPromptExtend)
        fieldPromptExtendButton.setContentCompressionResistancePriority(.required, for: .horizontal)

        let fpHeaderRow = NSStackView(views: [fieldPromptTitle, fieldPromptTimerLabel, fieldPromptExtendButton])
        fpHeaderRow.orientation = .horizontal
        fpHeaderRow.alignment = .centerY
        fpHeaderRow.spacing = 6

        fieldPromptQuestionLabel.font = NSFont.systemFont(ofSize: 11.5, weight: .regular)
        fieldPromptQuestionLabel.textColor = .labelColor.withAlphaComponent(0.92)
        fieldPromptQuestionLabel.usesSingleLineMode = false
        fieldPromptQuestionLabel.maximumNumberOfLines = 5
        fieldPromptQuestionLabel.lineBreakMode = .byWordWrapping
        fieldPromptQuestionLabel.cell?.truncatesLastVisibleLine = true
        fieldPromptQuestionLabel.preferredMaxLayoutWidth = 480
        fieldPromptQuestionLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        fieldPromptQuestionLabel.setContentHuggingPriority(.defaultLow, for: .horizontal)

        fieldPromptStorageNote.font = NSFont.systemFont(ofSize: 10.5, weight: .medium)
        fieldPromptStorageNote.textColor = .secondaryLabelColor
        fieldPromptStorageNote.maximumNumberOfLines = 1
        fieldPromptStorageNote.usesSingleLineMode = true
        fieldPromptStorageNote.lineBreakMode = .byTruncatingTail
        fieldPromptStorageNote.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        fieldPromptPlainInput.font = NSFont.systemFont(ofSize: 12)
        fieldPromptPlainInput.bezelStyle = .roundedBezel
        fieldPromptPlainInput.usesSingleLineMode = true
        fieldPromptPlainInput.lineBreakMode = .byTruncatingHead
        fieldPromptPlainInput.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        fieldPromptPlainInput.setContentHuggingPriority(.defaultLow, for: .horizontal)
        fieldPromptPlainInput.delegate = self
        fieldPromptPlainInput.target = self
        fieldPromptPlainInput.action = #selector(handleFieldPromptSave)

        fieldPromptSecureInput.font = NSFont.systemFont(ofSize: 12)
        fieldPromptSecureInput.bezelStyle = .roundedBezel
        fieldPromptSecureInput.usesSingleLineMode = true
        fieldPromptSecureInput.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        fieldPromptSecureInput.setContentHuggingPriority(.defaultLow, for: .horizontal)
        fieldPromptSecureInput.delegate = self
        fieldPromptSecureInput.target = self
        fieldPromptSecureInput.action = #selector(handleFieldPromptSave)
        fieldPromptSecureInput.isHidden = true

        fieldPromptSaveButton.bezelStyle = .rounded
        fieldPromptSaveButton.controlSize = .small
        fieldPromptSaveButton.keyEquivalent = "\r"
        fieldPromptSaveButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        fieldPromptSaveButton.target = self
        fieldPromptSaveButton.action = #selector(handleFieldPromptSave)

        fieldPromptSkipButton.bezelStyle = .rounded
        fieldPromptSkipButton.controlSize = .small
        fieldPromptSkipButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        fieldPromptSkipButton.target = self
        fieldPromptSkipButton.action = #selector(handleFieldPromptSkip)

        let fpInputRow = NSStackView(views: [fieldPromptPlainInput, fieldPromptSecureInput, fieldPromptSaveButton, fieldPromptSkipButton])
        fpInputRow.orientation = .horizontal
        fpInputRow.alignment = .centerY
        fpInputRow.spacing = 6

        fieldPromptContainer.setViews([fpHeaderRow, fieldPromptQuestionLabel, fieldPromptStorageNote, fpInputRow], in: .top)
        fieldPromptContainer.orientation = .vertical
        fieldPromptContainer.alignment = .leading
        fieldPromptContainer.spacing = 5
        fieldPromptContainer.edgeInsets = NSEdgeInsets(top: 2, left: 12, bottom: 10, right: 12)
        fieldPromptContainer.isHidden = true

        let root = NSStackView(views: [topRow, reassuranceStrip, fieldPromptContainer, approvalStrip])
        root.orientation = .vertical
        root.alignment = .leading
        root.spacing = 1
        root.translatesAutoresizingMaskIntoConstraints = false
        addSubview(root)
        NSLayoutConstraint.activate([
            root.leadingAnchor.constraint(equalTo: leadingAnchor),
            root.trailingAnchor.constraint(equalTo: trailingAnchor),
            root.topAnchor.constraint(equalTo: topAnchor),
            root.bottomAnchor.constraint(equalTo: bottomAnchor),
            topRow.widthAnchor.constraint(equalTo: root.widthAnchor),
            reassuranceStrip.widthAnchor.constraint(equalTo: root.widthAnchor),
            fieldPromptContainer.widthAnchor.constraint(equalTo: root.widthAnchor),
            fpHeaderRow.widthAnchor.constraint(equalTo: fieldPromptContainer.widthAnchor, constant: -24),
            fieldPromptQuestionLabel.widthAnchor.constraint(equalTo: fieldPromptContainer.widthAnchor, constant: -24),
            fieldPromptStorageNote.widthAnchor.constraint(equalTo: fieldPromptContainer.widthAnchor, constant: -24),
            fpInputRow.widthAnchor.constraint(equalTo: fieldPromptContainer.widthAnchor, constant: -24),
            approvalStrip.widthAnchor.constraint(equalTo: root.widthAnchor)
        ])

        let click = NSClickGestureRecognizer(target: self, action: #selector(handleHeadlineClick))
        headlineLabel.addGestureRecognizer(click)

        let doubleClick = NSClickGestureRecognizer(target: self, action: #selector(handleExpand))
        doubleClick.numberOfClicksRequired = 2
        addGestureRecognizer(doubleClick)
    }

    private func configureIconButton(_ btn: NSButton, symbol: String, tip: String, action: Selector) {
        btn.isBordered = false
        btn.image = NSImage(systemSymbolName: symbol, accessibilityDescription: tip)
        btn.imagePosition = .imageOnly
        btn.toolTip = tip
        btn.setAccessibilityTitle(tip)
        btn.setAccessibilityLabel(tip)
        btn.setContentCompressionResistancePriority(.required, for: .horizontal)
        btn.target = self
        btn.action = action
        btn.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            btn.widthAnchor.constraint(equalToConstant: 22),
            btn.heightAnchor.constraint(equalToConstant: 22)
        ])
    }

    func apply(state: OverlayStateStore) {
        let awaitingInput = state.isAwaitingUserFieldInput
        let controlling = state.isAnyAgentControlling

        roleBadgeLabel.stringValue = " \(state.pillRoleBadgeText) "
        let roleTint: NSColor
        if state.humanOverrideActive {
            roleTint = .systemIndigo
        } else if awaitingInput || state.pendingApproval != nil || state.isFocusTrapped {
            roleTint = .systemOrange
        } else if let alert = state.effectiveDisplayAlert, !controlling {
            switch alert.severity {
            case .error: roleTint = .systemRed
            case .warning: roleTint = .systemOrange
            case .starting: roleTint = .controlAccentColor
            }
        } else if controlling {
            roleTint = .controlAccentColor
        } else if state.externalPresence?.active == false {
            roleTint = .systemGreen
        } else {
            roleTint = .secondaryLabelColor
        }
        roleBadgeLabel.textColor = roleTint
        roleBadgeLabel.layer?.backgroundColor = roleTint.withAlphaComponent(0.15).cgColor

        headlineLabel.stringValue = state.pillHeadline

        if let chip = state.activeStepBadgeText, !awaitingInput {
            stepChipLabel.stringValue = " \(chip) "
            stepChipLabel.isHidden = false
        } else {
            stepChipLabel.isHidden = true
        }

        switch state.controlMode {
        case .act:
            modeBadgeLabel.isHidden = true
        case .guide:
            modeBadgeLabel.stringValue = " Guide "
            modeBadgeLabel.textColor = .systemTeal
            modeBadgeLabel.layer?.backgroundColor = NSColor.systemTeal.withAlphaComponent(0.16).cgColor
            modeBadgeLabel.isHidden = awaitingInput
        case .confirm:
            modeBadgeLabel.stringValue = " Confirm "
            modeBadgeLabel.textColor = .systemOrange
            modeBadgeLabel.layer?.backgroundColor = NSColor.systemOrange.withAlphaComponent(0.16).cgColor
            modeBadgeLabel.isHidden = awaitingInput
        }

        let listening = state.voiceState.isListening
        waveformView.isHidden = !listening
        statusDot.isHidden = listening
        if listening {
            waveformView.level = state.audioLevel
            micButton.contentTintColor = .systemGreen
        } else {
            micButton.contentTintColor = state.handsFreeEnabled ? .controlAccentColor : .secondaryLabelColor
        }

        let dotColor: NSColor
        if state.isRecordingScreen {
            dotColor = .systemRed
        } else if state.humanOverrideActive {
            dotColor = .systemIndigo
        } else if awaitingInput || state.pendingApproval != nil {
            dotColor = .systemOrange
        } else if let alert = state.effectiveDisplayAlert, !controlling {
            switch alert.severity {
            case .error: dotColor = .systemRed
            case .warning: dotColor = .systemOrange
            case .starting: dotColor = .controlAccentColor
            }
        } else if controlling {
            dotColor = .controlAccentColor
        } else if state.isRuntimeConnected {
            dotColor = .systemGreen
        } else {
            dotColor = .tertiaryLabelColor
        }
        statusDot.layer?.backgroundColor = dotColor.cgColor

        focusModeButton.image = NSImage(
            systemSymbolName: state.focusScreenMode.symbolName,
            accessibilityDescription: "Focus Screen: \(state.focusScreenMode.title)"
        )
        focusModeButton.contentTintColor = controlling ? .controlAccentColor : .secondaryLabelColor
        focusModeButton.toolTip = "Focus Screen: \(state.focusScreenMode.title) (click to cycle)"
        focusModeButton.isHidden = !controlling || awaitingInput

        takeOverPillButton.isHidden = !controlling || awaitingInput
        resumePillButton.isHidden = !state.humanOverrideActive
        pauseButton.isHidden = true
        stopButton.isHidden = !controlling
        micButton.isHidden = controlling || awaitingInput || state.pendingApproval != nil
        hideButton.isHidden = controlling || awaitingInput || state.pendingApproval != nil

        reassuranceStrip.isHidden = !state.shouldShowReassuranceStrip
        reassuranceLabel.stringValue = state.reassuranceSecondaryLine
        let sym: String
        if state.humanOverrideActive {
            sym = "hand.raised.fill"
            reassuranceIcon.contentTintColor = .systemIndigo
        } else if awaitingInput || state.pendingApproval != nil {
            sym = "questionmark.circle.fill"
            reassuranceIcon.contentTintColor = .systemOrange
        } else if state.externalPresence?.active == false {
            sym = "checkmark.circle.fill"
            reassuranceIcon.contentTintColor = .systemGreen
        } else if controlling {
            sym = "cursorarrow.motionlines"
            reassuranceIcon.contentTintColor = .controlAccentColor
        } else if let alert = state.effectiveDisplayAlert {
            switch alert.severity {
            case .error:
                sym = "exclamationmark.triangle.fill"
                reassuranceIcon.contentTintColor = .systemRed
            case .warning:
                sym = "exclamationmark.circle.fill"
                reassuranceIcon.contentTintColor = .systemOrange
            case .starting:
                sym = "hourglass"
                reassuranceIcon.contentTintColor = .controlAccentColor
            }
        } else {
            sym = "sparkles"
            reassuranceIcon.contentTintColor = .secondaryLabelColor
        }
        reassuranceIcon.image = NSImage(systemSymbolName: sym, accessibilityDescription: "Overlay status")

        toolTip = "Agent Overlay · Focus: \(state.focusScreenMode.title) · ⌥Space Open Controls · ⌥V Voice · Esc×2 Take Over"

        if let pending = state.pendingApproval {
            approvalLabel.stringValue = pending.reason
            approvalStrip.isHidden = false
        } else {
            approvalStrip.isHidden = true
        }

        if let fp = state.pendingFieldPrompt {
            let isNewPrompt = activeFieldPromptId != fp.requestId
            activeFieldPromptId = fp.requestId
            activeFieldPromptMasked = fp.isMaskedSecret
            let site = fp.domain.isEmpty ? fp.targetApp : fp.domain
            fieldPromptTitle.stringValue = "\(site) needs: \(fp.label)"
            let qText = fp.question.trimmingCharacters(in: .whitespacesAndNewlines)
            fieldPromptQuestionLabel.stringValue = qText.isEmpty ? "Please provide \(fp.label) so the agent can continue." : qText
            fieldPromptStorageNote.stringValue = fp.storageNote

            if let rem = fp.remainingSeconds() {
                let mins = rem / 60
                let secs = rem % 60
                let recentTyping = Date().timeIntervalSince(lastTypingSignalAt) < 4.0
                fieldPromptTimerLabel.stringValue = recentTyping
                    ? String(format: " Typing · %d:%02d ", mins, secs)
                    : String(format: " %d:%02d ", mins, secs)
                fieldPromptTimerLabel.isHidden = false
                fieldPromptExtendButton.isHidden = false
            } else {
                fieldPromptTimerLabel.stringValue = " Paused "
                fieldPromptTimerLabel.isHidden = false
                fieldPromptExtendButton.isHidden = true
            }

            fieldPromptPlainInput.isHidden = fp.isMaskedSecret
            fieldPromptSecureInput.isHidden = !fp.isMaskedSecret
            if isNewPrompt {
                lastTypingSignalAt = .distantPast
                fieldPromptPlainInput.stringValue = ""
                fieldPromptSecureInput.stringValue = ""
                fieldPromptPlainInput.placeholderString = "Type answer and press Return…"
                fieldPromptSecureInput.placeholderString = "Enter \(fp.label) (encrypted)…"
            }
            fieldPromptContainer.isHidden = false
        } else {
            activeFieldPromptId = nil
            fieldPromptPlainInput.stringValue = ""
            fieldPromptSecureInput.stringValue = ""
            fieldPromptContainer.isHidden = true
        }
    }

    func focusFieldPromptInput() {
        let targetField: NSTextField = activeFieldPromptMasked ? fieldPromptSecureInput : fieldPromptPlainInput
        window?.makeFirstResponder(targetField)
    }

    func cancelActiveFieldPrompt() {
        handleFieldPromptSkip()
    }

    func controlTextDidChange(_ obj: Notification) {
        guard let reqId = activeFieldPromptId else { return }
        let now = Date()
        if now.timeIntervalSince(lastTypingSignalAt) >= 2.0 {
            lastTypingSignalAt = now
            onFieldPromptTyping?(reqId)
        }
    }

    @objc private func handleFieldPromptSave() {
        guard let reqId = activeFieldPromptId else { return }
        let raw = activeFieldPromptMasked ? fieldPromptSecureInput.stringValue : fieldPromptPlainInput.stringValue
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        fieldPromptPlainInput.stringValue = ""
        fieldPromptSecureInput.stringValue = ""
        onSubmitFieldPrompt?(reqId, trimmed)
    }

    @objc private func handleFieldPromptSkip() {
        guard let reqId = activeFieldPromptId else { return }
        fieldPromptPlainInput.stringValue = ""
        fieldPromptSecureInput.stringValue = ""
        onSkipFieldPrompt?(reqId)
    }

    @objc private func handleFieldPromptExtend() {
        guard let reqId = activeFieldPromptId else { return }
        lastTypingSignalAt = Date()
        onExtendFieldPrompt?(reqId)
    }

    @objc private func handleHeadlineClick() { onToggleExpand?() }
    @objc private func handleExpand() { onToggleExpand?() }
    @objc private func handleHide() { onHideOverlay?() }
    @objc private func handleFocusMode() { onCycleFocusMode?() }
    @objc private func handleMic() { onToggleMic?() }
    @objc private func handlePause() { onTogglePause?() }
    @objc private func handleStop() { onEmergencyStop?() }
    @objc private func handleAllow() { onApprovePending?() }
    @objc private func handleDeny() { onDenyPending?() }
}

private final class MiniWaveformView: NSView {
    var level: Float = 0 { didSet { needsDisplay = true } }

    override func draw(_ dirtyRect: NSRect) {
        let bars = 5
        let barW: CGFloat = 2.5
        let gap: CGFloat = 2.0
        let weights: [CGFloat] = [0.45, 0.8, 1.0, 0.75, 0.5]
        let clamped = CGFloat(max(0.12, min(1.0, level)))
        NSColor.systemGreen.setFill()
        for i in 0..<bars {
            let h = max(3.0, bounds.height * clamped * weights[i])
            let x = CGFloat(i) * (barW + gap) + 1
            let y = (bounds.height - h) / 2
            NSBezierPath(roundedRect: NSRect(x: x, y: y, width: barW, height: h), xRadius: 1.2, yRadius: 1.2).fill()
        }
    }
}
