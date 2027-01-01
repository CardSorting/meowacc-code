// [LAYER: UI]
import AppKit

extension ModelPicker {
    func configureCredentialControls() {
        apiKey.placeholderString = "API key"; apiKey.setAccessibilityLabel("API key")
        apiKey.delegate = self; apiKey.target = self; apiKey.action = #selector(storeKey)
        apiKey.setContentHuggingPriority(.defaultLow, for: .horizontal)

        apiKeyPlain.placeholderString = "API key"; apiKeyPlain.setAccessibilityLabel("API key (visible)")
        apiKeyPlain.delegate = self; apiKeyPlain.target = self; apiKeyPlain.action = #selector(storeKey)
        apiKeyPlain.setContentHuggingPriority(.defaultLow, for: .horizontal)
        apiKeyPlain.isHidden = true

        revealKey.isBordered = false
        revealKey.image = NSImage(systemSymbolName: "eye", accessibilityDescription: "Show API key")
        revealKey.toolTip = "Show or hide API key"
        revealKey.setAccessibilityLabel("Show or hide API key")
        revealKey.target = self; revealKey.action = #selector(toggleKeyReveal)
        revealKey.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            revealKey.widthAnchor.constraint(equalToConstant: 24),
            revealKey.heightAnchor.constraint(equalToConstant: 24)
        ])

        pasteKey.target = self; pasteKey.action = #selector(pasteKeyFromClipboard); pasteKey.bezelStyle = .rounded; pasteKey.controlSize = .small
        saveKey.target = self; saveKey.action = #selector(storeKey); saveKey.bezelStyle = .rounded; saveKey.controlSize = .small
        removeKey.target = self; removeKey.action = #selector(clearKey); removeKey.bezelStyle = .rounded; removeKey.controlSize = .small
        openPortal.target = self; openPortal.action = #selector(openKeyPortal); openPortal.bezelStyle = .rounded; openPortal.controlSize = .small
        openPortal.toolTip = "Open provider API key dashboard in your browser"

        let keyEntry = JourneyStyle.stack([apiKey, apiKeyPlain, revealKey, pasteKey, saveKey, removeKey], vertical: false, spacing: 4)
        keyStatus.maximumNumberOfLines = 2
        keyStatus.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let statusLine = JourneyStyle.stack([keyStatus, NSView(), openPortal], vertical: false, spacing: 8)
        credentialsRow.orientation = .vertical; credentialsRow.alignment = .leading; credentialsRow.spacing = 6
        credentialsRow.addArrangedSubview(keyEntry); credentialsRow.addArrangedSubview(statusLine)
        keyEntry.widthAnchor.constraint(equalTo: credentialsRow.widthAnchor).isActive = true
        statusLine.widthAnchor.constraint(equalTo: credentialsRow.widthAnchor).isActive = true
        credentialsRow.isHidden = true

        openAppleIntelligence.target = self; openAppleIntelligence.action = #selector(showAppleIntelligenceSettings); openAppleIntelligence.bezelStyle = .rounded
        appleIntelligenceStatus.maximumNumberOfLines = 2
        appleIntelligenceRow.orientation = .horizontal; appleIntelligenceRow.alignment = .centerY; appleIntelligenceRow.spacing = 8
        appleIntelligenceRow.addArrangedSubview(appleIntelligenceStatus); appleIntelligenceRow.addArrangedSubview(NSView()); appleIntelligenceRow.addArrangedSubview(openAppleIntelligence)
        appleIntelligenceStatus.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        openAppleIntelligence.setContentCompressionResistancePriority(.required, for: .horizontal)
        appleIntelligenceRow.isHidden = true

        openChatGPTAccounts.target = self; openChatGPTAccounts.action = #selector(showChatGPTAccounts); openChatGPTAccounts.bezelStyle = .rounded
        openChatGPTAccounts.toolTip = "See plan and usage-limit status, switch accounts, or add another"
        chatGPTAccountsRow.orientation = .horizontal; chatGPTAccountsRow.alignment = .centerY; chatGPTAccountsRow.spacing = 8
        chatGPTAccountsRow.addArrangedSubview(JourneyStyle.label("Uses your signed-in ChatGPT OAuth account.", size: 11.5, secondary: true))
        chatGPTAccountsRow.addArrangedSubview(NSView())
        chatGPTAccountsRow.addArrangedSubview(openChatGPTAccounts)
        chatGPTAccountsRow.isHidden = true

        xaiSignInButton.target = self; xaiSignInButton.action = #selector(startXaiSignIn); xaiSignInButton.bezelStyle = .rounded; xaiSignInButton.controlSize = .small
        xaiDeviceCodeButton.target = self; xaiDeviceCodeButton.action = #selector(startXaiDeviceSignIn); xaiDeviceCodeButton.bezelStyle = .rounded; xaiDeviceCodeButton.controlSize = .small
        xaiDeviceCodeButton.toolTip = "Sign in with an xAI device code (ideal when localhost browser callbacks are blocked)"
        xaiOpenBrowserButton.target = self; xaiOpenBrowserButton.action = #selector(openPendingXaiBrowser); xaiOpenBrowserButton.bezelStyle = .rounded; xaiOpenBrowserButton.controlSize = .small
        xaiOpenBrowserButton.isHidden = true
        xaiCopyLinkButton.target = self; xaiCopyLinkButton.action = #selector(copyPendingXaiLink); xaiCopyLinkButton.bezelStyle = .rounded; xaiCopyLinkButton.controlSize = .small
        xaiCopyLinkButton.isHidden = true
        xaiPasteRedirectButton.target = self; xaiPasteRedirectButton.action = #selector(pasteXaiRedirectURL); xaiPasteRedirectButton.bezelStyle = .rounded; xaiPasteRedirectButton.controlSize = .small
        xaiPasteRedirectButton.toolTip = "Paste the full redirected callback URL (?code=...&state=...) if localhost callback was blocked"
        xaiPasteRedirectButton.isHidden = true
        xaiUsageButton.target = self; xaiUsageButton.action = #selector(checkXaiUsage); xaiUsageButton.bezelStyle = .rounded; xaiUsageButton.controlSize = .small
        xaiUsageButton.toolTip = "Check live xAI OAuth subscription credits and reset window"
        xaiUsageButton.isHidden = true
        xaiImportButton.target = self; xaiImportButton.action = #selector(importXaiGrokCli); xaiImportButton.bezelStyle = .rounded; xaiImportButton.controlSize = .small
        xaiSignOutButton.target = self; xaiSignOutButton.action = #selector(signOutXaiAccount); xaiSignOutButton.bezelStyle = .rounded; xaiSignOutButton.controlSize = .small
        xaiSignOutButton.isHidden = true
        xaiStatusLabel.maximumNumberOfLines = 2
        xaiStatusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        xaiAccountsRow.orientation = .horizontal; xaiAccountsRow.alignment = .centerY; xaiAccountsRow.spacing = 6
        xaiAccountsRow.addArrangedSubview(xaiStatusLabel)
        xaiAccountsRow.addArrangedSubview(NSView())
        xaiAccountsRow.addArrangedSubview(xaiSignInButton)
        xaiAccountsRow.addArrangedSubview(xaiDeviceCodeButton)
        xaiAccountsRow.addArrangedSubview(xaiOpenBrowserButton)
        xaiAccountsRow.addArrangedSubview(xaiCopyLinkButton)
        xaiAccountsRow.addArrangedSubview(xaiPasteRedirectButton)
        xaiAccountsRow.addArrangedSubview(xaiUsageButton)
        xaiAccountsRow.addArrangedSubview(xaiImportButton)
        xaiAccountsRow.addArrangedSubview(xaiSignOutButton)
        xaiAccountsRow.isHidden = true
    }

    func configureProviderAndModelControls() {
        providerList.onSelectProvider = { [weak self] id in self?.selectProvider(id: id) }
        providerList.onMoveToModels = { [weak self] in
            guard let self else { return }
            self.window?.makeFirstResponder(self.customMode ? self.model : self.modelChoice.search)
        }
        providerList.onCancel = { [weak self] in self?.dismiss() }

        readinessPillLabel.font = .systemFont(ofSize: 10.5, weight: .semibold)
        readinessPillBox.wantsLayer = true
        readinessPillBox.layer?.cornerRadius = 5
        readinessPillBox.addSubview(readinessPillLabel)
        readinessPillLabel.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            readinessPillLabel.leadingAnchor.constraint(equalTo: readinessPillBox.leadingAnchor, constant: 7),
            readinessPillLabel.trailingAnchor.constraint(equalTo: readinessPillBox.trailingAnchor, constant: -7),
            readinessPillLabel.topAnchor.constraint(equalTo: readinessPillBox.topAnchor, constant: 3),
            readinessPillLabel.bottomAnchor.constraint(equalTo: readinessPillBox.bottomAnchor, constant: -3)
        ])
        readinessPillBox.setContentHuggingPriority(.required, for: .horizontal)
        readinessPillBox.setContentCompressionResistancePriority(.required, for: .horizontal)
        readinessPillBox.isHidden = true

        recentRow.orientation = .horizontal; recentRow.alignment = .centerY; recentRow.spacing = 6; recentRow.isHidden = true

        model.delegate = self; model.setAccessibilityLabel("Custom model ID")
        model.placeholderString = "Exact model ID"; model.target = self; model.action = #selector(save)
        modelChoice.onChoose = { [weak self] in self?.chooseModel($0) }
        modelChoice.onCustom = { [weak self] in self?.chooseCustom() }
        modelChoice.onCancel = { [weak self] in self?.dismiss() }
        modelChoice.setContentHuggingPriority(.init(1), for: .vertical)

        apply.target = self; apply.action = #selector(save); apply.bezelStyle = .rounded
        reload.target = self; reload.action = #selector(refreshProviderModels); reload.bezelStyle = .rounded
        reload.image = NSImage(systemSymbolName: "arrow.clockwise", accessibilityDescription: nil); reload.imagePosition = .imageLeading
        reload.toolTip = "Refresh the saved selection and this provider’s model list. Your custom entry is preserved."

        customRow.orientation = .horizontal; customRow.alignment = .centerY; customRow.spacing = 8
        customRow.addArrangedSubview(model); customRow.addArrangedSubview(apply)
        model.setContentHuggingPriority(.defaultLow, for: .horizontal)
        model.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        apply.setContentCompressionResistancePriority(.required, for: .horizontal)

        catalogStatus.maximumNumberOfLines = 2; catalogStatus.isSelectable = true
        modelInformation.maximumNumberOfLines = 2
        status.isSelectable = true; status.maximumNumberOfLines = 2; status.toolTip = status.stringValue
        detail.maximumNumberOfLines = 2
    }

    func buildTwoPaneLayout(in panel: NSPanel) {
        let detailHeader = JourneyStyle.stack([providerHeading, readinessPillBox, NSView()], vertical: false, spacing: 8)
        providerHeading.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let footer = JourneyStyle.stack([catalogStatus, NSView(), reload], vertical: false, spacing: 8)
        catalogStatus.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        reload.setContentCompressionResistancePriority(.required, for: .horizontal)

        let rightPane = JourneyStyle.stack([
            detailHeader, detail, status, recentRow, JourneyStyle.rule(),
            credentialsRow, appleIntelligenceRow, chatGPTAccountsRow, xaiAccountsRow,
            modelChoice, customRow, modelInformation, availability, footer
        ], spacing: 9)
        for view in rightPane.arrangedSubviews {
            view.widthAnchor.constraint(equalTo: rightPane.widthAnchor).isActive = true
        }
        rightPane.setContentHuggingPriority(.init(1), for: .horizontal)

        let divider = NSBox(); divider.boxType = .separator
        divider.translatesAutoresizingMaskIntoConstraints = false
        divider.widthAnchor.constraint(equalToConstant: 1).isActive = true

        providerList.widthAnchor.constraint(equalToConstant: 282).isActive = true

        let splitRow = JourneyStyle.stack([providerList, divider, rightPane], vertical: false, spacing: 14)
        splitRow.alignment = .top
        panel.contentView?.addSubview(splitRow)
        if let content = panel.contentView {
            JourneyStyle.pin(splitRow, to: content, inset: 16)
            providerList.heightAnchor.constraint(equalTo: splitRow.heightAnchor).isActive = true
            divider.heightAnchor.constraint(equalTo: splitRow.heightAnchor).isActive = true
            rightPane.heightAnchor.constraint(equalTo: splitRow.heightAnchor).isActive = true
        }
    }
}
