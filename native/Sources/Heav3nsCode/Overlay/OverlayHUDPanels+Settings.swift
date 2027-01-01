// [LAYER: UI]
import AppKit
import Foundation

/// Settings tab for `OverlayHUDContentView` with Show-Don't-Tell credential readiness indicators
/// and scoped two-step Provider → Model selection (eliminating flat 250+ item dropdowns).
extension OverlayHUDContentView {
    func buildSettingsTab() {
        // Card 1: Subscription Auth (ChatGPT Codex OAuth + Claude Auth)
        let authCard = NSView()
        authCard.wantsLayer = true
        authCard.layer?.cornerRadius = 10
        authCard.layer?.backgroundColor = NSColor.controlBackgroundColor.withAlphaComponent(0.35).cgColor
        authCard.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.45).cgColor
        authCard.layer?.borderWidth = 1

        let authTitle = NSTextField(labelWithString: "Account Sign-In (Codex, xAI Grok & Claude)")
        authTitle.font = NSFont.systemFont(ofSize: 12.5, weight: .semibold)
        activeAuthRouteLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .semibold)
        activeAuthRouteLabel.textColor = .controlAccentColor
        activeAuthRouteLabel.lineBreakMode = .byTruncatingTail
        activeAuthIsolationLabel.font = NSFont.systemFont(ofSize: 10.5)
        activeAuthIsolationLabel.textColor = .secondaryLabelColor
        activeAuthIsolationLabel.isHidden = true

        codexStatusDot.wantsLayer = true
        codexStatusDot.layer?.cornerRadius = 4
        codexStatusDot.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
        codexStatusDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            codexStatusDot.widthAnchor.constraint(equalToConstant: 8),
            codexStatusDot.heightAnchor.constraint(equalToConstant: 8)
        ])
        let codexHeading = NSTextField(labelWithString: "ChatGPT Codex")
        codexHeading.font = NSFont.systemFont(ofSize: 11.5, weight: .semibold)
        codexStatusLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        codexStatusLabel.textColor = .secondaryLabelColor
        codexStatusLabel.lineBreakMode = .byTruncatingTail
        let cxSpacer = NSView(); cxSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let codexHeaderRow = NSStackView(views: [codexStatusDot, codexHeading, cxSpacer, codexStatusLabel])
        codexHeaderRow.orientation = .horizontal; codexHeaderRow.alignment = .centerY; codexHeaderRow.spacing = 6

        codexAccountPopup.controlSize = .small
        codexAccountPopup.target = self; codexAccountPopup.action = #selector(handleCodexAccountChanged)
        codexAccountPopup.isHidden = true

        codexSignInButton.bezelStyle = .rounded; codexSignInButton.controlSize = .small
        codexSignInButton.contentTintColor = .controlAccentColor
        codexSignInButton.target = self; codexSignInButton.action = #selector(handleCodexSignIn)
        codexUseButton.bezelStyle = .rounded; codexUseButton.controlSize = .small
        codexUseButton.target = self; codexUseButton.action = #selector(handleCodexActivate)
        codexUseButton.isHidden = true
        codexSignOutButton.bezelStyle = .rounded; codexSignOutButton.controlSize = .small
        codexSignOutButton.target = self; codexSignOutButton.action = #selector(handleCodexSignOut)
        codexSignOutButton.isHidden = true
        let codexBtnRow = NSStackView(views: [codexSignInButton, codexUseButton, codexSignOutButton, codexAccountPopup])
        codexBtnRow.orientation = .horizontal; codexBtnRow.alignment = .centerY; codexBtnRow.spacing = 6

        codexAutoSwitchCheck.controlSize = .small
        codexAutoSwitchCheck.target = self; codexAutoSwitchCheck.action = #selector(handleCodexAutoSwitch)
        codexAutoSwitchCheck.isHidden = true

        codexFeedbackLabel.font = NSFont.systemFont(ofSize: 10.5)
        codexFeedbackLabel.textColor = .secondaryLabelColor
        codexFeedbackLabel.isHidden = true

        let xaiSep = NSBox(); xaiSep.boxType = .separator
        let xaiRows = xaiAuthSection.buildRows()

        let authSep = NSBox(); authSep.boxType = .separator

        claudeStatusDot.wantsLayer = true
        claudeStatusDot.layer?.cornerRadius = 4
        claudeStatusDot.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
        claudeStatusDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            claudeStatusDot.widthAnchor.constraint(equalToConstant: 8),
            claudeStatusDot.heightAnchor.constraint(equalToConstant: 8)
        ])
        let claudeHeading = NSTextField(labelWithString: "Claude Auth")
        claudeHeading.font = NSFont.systemFont(ofSize: 11.5, weight: .semibold)
        claudeStatusLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        claudeStatusLabel.textColor = .secondaryLabelColor
        claudeStatusLabel.lineBreakMode = .byTruncatingMiddle
        let clSpacer = NSView(); clSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let claudeHeaderRow = NSStackView(views: [claudeStatusDot, claudeHeading, clSpacer, claudeStatusLabel])
        claudeHeaderRow.orientation = .horizontal; claudeHeaderRow.alignment = .centerY; claudeHeaderRow.spacing = 6

        let claudeImportBtn = NSButton(title: "Import Claude Code", target: self, action: #selector(handleClaudeImportCli))
        claudeImportBtn.bezelStyle = .rounded; claudeImportBtn.controlSize = .small
        let claudePasteBtn = NSButton(title: "Paste Setup-Token", target: self, action: #selector(handleClaudePasteToken))
        claudePasteBtn.bezelStyle = .rounded; claudePasteBtn.controlSize = .small
        claudeUseButton.bezelStyle = .rounded; claudeUseButton.controlSize = .small
        claudeUseButton.target = self; claudeUseButton.action = #selector(handleClaudeActivate)
        claudeUseButton.isHidden = true
        let claudeBtnRow = NSStackView(views: [claudeImportBtn, claudePasteBtn, claudeUseButton])
        claudeBtnRow.orientation = .horizontal; claudeBtnRow.alignment = .centerY; claudeBtnRow.spacing = 6

        claudeFeedbackLabel.font = NSFont.systemFont(ofSize: 10.5)
        claudeFeedbackLabel.textColor = .secondaryLabelColor
        claudeFeedbackLabel.isHidden = true

        let authStack = NSStackView(views: [
            authTitle, activeAuthRouteLabel, activeAuthIsolationLabel,
            codexHeaderRow, codexBtnRow, codexAutoSwitchCheck, codexFeedbackLabel,
            xaiSep
        ] + xaiRows + [
            authSep, claudeHeaderRow, claudeBtnRow, claudeFeedbackLabel
        ])
        authStack.orientation = .vertical; authStack.alignment = .leading; authStack.spacing = 6
        authStack.edgeInsets = NSEdgeInsets(top: 9, left: 11, bottom: 9, right: 11)
        authStack.translatesAutoresizingMaskIntoConstraints = false
        authCard.addSubview(authStack)
        NSLayoutConstraint.activate([
            authStack.leadingAnchor.constraint(equalTo: authCard.leadingAnchor),
            authStack.trailingAnchor.constraint(equalTo: authCard.trailingAnchor),
            authStack.topAnchor.constraint(equalTo: authCard.topAnchor),
            authStack.bottomAnchor.constraint(equalTo: authCard.bottomAnchor),
            codexHeaderRow.widthAnchor.constraint(equalTo: authStack.widthAnchor, constant: -22),
            claudeHeaderRow.widthAnchor.constraint(equalTo: authStack.widthAnchor, constant: -22),
            authSep.widthAnchor.constraint(equalTo: authStack.widthAnchor, constant: -22)
        ])

        // Card 2: Provider API Keys Vault
        let keyCard = NSView()
        keyCard.wantsLayer = true
        keyCard.layer?.cornerRadius = 10
        keyCard.layer?.backgroundColor = NSColor.controlBackgroundColor.withAlphaComponent(0.35).cgColor
        keyCard.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.45).cgColor
        keyCard.layer?.borderWidth = 1

        let keyCardTitle = NSTextField(labelWithString: "Provider API Keys")
        keyCardTitle.font = NSFont.systemFont(ofSize: 12.5, weight: .semibold)
        keyStatusDot.wantsLayer = true
        keyStatusDot.layer?.cornerRadius = 4
        keyStatusDot.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
        keyStatusDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            keyStatusDot.widthAnchor.constraint(equalToConstant: 8),
            keyStatusDot.heightAnchor.constraint(equalToConstant: 8)
        ])
        keyStatusBadge.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .medium)
        keyStatusBadge.textColor = .secondaryLabelColor
        keyStatusBadge.lineBreakMode = .byTruncatingMiddle
        let getKeyBtn = NSButton(title: "Get Key ↗", target: self, action: #selector(handleOpenKeyDashboard))
        getKeyBtn.bezelStyle = .rounded; getKeyBtn.controlSize = .mini
        let khSpacer = NSView(); khSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let keyHeaderRow = NSStackView(views: [keyCardTitle, khSpacer, keyStatusDot, keyStatusBadge, getKeyBtn])
        keyHeaderRow.orientation = .horizontal; keyHeaderRow.alignment = .centerY; keyHeaderRow.spacing = 6

        keyProviderPopup.removeAllItems()
        for item in OverlayCoordinator.managedKeyProviders {
            keyProviderPopup.addItem(withTitle: item.label)
        }
        keyProviderPopup.controlSize = .small
        keyProviderPopup.target = self; keyProviderPopup.action = #selector(handleKeyProviderChanged)
        keyProviderPopup.setAccessibilityLabel("API key provider")

        apiKeySecureField.placeholderString = OverlayCoordinator.managedKeyProviders[0].placeholder
        apiKeySecureField.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)
        apiKeySecureField.bezelStyle = .roundedBezel
        apiKeySecureField.delegate = self

        apiKeyPlainField.placeholderString = OverlayCoordinator.managedKeyProviders[0].placeholder
        apiKeyPlainField.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)
        apiKeyPlainField.bezelStyle = .roundedBezel
        apiKeyPlainField.delegate = self
        apiKeyPlainField.isHidden = true

        apiKeyRevealButton.isBordered = false
        apiKeyRevealButton.image = NSImage(systemSymbolName: "eye", accessibilityDescription: "Show or hide API key")
        apiKeyRevealButton.toolTip = "Show / Hide API Key"
        apiKeyRevealButton.setAccessibilityTitle("Show or Hide API Key")
        apiKeyRevealButton.setAccessibilityLabel("Show or Hide API Key")
        apiKeyRevealButton.target = self; apiKeyRevealButton.action = #selector(handleToggleApiKeyReveal)
        apiKeyRevealButton.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            apiKeyRevealButton.widthAnchor.constraint(equalToConstant: 24),
            apiKeyRevealButton.heightAnchor.constraint(equalToConstant: 24)
        ])

        let pasteBtn = NSButton(title: "Paste", target: self, action: #selector(handlePasteApiKey))
        pasteBtn.bezelStyle = .rounded; pasteBtn.controlSize = .small

        let keyInputRow = NSStackView(views: [apiKeySecureField, apiKeyPlainField, apiKeyRevealButton, pasteBtn])
        keyInputRow.orientation = .horizontal; keyInputRow.alignment = .centerY; keyInputRow.spacing = 6

        apiKeySaveButton.bezelStyle = .rounded; apiKeySaveButton.controlSize = .small
        apiKeySaveButton.contentTintColor = .controlAccentColor
        apiKeySaveButton.target = self; apiKeySaveButton.action = #selector(handleSaveApiKey)
        apiKeyUseButton.bezelStyle = .rounded; apiKeyUseButton.controlSize = .small
        apiKeyUseButton.target = self; apiKeyUseButton.action = #selector(handleActivateKeyProvider)
        apiKeyUseButton.isHidden = true
        apiKeyTestButton.bezelStyle = .rounded; apiKeyTestButton.controlSize = .small
        apiKeyTestButton.target = self; apiKeyTestButton.action = #selector(handleVerifyApiKey)
        apiKeyClearButton.bezelStyle = .rounded; apiKeyClearButton.controlSize = .small
        apiKeyClearButton.target = self; apiKeyClearButton.action = #selector(handleClearApiKey)
        let vaultNote = NSTextField(labelWithString: "Local vault (0600)")
        vaultNote.font = NSFont.systemFont(ofSize: 10.5)
        vaultNote.textColor = .tertiaryLabelColor
        let kaSpacer = NSView(); kaSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let keyActionRow = NSStackView(views: [apiKeySaveButton, apiKeyUseButton, apiKeyTestButton, apiKeyClearButton, kaSpacer, vaultNote])
        keyActionRow.orientation = .horizontal; keyActionRow.alignment = .centerY; keyActionRow.spacing = 6

        apiKeyFeedbackLabel.font = NSFont.systemFont(ofSize: 11, weight: .medium)
        apiKeyFeedbackLabel.textColor = .secondaryLabelColor
        apiKeyFeedbackLabel.isHidden = true

        let keyCardStack = NSStackView(views: [keyHeaderRow, keyProviderPopup, keyInputRow, keyActionRow, apiKeyFeedbackLabel])
        keyCardStack.orientation = .vertical; keyCardStack.alignment = .leading; keyCardStack.spacing = 7
        keyCardStack.edgeInsets = NSEdgeInsets(top: 9, left: 11, bottom: 9, right: 11)
        keyCardStack.translatesAutoresizingMaskIntoConstraints = false
        keyCard.addSubview(keyCardStack)
        NSLayoutConstraint.activate([
            keyCardStack.leadingAnchor.constraint(equalTo: keyCard.leadingAnchor),
            keyCardStack.trailingAnchor.constraint(equalTo: keyCard.trailingAnchor),
            keyCardStack.topAnchor.constraint(equalTo: keyCard.topAnchor),
            keyCardStack.bottomAnchor.constraint(equalTo: keyCard.bottomAnchor),
            keyHeaderRow.widthAnchor.constraint(equalTo: keyCardStack.widthAnchor, constant: -22),
            keyInputRow.widthAnchor.constraint(equalTo: keyCardStack.widthAnchor, constant: -22),
            keyActionRow.widthAnchor.constraint(equalTo: keyCardStack.widthAnchor, constant: -22),
            keyProviderPopup.widthAnchor.constraint(equalToConstant: 260)
        ])

        // Section 2: Agent Profile, Scoped Provider → Model, Reasoning & Dock
        let profLabel = NSTextField(labelWithString: "Agent Profile")
        profLabel.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        profilePopup.removeAllItems()
        for pair in Self.profilePairs { profilePopup.addItem(withTitle: pair.label) }
        profilePopup.target = self; profilePopup.action = #selector(handleProfileChanged)

        let modelLabel = NSTextField(labelWithString: "Active Provider & Model")
        modelLabel.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        modelProviderPopup.controlSize = .small
        modelProviderPopup.target = self; modelProviderPopup.action = #selector(handleModelProviderChanged)
        modelProviderPopup.setAccessibilityLabel("Active provider")
        modelPopup.controlSize = .small
        modelPopup.target = self; modelPopup.action = #selector(handleModelChanged)
        modelPopup.setAccessibilityLabel("Active model")
        let modelRow = NSStackView(views: [modelProviderPopup, modelPopup])
        modelRow.orientation = .horizontal; modelRow.alignment = .centerY; modelRow.spacing = 8

        let effortLabel = NSTextField(labelWithString: "Reasoning Effort & Vision Fidelity")
        effortLabel.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        reasoningControl.controlSize = .small; reasoningControl.selectedSegment = 2
        reasoningControl.target = self; reasoningControl.action = #selector(handleReasoningChanged)
        visionDetailControl.controlSize = .small; visionDetailControl.selectedSegment = 0
        visionDetailControl.target = self; visionDetailControl.action = #selector(handleVisionDetailChanged)

        let anchorLabel = NSTextField(labelWithString: "Overlay Screen Position")
        anchorLabel.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        anchorPopup.removeAllItems()
        for edge in OverlayAnchorEdge.allCases { anchorPopup.addItem(withTitle: edge.label) }
        anchorPopup.target = self; anchorPopup.action = #selector(handleAnchorChanged)

        ttsCheck.target = self; ttsCheck.action = #selector(handleTtsToggle)

        let controlsRow = NSStackView(views: [reasoningControl, visionDetailControl])
        controlsRow.orientation = .horizontal; controlsRow.spacing = 12

        let stack = NSStackView(views: [authCard, keyCard, profLabel, profilePopup, modelLabel, modelRow, effortLabel, controlsRow, anchorLabel, anchorPopup, ttsCheck])
        stack.orientation = .vertical; stack.alignment = .leading; stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 2, left: 0, bottom: 10, right: 6)
        stack.translatesAutoresizingMaskIntoConstraints = false

        let doc = FlippedDocumentView()
        doc.translatesAutoresizingMaskIntoConstraints = false
        doc.addSubview(stack)
        let scroll = NSScrollView()
        scroll.documentView = doc
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.translatesAutoresizingMaskIntoConstraints = false
        settingsView.addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: settingsView.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: settingsView.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: settingsView.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: settingsView.bottomAnchor),
            doc.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
            stack.leadingAnchor.constraint(equalTo: doc.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: doc.trailingAnchor),
            stack.topAnchor.constraint(equalTo: doc.topAnchor),
            stack.bottomAnchor.constraint(equalTo: doc.bottomAnchor),
            authCard.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -6),
            keyCard.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -6),
            profilePopup.widthAnchor.constraint(equalToConstant: 360),
            modelProviderPopup.widthAnchor.constraint(equalToConstant: 175),
            modelPopup.widthAnchor.constraint(equalToConstant: 215),
            anchorPopup.widthAnchor.constraint(equalToConstant: 220)
        ])
    }

    func focusApiKeyField() {
        let field: NSTextField = isApiKeyRevealed ? apiKeyPlainField : apiKeySecureField
        window?.makeFirstResponder(field)
    }

    func clearApiKeyInputField() {
        apiKeySecureField.stringValue = ""
        apiKeyPlainField.stringValue = ""
        setApiKeyRevealed(false)
    }

    func currentApiKeyDraft() -> String {
        isApiKeyRevealed ? apiKeyPlainField.stringValue : apiKeySecureField.stringValue
    }

    func setApiKeyRevealed(_ revealed: Bool) {
        let current = currentApiKeyDraft()
        isApiKeyRevealed = revealed
        apiKeySecureField.stringValue = current
        apiKeyPlainField.stringValue = current
        apiKeySecureField.isHidden = revealed
        apiKeyPlainField.isHidden = !revealed
        apiKeyRevealButton.image = NSImage(
            systemSymbolName: revealed ? "eye.slash" : "eye",
            accessibilityDescription: revealed ? "Hide API key" : "Show API key"
        )
    }

    func applySettingsTab(state: OverlayStateStore) {
        // Subscription Auth (Codex OAuth + Claude Auth)
        activeAuthRouteLabel.stringValue = "Active Route: \(state.activeAuthRouteSummary)"
        activeAuthIsolationLabel.isHidden = !(state.hasBothCodexAndOpenAIKey || state.hasBothXaiOAuthAndApiKey)
        if state.hasBothXaiOAuthAndApiKey {
            activeAuthIsolationLabel.stringValue = "xAI Grok OAuth & xAI API Key are strictly isolated — switch anytime."
        } else if state.hasBothCodexAndOpenAIKey {
            activeAuthIsolationLabel.stringValue = "Codex OAuth & OpenAI API Key are strictly isolated — switch anytime."
        }
        if let list = state.codexAccountList, let active = list.active {
            codexStatusLabel.stringValue = list.summary()
            codexStatusLabel.textColor = active.isLimited() ? .systemOrange : .systemGreen
            codexStatusDot.layer?.backgroundColor = (active.isLimited() ? NSColor.systemOrange : NSColor.systemGreen).cgColor
            codexSignInButton.title = state.isCodexSigningIn ? "Cancel Sign-In" : "Add Account"
            codexUseButton.isHidden = (state.activeProvider == "openai-codex")
            codexSignOutButton.isHidden = false
            codexAutoSwitchCheck.isHidden = false
            codexAutoSwitchCheck.state = list.autoSwitch ? .on : .off
            if list.accounts.count > 1 {
                if codexAccountsCache != list.accounts {
                    codexAccountsCache = list.accounts
                    codexAccountPopup.removeAllItems()
                    for acc in list.accounts {
                        let plan = acc.planName.map { " (\($0))" } ?? ""
                        codexAccountPopup.addItem(withTitle: "\(acc.label)\(plan)")
                    }
                }
                if let idx = list.accounts.firstIndex(where: { $0.active }) { codexAccountPopup.selectItem(at: idx) }
                codexAccountPopup.isHidden = false
            } else {
                codexAccountPopup.isHidden = true
            }
        } else {
            codexStatusLabel.stringValue = state.isCodexSigningIn ? "Waiting for browser…" : "Not signed in"
            codexStatusLabel.textColor = state.isCodexSigningIn ? .controlAccentColor : .secondaryLabelColor
            codexStatusDot.layer?.backgroundColor = (state.isCodexSigningIn ? NSColor.controlAccentColor : NSColor.tertiaryLabelColor).cgColor
            codexSignInButton.title = state.isCodexSigningIn ? "Cancel Sign-In" : "Sign in with ChatGPT"
            codexUseButton.isHidden = true
            codexSignOutButton.isHidden = true
            codexAutoSwitchCheck.isHidden = true
            codexAccountPopup.isHidden = true
        }
        codexFeedbackLabel.stringValue = state.codexAuthMessage ?? ""
        codexFeedbackLabel.isHidden = codexFeedbackLabel.stringValue.isEmpty

        xaiAuthSection.apply(state: state)

        if let claudeSt = state.claudeSubscriptionKeyStatus, claudeSt.configured {
            claudeStatusLabel.stringValue = claudeSt.badgeText
            claudeStatusLabel.textColor = .systemGreen
            claudeStatusDot.layer?.backgroundColor = NSColor.systemGreen.cgColor
            claudeUseButton.isHidden = (state.activeProvider == "claude-subscription-directsdk-experimental" || state.activeProvider == "anthropic")
        } else {
            claudeStatusLabel.stringValue = "Not Connected"
            claudeStatusLabel.textColor = .secondaryLabelColor
            claudeStatusDot.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
            claudeUseButton.isHidden = true
        }
        claudeFeedbackLabel.stringValue = state.claudeAuthMessage ?? ""
        claudeFeedbackLabel.isHidden = claudeFeedbackLabel.stringValue.isEmpty

        // API Key card with live Show-Don't-Tell readiness indicators on each provider item
        for (idx, item) in OverlayCoordinator.managedKeyProviders.enumerated() {
            let ready = isKeyProviderReady(item.id, state: state)
            let title = "\(ready ? "● " : "○ ")\(item.label)"
            if let menuItem = keyProviderPopup.item(at: idx), menuItem.title != title {
                menuItem.title = title
            }
        }
        let normalizedKeyProvider = state.selectedKeyProvider == "google" ? "gemini" : state.selectedKeyProvider
        if let kpIdx = OverlayCoordinator.managedKeyProviders.firstIndex(where: { $0.id == normalizedKeyProvider }) {
            if keyProviderPopup.indexOfSelectedItem != kpIdx { keyProviderPopup.selectItem(at: kpIdx) }
            let ph = OverlayCoordinator.managedKeyProviders[kpIdx].placeholder
            if apiKeySecureField.placeholderString != ph {
                apiKeySecureField.placeholderString = ph
                apiKeyPlainField.placeholderString = ph
            }
        }
        if let status = state.selectedProviderKeyStatus {
            keyStatusBadge.stringValue = status.badgeText
            keyStatusBadge.textColor = status.configured ? .systemGreen : .systemOrange
            keyStatusDot.layer?.backgroundColor = (status.configured ? NSColor.systemGreen : NSColor.systemOrange).cgColor
            apiKeyClearButton.isEnabled = status.saved
            let isSelectedActive = state.activeProvider.lowercased() == status.canonicalProvider.lowercased()
                || (normalizedKeyProvider == "gemini" && state.activeProvider.lowercased() == "gemini")
            apiKeyUseButton.isHidden = !status.configured
            apiKeyUseButton.isEnabled = !isSelectedActive
            apiKeyUseButton.title = isSelectedActive ? "Active ✓" : "Use Provider"
            apiKeyTestButton.isEnabled = status.verifyState != .testing
            apiKeyTestButton.title = status.verifyState == .testing ? "Testing…" : "Test Key"
            if let detail = status.verifyDetail, !detail.isEmpty {
                let prefix: String
                switch status.verifyState {
                case .verified:
                    prefix = "✓ "
                    apiKeyFeedbackLabel.textColor = status.warning != nil ? .systemOrange : .systemGreen
                case .failed:
                    prefix = "✗ "
                    apiKeyFeedbackLabel.textColor = .systemRed
                case .testing:
                    prefix = "… "
                    apiKeyFeedbackLabel.textColor = .secondaryLabelColor
                case .idle:
                    prefix = ""
                    apiKeyFeedbackLabel.textColor = .secondaryLabelColor
                }
                apiKeyFeedbackLabel.stringValue = "\(prefix)\(detail)"
                apiKeyFeedbackLabel.isHidden = false
            } else {
                apiKeyFeedbackLabel.isHidden = true
            }
        } else {
            keyStatusBadge.stringValue = state.isRuntimeConnected ? "Not Configured" : "Connecting…"
            keyStatusBadge.textColor = .secondaryLabelColor
            keyStatusDot.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
            apiKeyClearButton.isEnabled = false
            apiKeyUseButton.isHidden = true
            apiKeyTestButton.isEnabled = state.isRuntimeConnected
            apiKeyTestButton.title = "Test Key"
            apiKeyFeedbackLabel.isHidden = true
        }

        // Scoped two-step Provider → Model pickers (replaces 250+ item flat modelPopup)
        if let pIdx = Self.profilePairs.firstIndex(where: { $0.id == state.activeProfileId }) {
            profilePopup.selectItem(at: pIdx)
        }
        if modelOptions != state.availableModels, !state.availableModels.isEmpty {
            modelOptions = state.availableModels
            rebuildScopedProviderAndModelPopups(activeProvider: state.activeProvider, activeModel: state.activeModel)
        } else if !scopedProviderIds.isEmpty {
            syncScopedModelSelection(activeProvider: state.activeProvider, activeModel: state.activeModel)
        }
        if let rIdx = Self.reasoningSlugs.firstIndex(of: state.reasoningEffort) { reasoningControl.selectedSegment = rIdx }
        if let vIdx = Self.visionDetailSlugs.firstIndex(of: state.visionDetail) { visionDetailControl.selectedSegment = vIdx }
        if let aIdx = OverlayAnchorEdge.allCases.firstIndex(of: state.anchorEdge) { anchorPopup.selectItem(at: aIdx) }
        ttsCheck.state = state.ttsEnabled ? .on : .off
    }

    private func isKeyProviderReady(_ id: String, state: OverlayStateStore) -> Bool {
        if id == "claude-subscription" {
            return state.claudeSubscriptionKeyStatus?.configured == true
        }
        if state.providerKeyStatuses[id]?.configured == true { return true }
        return state.availableModels.first(where: { $0.provider == id })?.configured == true
    }

    private func rebuildScopedProviderAndModelPopups(activeProvider: String, activeModel: String) {
        var uniqueProviders = [(id: String, label: String, configured: Bool)]()
        var seen = Set<String>()
        for opt in modelOptions where seen.insert(opt.provider).inserted {
            uniqueProviders.append((opt.provider, opt.providerLabel, opt.configured))
        }
        // Surface active + ready/local providers at the top for immediate scannability.
        let ordered = uniqueProviders.sorted { lhs, rhs in
            let rank: ((id: String, label: String, configured: Bool)) -> Int = { p in
                if p.id == activeProvider { return 0 }
                if p.configured { return 1 }
                return 2
            }
            let lr = rank(lhs), rr = rank(rhs)
            return lr != rr ? lr < rr : false
        }
        scopedProviderIds = ordered.map(\.id)
        modelProviderPopup.removeAllItems()
        for item in ordered {
            let dot = item.id == activeProvider ? "★ " : (item.configured ? "● " : "○ ")
            modelProviderPopup.addItem(withTitle: "\(dot)\(item.label)")
        }
        syncScopedModelSelection(activeProvider: activeProvider, activeModel: activeModel)
    }

    private func syncScopedModelSelection(activeProvider: String, activeModel: String) {
        let targetProvider = scopedProviderIds.contains(activeProvider) ? activeProvider : (scopedProviderIds.first ?? activeProvider)
        if let pIdx = scopedProviderIds.firstIndex(of: targetProvider), modelProviderPopup.indexOfSelectedItem != pIdx {
            modelProviderPopup.selectItem(at: pIdx)
        }
        let filtered = modelOptions.filter { $0.provider == targetProvider }
        if scopedModelOptions != filtered {
            scopedModelOptions = filtered
            modelPopup.removeAllItems()
            for opt in filtered { modelPopup.addItem(withTitle: opt.model) }
        }
        if let mIdx = scopedModelOptions.firstIndex(where: { $0.model == activeModel }) {
            modelPopup.selectItem(at: mIdx)
        }
    }

    // MARK: - Settings Tab Actions

    @objc func handleTtsToggle() { onToggleTts?(ttsCheck.state == .on) }
    @objc func handleProfileChanged() {
        let idx = profilePopup.indexOfSelectedItem
        if Self.profilePairs.indices.contains(idx) { onSelectProfile?(Self.profilePairs[idx].id) }
    }
    @objc func handleModelProviderChanged() {
        let idx = modelProviderPopup.indexOfSelectedItem
        guard scopedProviderIds.indices.contains(idx) else { return }
        let pid = scopedProviderIds[idx]
        let modelsForProv = modelOptions.filter { $0.provider == pid }
        scopedModelOptions = modelsForProv
        modelPopup.removeAllItems()
        for opt in modelsForProv { modelPopup.addItem(withTitle: opt.model) }
        if let first = modelsForProv.first {
            modelPopup.selectItem(at: 0)
            onSelectModel?(first.provider, first.model)
        }
    }
    @objc func handleModelChanged() {
        let idx = modelPopup.indexOfSelectedItem
        if scopedModelOptions.indices.contains(idx) {
            let opt = scopedModelOptions[idx]
            onSelectModel?(opt.provider, opt.model)
        }
    }
    @objc func handleReasoningChanged() {
        let idx = reasoningControl.selectedSegment
        if Self.reasoningSlugs.indices.contains(idx) { onSelectReasoningEffort?(Self.reasoningSlugs[idx]) }
    }
    @objc func handleVisionDetailChanged() {
        let idx = visionDetailControl.selectedSegment
        if Self.visionDetailSlugs.indices.contains(idx) { onSelectVisionDetail?(Self.visionDetailSlugs[idx]) }
    }
    @objc func handleAnchorChanged() {
        let idx = anchorPopup.indexOfSelectedItem
        if OverlayAnchorEdge.allCases.indices.contains(idx) { onSelectAnchorEdge?(OverlayAnchorEdge.allCases[idx]) }
    }

    private func selectedKeyProviderId() -> String {
        let idx = keyProviderPopup.indexOfSelectedItem
        return OverlayCoordinator.managedKeyProviders.indices.contains(idx)
            ? OverlayCoordinator.managedKeyProviders[idx].id
            : "openai"
    }

    @objc func handleKeyProviderChanged() {
        clearApiKeyInputField()
        onSelectKeyProvider?(selectedKeyProviderId())
    }
    @objc func handleToggleApiKeyReveal() {
        setApiKeyRevealed(!isApiKeyRevealed)
        focusApiKeyField()
    }
    @objc func handlePasteApiKey() {
        guard let raw = NSPasteboard.general.string(forType: .string) else { return }
        let clean = OverlayProviderKeyStatus.sanitizeApiKeyInput(raw)
        apiKeySecureField.stringValue = clean
        apiKeyPlainField.stringValue = clean
        focusApiKeyField()
    }
    @objc func handleSaveApiKey() { onSaveApiKey?(selectedKeyProviderId(), currentApiKeyDraft()) }
    @objc func handleVerifyApiKey() {
        let draft = currentApiKeyDraft().trimmingCharacters(in: .whitespacesAndNewlines)
        onVerifyApiKey?(selectedKeyProviderId(), draft.isEmpty ? nil : draft)
    }
    @objc func handleClearApiKey() { onClearApiKey?(selectedKeyProviderId()) }
    @objc func handleOpenKeyDashboard() { onOpenApiKeyDashboard?(selectedKeyProviderId()) }
    @objc func handleActivateKeyProvider() { onActivateKeyProvider?(selectedKeyProviderId()) }
    @objc func handleCodexSignIn() { onCodexSignIn?() }
    @objc func handleCodexActivate() { onCodexActivate?() }
    @objc func handleCodexSignOut() { onCodexSignOut?() }
    @objc func handleCodexAutoSwitch() { onCodexToggleAutoSwitch?(codexAutoSwitchCheck.state == .on) }
    @objc func handleCodexAccountChanged() {
        let idx = codexAccountPopup.indexOfSelectedItem
        if codexAccountsCache.indices.contains(idx) { onCodexSwitchAccount?(codexAccountsCache[idx].id) }
    }
    @objc func handleClaudeImportCli() { onClaudeImportCli?() }
    @objc func handleClaudePasteToken() { onClaudePasteToken?() }
    @objc func handleClaudeActivate() { onClaudeActivate?() }
}
