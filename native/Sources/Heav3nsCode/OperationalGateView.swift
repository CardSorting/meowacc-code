// [LAYER: UI]
import AppKit

/// Mandatory MEOW/ACC onboarding wizard shown before any workspace can open.
///
/// Moves one decision at a time — Welcome → Agreements → Account (→ Workspace for new accounts) —
/// inside a full-window, Setup-Assistant-style layout: a vibrant sidebar step list on the leading
/// edge, a focused content column with crisp native macOS form cards, live password strength and
/// validation cues, 1-click Google / Browser quick sign-in, and a persistent Back / Continue bar.
/// Terms of Service, Privacy Policy, and Structural Telemetry consent are all required before
/// credentials or a browser device link can be submitted.
final class OperationalGateView: NSView {
    struct CredentialsSubmission {
        let mode: String // "login" or "signup"
        let endpoint: String
        let email: String
        let password: String
        let displayName: String?
        let workspaceName: String?
        let tier: String?
        let acceptTerms: Bool
        let acceptPrivacy: Bool
        let acceptTelemetry: Bool
    }

    enum Step: Int { case welcome, agreements, account, workspace, browser }
    enum AuthMode: Int { case signIn = 0, createAccount = 1 }

    var onSubmitCredentials: ((CredentialsSubmission) -> Void)?
    var onStartGoogleSignIn: ((String) -> Void)?
    var onStartBrowserDeviceLink: ((String) -> Void)?
    var onCancelDeviceLink: (() -> Void)?

    let endpoint: String
    private(set) var step: Step = .welcome
    private(set) var authMode: AuthMode = .signIn
    private(set) var selectedTier = "native"
    var busy = false
    var deviceUserCode: String?
    var deviceAuthProvider: String?
    var deviceVerificationURL: URL?
    var passwordVisible = false
    var capsLockMonitor: Any?

    // Sidebar
    let brandIconView = NSImageView()
    var indicatorRows: [Step: (row: NSView, icon: NSImageView, title: NSTextField)] = [:]

    // Step header + status alert banner
    let titleLabel = JourneyStyle.label("", size: 30, weight: .semibold)
    let subtitleLabel = JourneyStyle.label("", size: 15, secondary: true)
    let statusBanner = NSBox()
    let statusIcon = NSImageView()
    let statusLabel = JourneyStyle.label("", size: 13)
    let checkoutRecoveryButton = NSButton(title: "Complete Checkout in Browser…", target: nil, action: nil)
    let switchToClassicButton = NSButton(title: "Start Free on Classic ($0)", target: nil, action: nil)
    var bodies: [Step: NSView] = [:]

    // Footer
    let backButton = NSButton(title: "Back", target: nil, action: nil)
    let footerHintLabel = JourneyStyle.label("", size: 12, secondary: true)
    let primaryButton = NSButton(title: "Get Started", target: nil, action: nil)
    let footerSpinner = NSProgressIndicator()

    // Agreements
    let termsCheckbox = NSButton(checkboxWithTitle: "I agree to the Terms of Service (v2026.12)", target: nil, action: nil)
    let privacyCheckbox = NSButton(checkboxWithTitle: "I accept the Privacy Policy (v2026.12)", target: nil, action: nil)
    let telemetryCheckbox = NSButton(checkboxWithTitle: "I consent to Structural Telemetry capture (v2026.12)", target: nil, action: nil)
    var agreementDetails: [Int: NSTextField] = [:]
    var agreementBoxes: [(box: NSBox, badge: NSTextField, checkbox: NSButton)] = []

    // Account
    let modeControl = NSSegmentedControl(labels: ["Sign In", "Create Account"], trackingMode: .selectOne, target: nil, action: nil)
    let googleButton = NSButton(title: "Continue with Google", target: nil, action: nil)
    let browserButton = NSButton(title: "Continue in Browser", target: nil, action: nil)
    let displayNameField = NSTextField()
    var displayNameGroup = NSStackView()
    let emailField = NSTextField()
    let emailHintLabel = JourneyStyle.label("", size: 11.5)
    let emailSuggestionButton = NSButton(title: "", target: nil, action: nil)
    var suggestedEmail: String?
    let passwordField = NSSecureTextField()
    let plainPasswordField = NSTextField()
    let passwordToggleButton = NSButton(title: "", target: nil, action: nil)
    let capsLockLabel = JourneyStyle.label("Caps Lock is on", size: 11.5, weight: .medium)
    let passwordMeterContainer = NSStackView()
    var strengthBars: [NSBox] = []
    var requirementRows: [(icon: NSImageView, label: NSTextField)] = []

    // Workspace (new accounts)
    let workspaceNameField = NSTextField()
    var planCards: [PlanOptionCard] = []

    // Browser device link
    let deviceCodeLabel = NSTextField(labelWithString: "")
    let browserSpinner = NSProgressIndicator()
    let reopenBrowserButton = NSButton(title: "Open Browser Again", target: nil, action: nil)
    let copyCodeButton = NSButton(title: "Copy Code", target: nil, action: nil)

    private static let emailTypoDomains: [String: String] = [
        "gmial.com": "gmail.com",
        "gmal.com": "gmail.com",
        "gmai.com": "gmail.com",
        "gmail.co": "gmail.com",
        "outlok.com": "outlook.com",
        "hotmial.com": "hotmail.com",
        "icoud.com": "icloud.com",
        "icloud.co": "icloud.com",
        "yaho.com": "yahoo.com",
    ]

    init(defaultEndpoint: String) {
        let cleaned = defaultEndpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        endpoint = cleaned.isEmpty ? "https://meowacc.com" : cleaned
        super.init(frame: NSRect(x: 0, y: 0, width: 1100, height: 740))
        // Installed as the window's contentView: keep autoresizing-mask translation ON so AppKit
        // sizes this view to the full content rect instead of shrinking the window to fit it.
        autoresizingMask = [.width, .height]
        configureControls()
        buildLayout()
        installCapsLockMonitor()
        goTo(.welcome)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit {
        NotificationCenter.default.removeObserver(self)
        if let capsLockMonitor { NSEvent.removeMonitor(capsLockMonitor) }
    }

    // MARK: - Host API (LauncherWindow)

    func setBusy(_ isBusy: Bool, message: String? = nil) {
        busy = isBusy
        if let message { showStatus(message, isError: false) }
        refreshControls()
    }

    func setError(_ message: String) {
        busy = false
        if step == .browser {
            deviceUserCode = nil
            deviceVerificationURL = nil
            browserSpinner.stopAnimation(nil)
            goTo(.account)
        }
        showStatus(message, isError: true)
        refreshControls()
    }

    func setDeviceCodeWaiting(_ userCode: String?, provider: String? = nil, verificationURL: URL? = nil) {
        deviceUserCode = userCode
        deviceAuthProvider = userCode == nil ? nil : provider
        deviceVerificationURL = userCode == nil ? nil : verificationURL
        reopenBrowserButton.isHidden = deviceVerificationURL == nil
        if let userCode {
            deviceCodeLabel.stringValue = userCode
            busy = true
            goTo(.browser)
            browserSpinner.startAnimation(nil)
        } else {
            browserSpinner.stopAnimation(nil)
            busy = false
            if step == .browser { goTo(.account) }
            showStatus("", isError: false)
        }
        refreshControls()
    }

    // MARK: - Navigation & state

    private var flowSteps: [Step] {
        authMode == .createAccount && step != .browser ? [.welcome, .agreements, .account, .workspace] : [.welcome, .agreements, .account]
    }

    private var indicatorStep: Step { step == .browser ? .account : step }

    private var currentPasswordValue: String {
        passwordVisible ? plainPasswordField.stringValue : passwordField.stringValue
    }

    private func goTo(_ next: Step) {
        step = next
        for (key, body) in bodies { body.isHidden = key != next }
        showStatus("", isError: false)
        updateHeader()
        updateIndicators()
        refreshControls()
        focusFirstField()
    }

    private func updateHeader() {
        switch step {
        case .welcome:
            brandIconView.image = BrandAssets.welcomeMascot ?? BrandAssets.appIcon
            titleLabel.stringValue = "Set up MEOWACC"
            subtitleLabel.stringValue = "Native Swift/AppKit coding cockpit powered by HEAV3NS-MICRO — Open Access with 0% BYOK markup."
        case .agreements:
            brandIconView.image = BrandAssets.guardianMascot ?? BrandAssets.appIcon
            titleLabel.stringValue = "Review the agreements"
            subtitleLabel.stringValue = "MEOWACC keeps your work on this Mac. Read what is captured, then accept all three to continue."
        case .account where authMode == .createAccount:
            brandIconView.image = BrandAssets.codingMascot ?? BrandAssets.appIcon
            titleLabel.stringValue = "Create your account"
            subtitleLabel.stringValue = "Continue with Google or enter your details below. You’ll name your workspace next."
        case .account:
            brandIconView.image = BrandAssets.codingMascot ?? BrandAssets.appIcon
            titleLabel.stringValue = "Sign in to MEOW/ACC"
            subtitleLabel.stringValue = "Use Google, your browser session, or your MEOW/ACC email and password."
        case .workspace:
            brandIconView.image = BrandAssets.appIcon
            titleLabel.stringValue = "Name your workspace"
            subtitleLabel.stringValue = "All native Mac Pods, Agent Swarm, Projects, Bots, and Window Overlay capabilities are unlocked."
        case .browser:
            brandIconView.image = BrandAssets.codingMascot ?? BrandAssets.appIcon
            titleLabel.stringValue = deviceAuthProvider == "google" ? "Continue with Google in your browser" : "Finish in your browser"
            subtitleLabel.stringValue = deviceAuthProvider == "google"
                ? "Google sign-in opened in your browser. Complete sign-in and confirm the code below to authorize this Mac."
                : "MEOW/ACC opened in your browser. Confirm the code below to authorize this Mac."
        }
        displayNameGroup.isHidden = authMode != .createAccount
        passwordMeterContainer.isHidden = authMode != .createAccount
        passwordField.contentType = authMode == .createAccount ? .newPassword : .password
        updatePasswordStrengthUI()
    }

    private func updateIndicators() {
        let flow = flowSteps
        let currentIndex = flow.firstIndex(of: indicatorStep) ?? 0
        for (key, entry) in indicatorRows {
            guard let index = flow.firstIndex(of: key) else {
                entry.row.isHidden = true
                continue
            }
            entry.row.isHidden = false
            let symbol: String
            if index < currentIndex {
                symbol = "checkmark.circle.fill"
                entry.icon.contentTintColor = .controlAccentColor
                entry.title.textColor = .labelColor
                entry.title.font = .systemFont(ofSize: 13)
            } else if index == currentIndex {
                symbol = "\(index + 1).circle.fill"
                entry.icon.contentTintColor = .controlAccentColor
                entry.title.textColor = .labelColor
                entry.title.font = .systemFont(ofSize: 13, weight: .semibold)
            } else {
                symbol = "\(index + 1).circle"
                entry.icon.contentTintColor = .tertiaryLabelColor
                entry.title.textColor = .secondaryLabelColor
                entry.title.font = .systemFont(ofSize: 13)
            }
            entry.icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            entry.row.setAccessibilityLabel("\(entry.title.stringValue), step \(index + 1) of \(flow.count)\(index < currentIndex ? ", complete" : index == currentIndex ? ", current" : "")")
        }
    }

    private func updateAgreementCardStyles() {
        for entry in agreementBoxes {
            let checked = entry.checkbox.state == .on
            entry.box.borderColor = checked ? NSColor.controlAccentColor.withAlphaComponent(0.65) : .separatorColor
            entry.badge.stringValue = checked ? "Accepted" : "v2026.12"
            entry.badge.textColor = checked ? .systemGreen : .secondaryLabelColor
        }
    }

    private func updateEmailValidationUI() {
        let raw = trimmed(emailField)
        suggestedEmail = nil
        emailSuggestionButton.isHidden = true

        guard !raw.isEmpty else {
            emailHintLabel.isHidden = true
            return
        }

        if let suggestion = Self.suggestEmailCorrection(raw) {
            suggestedEmail = suggestion
            setLinkTitle(emailSuggestionButton, "Did you mean \(suggestion)?")
            emailSuggestionButton.isHidden = false
            emailHintLabel.isHidden = true
            return
        }

        if !Self.isValidEmail(raw) {
            emailHintLabel.stringValue = "Enter a valid email address (for example, ada@studio.dev)."
            emailHintLabel.isHidden = false
        } else {
            emailHintLabel.isHidden = true
        }
    }

    private func updatePasswordStrengthUI() {
        let pw = currentPasswordValue
        let minLen = pw.count >= 8
        let longLen = pw.count >= 12
        let hasUpper = pw.rangeOfCharacter(from: .uppercaseLetters) != nil
        let hasLower = pw.rangeOfCharacter(from: .lowercaseLetters) != nil
        let mixedCase = hasUpper && hasLower
        let hasDigitOrSym = pw.rangeOfCharacter(from: CharacterSet.decimalDigits.union(.punctuationCharacters).union(.symbols)) != nil

        var score = 0
        if minLen { score += 1 }
        if longLen { score += 1 }
        if mixedCase { score += 1 }
        if hasDigitOrSym { score += 1 }

        let activeColor: NSColor = switch score {
        case 0, 1: .systemRed
        case 2: .systemOrange
        case 3: .controlAccentColor
        default: .systemGreen
        }
        for (idx, bar) in strengthBars.enumerated() {
            bar.fillColor = idx < score ? activeColor : .separatorColor
        }

        let flags = [minLen, mixedCase, hasDigitOrSym]
        for (idx, row) in requirementRows.enumerated() where idx < flags.count {
            let met = flags[idx]
            row.icon.image = NSImage(systemSymbolName: met ? "checkmark.circle.fill" : "circle", accessibilityDescription: nil)
            row.icon.contentTintColor = met ? .systemGreen : .tertiaryLabelColor
            row.label.textColor = met ? .labelColor : .secondaryLabelColor
        }
    }

    private func refreshControls() {
        updateAgreementCardStyles()
        updateEmailValidationUI()
        updatePasswordStrengthUI()

        backButton.isHidden = step == .welcome
        backButton.title = step == .browser ? "Cancel" : "Back"
        backButton.isEnabled = step == .browser || !busy

        primaryButton.isHidden = step == .browser
        primaryButton.title = primaryTitle
        primaryButton.isEnabled = !busy && currentStepIsValid

        if step == .agreements {
            let count = [termsCheckbox, privacyCheckbox, telemetryCheckbox].filter { $0.state == .on }.count
            footerHintLabel.stringValue = count == 3 ? "All 3 agreements accepted" : "\(count) of 3 accepted"
            footerHintLabel.isHidden = false
        } else {
            footerHintLabel.stringValue = ""
            footerHintLabel.isHidden = true
        }

        footerSpinner.isHidden = !(busy && step != .browser)
        if busy && step != .browser { footerSpinner.startAnimation(nil) } else { footerSpinner.stopAnimation(nil) }

        let editable = !busy
        for field in [displayNameField, emailField, passwordField, plainPasswordField, workspaceNameField] { field.isEnabled = editable }
        for control in [modeControl, termsCheckbox, privacyCheckbox, telemetryCheckbox, passwordToggleButton] as [NSControl] { control.isEnabled = editable }
        googleButton.isEnabled = editable && agreementsAccepted
        browserButton.isEnabled = editable && agreementsAccepted
        for card in planCards { card.radio.isEnabled = editable }
    }

    private var primaryTitle: String {
        switch step {
        case .welcome: return "Get Started"
        case .agreements: return "Agree & Continue"
        case .account: return authMode == .createAccount ? "Continue" : "Sign In"
        case .workspace: return "Create Account"
        case .browser: return ""
        }
    }

    private var currentStepIsValid: Bool {
        switch step {
        case .welcome: return true
        case .agreements: return agreementsAccepted
        case .account: return accountIsValid
        case .workspace: return accountIsValid
        case .browser: return false
        }
    }

    private var agreementsAccepted: Bool {
        termsCheckbox.state == .on && privacyCheckbox.state == .on && telemetryCheckbox.state == .on
    }

    private var accountIsValid: Bool {
        let email = trimmed(emailField)
        guard Self.isValidEmail(email), currentPasswordValue.count >= 8 else { return false }
        if authMode == .createAccount { return !trimmed(displayNameField).isEmpty }
        return true
    }

    static func isValidEmail(_ email: String) -> Bool {
        guard email.count >= 5, email.count <= 128 else { return false }
        guard email.rangeOfCharacter(from: .whitespacesAndNewlines) == nil else { return false }
        let parts = email.split(separator: "@", omittingEmptySubsequences: false)
        guard parts.count == 2, !parts[0].isEmpty else { return false }
        let domainParts = parts[1].split(separator: ".", omittingEmptySubsequences: false)
        return domainParts.count >= 2 && domainParts.allSatisfy { !$0.isEmpty }
    }

    static func suggestEmailCorrection(_ email: String) -> String? {
        let parts = email.lowercased().split(separator: "@", omittingEmptySubsequences: false)
        guard parts.count == 2, !parts[0].isEmpty else { return nil }
        if let fixedDomain = emailTypoDomains[String(parts[1])] {
            return "\(parts[0])@\(fixedDomain)"
        }
        return nil
    }

    private func trimmed(_ field: NSTextField) -> String {
        field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func showStatus(_ message: String, isError: Bool) {
        statusLabel.stringValue = message
        statusBanner.isHidden = message.isEmpty
        checkoutRecoveryButton.isHidden = true
        switchToClassicButton.isHidden = true
        guard !message.isEmpty else { return }
        if isError {
            statusBanner.fillColor = NSColor.systemRed.withAlphaComponent(0.08)
            statusBanner.borderColor = NSColor.systemRed.withAlphaComponent(0.36)
            statusIcon.image = NSImage(systemSymbolName: "exclamationmark.triangle.fill", accessibilityDescription: "Error")
            statusIcon.contentTintColor = .systemRed
            statusLabel.textColor = .systemRed
        } else {
            statusBanner.fillColor = NSColor.controlAccentColor.withAlphaComponent(0.08)
            statusBanner.borderColor = NSColor.controlAccentColor.withAlphaComponent(0.28)
            statusIcon.image = NSImage(systemSymbolName: "info.circle.fill", accessibilityDescription: "Status")
            statusIcon.contentTintColor = .controlAccentColor
            statusLabel.textColor = .labelColor
        }
    }

    private func focusFirstField() {
        let target: NSView?
        switch step {
        case .welcome, .agreements, .browser: target = primaryButton.isHidden ? nil : primaryButton
        case .account: target = authMode == .createAccount ? displayNameField : emailField
        case .workspace: target = workspaceNameField
        }
        guard let target, let window else { return }
        DispatchQueue.main.async { [weak window] in window?.makeFirstResponder(target) }
    }

    func selectTier(_ tier: String) {
        selectedTier = tier
        for card in planCards { card.isSelected = card.tier == tier }
        refreshControls()
    }

    private func submitCredentials() {
        guard agreementsAccepted else { goTo(.agreements); return }
        let isSignup = authMode == .createAccount
        let workspaceName = trimmed(workspaceNameField)
        onSubmitCredentials?(CredentialsSubmission(
            mode: isSignup ? "signup" : "login",
            endpoint: endpoint,
            email: trimmed(emailField),
            password: currentPasswordValue,
            displayName: isSignup ? trimmed(displayNameField) : nil,
            workspaceName: isSignup && !workspaceName.isEmpty ? workspaceName : nil,
            tier: isSignup ? selectedTier : nil,
            acceptTerms: termsCheckbox.state == .on,
            acceptPrivacy: privacyCheckbox.state == .on,
            acceptTelemetry: telemetryCheckbox.state == .on
        ))
    }

    // MARK: - Actions

    @objc func primaryTriggered() {
        guard primaryButton.isEnabled, !primaryButton.isHidden else { return }
        switch step {
        case .welcome: goTo(.agreements)
        case .agreements: goTo(.account)
        case .account: if authMode == .createAccount { goTo(.workspace) } else { submitCredentials() }
        case .workspace: submitCredentials()
        case .browser: break
        }
    }

    @objc func backTriggered() {
        switch step {
        case .welcome: break
        case .agreements: goTo(.welcome)
        case .account: goTo(.agreements)
        case .workspace: goTo(.account)
        case .browser:
            setDeviceCodeWaiting(nil)
            onCancelDeviceLink?()
        }
    }

    @objc func fieldReturnPressed() { primaryTriggered() }

    @objc func googleSignInTriggered() {
        guard googleButton.isEnabled else { return }
        onStartGoogleSignIn?(endpoint)
    }

    @objc func browserLinkTriggered() {
        guard browserButton.isEnabled else { return }
        onStartBrowserDeviceLink?(endpoint)
    }

    @objc func reopenBrowserTriggered() {
        guard let url = deviceVerificationURL else { return }
        NSWorkspace.shared.open(url)
    }

    @objc func openCheckoutInBrowser() {
        let base = endpoint.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        guard let url = URL(string: "\(base)/account") else { return }
        NSWorkspace.shared.open(url)
    }

    @objc func switchToClassicPlan() {
        selectTier("solo")
    }

    @objc func openComparePricingInBrowser() {
        let base = endpoint.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        guard let url = URL(string: "\(base)/account") else { return }
        NSWorkspace.shared.open(url)
    }

    @objc func togglePasswordVisibility() {
        passwordVisible.toggle()
        if passwordVisible {
            plainPasswordField.stringValue = passwordField.stringValue
            passwordField.isHidden = true
            plainPasswordField.isHidden = false
            passwordToggleButton.image = NSImage(systemSymbolName: "eye.slash", accessibilityDescription: "Hide password")
            passwordToggleButton.setAccessibilityLabel("Hide password")
            window?.makeFirstResponder(plainPasswordField)
        } else {
            passwordField.stringValue = plainPasswordField.stringValue
            plainPasswordField.isHidden = true
            passwordField.isHidden = false
            passwordToggleButton.image = NSImage(systemSymbolName: "eye", accessibilityDescription: "Show password")
            passwordToggleButton.setAccessibilityLabel("Show password")
            window?.makeFirstResponder(passwordField)
        }
        refreshControls()
    }

    @objc func applyEmailSuggestion() {
        guard let suggestedEmail else { return }
        emailField.stringValue = suggestedEmail
        refreshControls()
    }

    static func makeGoogleGlyphImage() -> NSImage {
        let size = NSSize(width: 16, height: 16)
        let img = NSImage(size: size, flipped: false) { rect in
            let center = NSPoint(x: rect.midX, y: rect.midY)
            let radius: CGFloat = 6.2
            let strokeWidth: CGFloat = 2.6
            let arcs: [(CGFloat, CGFloat, NSColor)] = [
                (42, 148, NSColor(srgbRed: 0.92, green: 0.26, blue: 0.21, alpha: 1)),
                (148, 222, NSColor(srgbRed: 0.98, green: 0.74, blue: 0.02, alpha: 1)),
                (222, 318, NSColor(srgbRed: 0.20, green: 0.66, blue: 0.33, alpha: 1)),
                (318, 360, NSColor(srgbRed: 0.26, green: 0.52, blue: 0.96, alpha: 1)),
            ]
            for (start, end, color) in arcs {
                let arc = NSBezierPath()
                arc.appendArc(withCenter: center, radius: radius, startAngle: start, endAngle: end, clockwise: false)
                arc.lineWidth = strokeWidth
                color.setStroke()
                arc.stroke()
            }
            let bar = NSBezierPath()
            bar.move(to: NSPoint(x: center.x, y: center.y))
            bar.line(to: NSPoint(x: center.x + radius + strokeWidth * 0.45, y: center.y))
            bar.lineWidth = strokeWidth
            NSColor(srgbRed: 0.26, green: 0.52, blue: 0.96, alpha: 1).setStroke()
            bar.stroke()
            return true
        }
        img.isTemplate = false
        return img
    }

    @objc func modeChanged() {
        authMode = AuthMode(rawValue: modeControl.selectedSegment) ?? .signIn
        updateHeader()
        updateIndicators()
        refreshControls()
        focusFirstField()
    }

    @objc func consentChanged() { refreshControls() }

    @objc func textChanged(_ note: Notification) {
        if let sender = note.object as? NSTextField {
            if sender === passwordField {
                plainPasswordField.stringValue = passwordField.stringValue
            } else if sender === plainPasswordField {
                passwordField.stringValue = plainPasswordField.stringValue
            }
        }
        refreshControls()
    }

    @objc func toggleAgreementDetail(_ sender: NSButton) {
        guard let detail = agreementDetails[sender.tag] else { return }
        detail.isHidden.toggle()
        setLinkTitle(sender, detail.isHidden ? "Read full text" : "Hide full text")
    }

    @objc func copyDeviceCode() {
        guard let code = deviceUserCode, !code.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(code, forType: .string)
        copyCodeButton.title = "Copied"
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in self?.copyCodeButton.title = "Copy Code" }
    }
}
