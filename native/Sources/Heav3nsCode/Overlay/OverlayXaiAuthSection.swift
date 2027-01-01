// [LAYER: UI]
import AppKit
import Foundation

/// Self-contained xAI Grok OAuth subscription controls for `OverlayHUDContentView`'s Settings card,
/// mirroring the ChatGPT Codex OAuth controls while keeping the parent view compact.
final class OverlayXaiAuthSection {
    var onSignIn: (() -> Void)?
    var onDeviceSignIn: (() -> Void)?
    var onCheckUsage: (() -> Void)?
    var onOpenBrowser: (() -> Void)?
    var onCopyLink: (() -> Void)?
    var onPasteRedirectURL: (() -> Void)?
    var onImportCli: (() -> Void)?
    var onSwitchAccount: ((String) -> Void)?
    var onToggleAutoSwitch: ((Bool) -> Void)?
    var onSignOut: (() -> Void)?
    var onActivate: (() -> Void)?

    let statusDot = NSView()
    let statusLabel = NSTextField(labelWithString: "Not signed in")
    let accountPopup = NSPopUpButton()
    let signInButton = NSButton(title: "Sign in with Grok", target: nil, action: nil)
    let deviceCodeButton = NSButton(title: "Device Code", target: nil, action: nil)
    let usageButton = NSButton(title: "Usage", target: nil, action: nil)
    let openBrowserButton = NSButton(title: "Open Browser", target: nil, action: nil)
    let copyLinkButton = NSButton(title: "Copy Link", target: nil, action: nil)
    let pasteRedirectButton = NSButton(title: "Paste URL…", target: nil, action: nil)
    let importButton = NSButton(title: "Import ~/.grok", target: nil, action: nil)
    let useButton = NSButton(title: "Use Grok OAuth", target: nil, action: nil)
    let signOutButton = NSButton(title: "Sign Out", target: nil, action: nil)
    let autoSwitchCheck = NSButton(checkboxWithTitle: "Auto-switch xAI Grok account when rate-limited", target: nil, action: nil)
    let feedbackLabel = NSTextField(wrappingLabelWithString: "")
    var accountsCache: [ChatGPTAccount] = []

    func buildRows() -> [NSView] {
        statusDot.wantsLayer = true
        statusDot.layer?.cornerRadius = 4
        statusDot.layer?.backgroundColor = NSColor.tertiaryLabelColor.cgColor
        statusDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            statusDot.widthAnchor.constraint(equalToConstant: 8),
            statusDot.heightAnchor.constraint(equalToConstant: 8)
        ])
        let heading = NSTextField(labelWithString: "xAI Grok (OAuth)")
        heading.font = NSFont.systemFont(ofSize: 11.5, weight: .semibold)
        statusLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        statusLabel.textColor = .secondaryLabelColor
        statusLabel.lineBreakMode = .byTruncatingTail
        let spacer = NSView(); spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let headerRow = NSStackView(views: [statusDot, heading, spacer, statusLabel])
        headerRow.orientation = .horizontal; headerRow.alignment = .centerY; headerRow.spacing = 6

        accountPopup.controlSize = .small
        accountPopup.target = self; accountPopup.action = #selector(handleAccountChanged)
        accountPopup.isHidden = true

        signInButton.bezelStyle = .rounded; signInButton.controlSize = .small
        signInButton.contentTintColor = .controlAccentColor
        signInButton.target = self; signInButton.action = #selector(handleSignIn)

        deviceCodeButton.bezelStyle = .rounded; deviceCodeButton.controlSize = .small
        deviceCodeButton.target = self; deviceCodeButton.action = #selector(handleDeviceSignIn)

        usageButton.bezelStyle = .rounded; usageButton.controlSize = .small
        usageButton.target = self; usageButton.action = #selector(handleCheckUsage)
        usageButton.isHidden = true

        openBrowserButton.bezelStyle = .rounded; openBrowserButton.controlSize = .small
        openBrowserButton.target = self; openBrowserButton.action = #selector(handleOpenBrowser)
        openBrowserButton.isHidden = true

        copyLinkButton.bezelStyle = .rounded; copyLinkButton.controlSize = .small
        copyLinkButton.target = self; copyLinkButton.action = #selector(handleCopyLink)
        copyLinkButton.isHidden = true

        pasteRedirectButton.bezelStyle = .rounded; pasteRedirectButton.controlSize = .small
        pasteRedirectButton.target = self; pasteRedirectButton.action = #selector(handlePasteRedirect)
        pasteRedirectButton.isHidden = true

        importButton.bezelStyle = .rounded; importButton.controlSize = .small
        importButton.target = self; importButton.action = #selector(handleImportCli)

        useButton.bezelStyle = .rounded; useButton.controlSize = .small
        useButton.target = self; useButton.action = #selector(handleActivate)
        useButton.isHidden = true

        signOutButton.bezelStyle = .rounded; signOutButton.controlSize = .small
        signOutButton.target = self; signOutButton.action = #selector(handleSignOut)
        signOutButton.isHidden = true

        let btnRow = NSStackView(views: [signInButton, deviceCodeButton, openBrowserButton, copyLinkButton, pasteRedirectButton, usageButton, importButton, useButton, signOutButton, accountPopup])
        btnRow.orientation = .horizontal; btnRow.alignment = .centerY; btnRow.spacing = 6

        autoSwitchCheck.controlSize = .small
        autoSwitchCheck.target = self; autoSwitchCheck.action = #selector(handleAutoSwitch)
        autoSwitchCheck.isHidden = true

        feedbackLabel.font = NSFont.systemFont(ofSize: 10.5)
        feedbackLabel.textColor = .secondaryLabelColor
        feedbackLabel.isHidden = true

        return [headerRow, btnRow, autoSwitchCheck, feedbackLabel]
    }

    func apply(state: OverlayStateStore) {
        if let list = state.xaiAccountList, let active = list.active {
            let suffix = state.xaiUsageBadge.map { " · \($0)" } ?? " · 16 xAI tools"
            statusLabel.stringValue = "\(list.summary())\(suffix)"
            statusLabel.textColor = active.isLimited() ? .systemOrange : .systemGreen
            statusDot.layer?.backgroundColor = (active.isLimited() ? NSColor.systemOrange : NSColor.systemGreen).cgColor
            signInButton.title = state.isXaiSigningIn ? "Cancel Sign-In" : "Add Account"
            usageButton.isHidden = false
            useButton.isHidden = (state.activeProvider == "xai-auth")
            signOutButton.isHidden = false
            autoSwitchCheck.isHidden = false
            autoSwitchCheck.state = list.autoSwitch ? .on : .off
            if list.accounts.count > 1 {
                if accountsCache != list.accounts {
                    accountsCache = list.accounts
                    accountPopup.removeAllItems()
                    for acc in list.accounts {
                        let plan = acc.planName.map { " (\($0))" } ?? ""
                        accountPopup.addItem(withTitle: "\(acc.label)\(plan)")
                    }
                }
                if let idx = list.accounts.firstIndex(where: { $0.active }) { accountPopup.selectItem(at: idx) }
                accountPopup.isHidden = false
            } else {
                accountPopup.isHidden = true
            }
        } else {
            statusLabel.stringValue = state.isXaiSigningIn ? "Waiting for browser…" : "Not signed in"
            statusLabel.textColor = state.isXaiSigningIn ? .controlAccentColor : .secondaryLabelColor
            statusDot.layer?.backgroundColor = (state.isXaiSigningIn ? NSColor.controlAccentColor : NSColor.tertiaryLabelColor).cgColor
            signInButton.title = state.isXaiSigningIn ? "Cancel Sign-In" : "Sign in with Grok"
            usageButton.isHidden = true
            useButton.isHidden = true
            signOutButton.isHidden = true
            autoSwitchCheck.isHidden = true
            accountPopup.isHidden = true
        }
        let hasPendingURL = state.isXaiSigningIn && state.xaiPendingBrowserURL != nil
        deviceCodeButton.isHidden = state.isXaiSigningIn
        openBrowserButton.isHidden = !hasPendingURL
        copyLinkButton.isHidden = !hasPendingURL
        pasteRedirectButton.isHidden = !(hasPendingURL && state.xaiPendingDeviceCode == nil)
        feedbackLabel.stringValue = state.xaiAuthMessage ?? ""
        feedbackLabel.isHidden = feedbackLabel.stringValue.isEmpty
    }

    @objc func handleSignIn() { onSignIn?() }
    @objc func handleDeviceSignIn() { onDeviceSignIn?() }
    @objc func handleCheckUsage() { onCheckUsage?() }
    @objc func handleOpenBrowser() { onOpenBrowser?() }
    @objc func handleCopyLink() { onCopyLink?() }
    @objc func handlePasteRedirect() { onPasteRedirectURL?() }
    @objc func handleImportCli() { onImportCli?() }
    @objc func handleActivate() { onActivate?() }
    @objc func handleSignOut() { onSignOut?() }
    @objc func handleAutoSwitch() { onToggleAutoSwitch?(autoSwitchCheck.state == .on) }
    @objc func handleAccountChanged() {
        let idx = accountPopup.indexOfSelectedItem
        if accountsCache.indices.contains(idx) { onSwitchAccount?(accountsCache[idx].id) }
    }

    func dispose() {
        onSignIn = nil
        onDeviceSignIn = nil
        onCheckUsage = nil
        onOpenBrowser = nil
        onCopyLink = nil
        onPasteRedirectURL = nil
        onImportCli = nil
        onSwitchAccount = nil
        onToggleAutoSwitch = nil
        onSignOut = nil
        onActivate = nil
    }
}
