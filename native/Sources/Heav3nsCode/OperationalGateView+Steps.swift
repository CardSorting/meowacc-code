// [LAYER: UI]
import AppKit

extension OperationalGateView {

    // MARK: - Step bodies

    func buildWelcomeBody() -> NSView {
        let features = [
            featureRow(symbol: "desktopcomputer", title: "Native macOS cockpit", detail: "Swift/AppKit speed, parallel Mac Pods, Agent Swarm, Projects, Bots, Window Overlay, and instant SHA-256 Rewind with 0% BYOK token markup."),
            featureRow(symbol: "lock.shield", title: "Private by design", detail: "Your source code, prompts, file paths, and API keys stay strictly on this Mac."),
            featureRow(symbol: "sparkles", title: "Open Access onboarding", detail: "Sign in with a free MEOW/ACC account to unlock the entire native studio immediately — no credit card or tier setup required."),
        ]
        let featureStack = JourneyStyle.stack(features, spacing: 20)
        fillWidth(featureStack)
        return featureStack
    }

    func buildAgreementsBody() -> NSView {
        agreementBoxes.removeAll()
        let cards = [
            agreementCard(
                tag: 0, symbol: "doc.text", title: "Terms of Service",
                summary: "Your access is tied to an authenticated MEOW/ACC workspace seat.",
                full: "Access to MEOWACC requires an authenticated MEOW/ACC account bound to an active workspace seat. Workspace seats and optional FinOps spend alerts are managed by your workspace owner in MEOW/ACC.",
                checkbox: termsCheckbox
            ),
            agreementCard(
                tag: 1, symbol: "lock.shield", title: "Privacy Policy",
                summary: "Source code, prompts, replies, file paths, shell commands, and API keys never leave this Mac.",
                full: "MEOWACC enforces a local structural privacy firewall before any bytes leave your Mac. Source code, prompts, assistant replies, file paths, shell commands, tool arguments, and API keys are never transmitted to MEOW/ACC.",
                checkbox: privacyCheckbox
            ),
            agreementCard(
                tag: 2, symbol: "chart.bar.xaxis", title: "Structural Telemetry",
                summary: "Zero-PII turn metrics — model, latency, cache hits, outcomes, and cost — power your team’s reports.",
                full: "To power Velocity Rankings, budget pacing, and signed quarterly accounting packets for your team, MEOWACC streams zero-PII structural turn metrics (model ID, latency waterfall, prompt cache hit rate, verified ship outcome, line counts, and metered USD), attributed only to your salted workspace seat hash.",
                checkbox: telemetryCheckbox
            ),
        ]
        let body = JourneyStyle.stack(cards, spacing: 14)
        fillWidth(body)
        return body
    }

    func buildAccountBody() -> NSView {
        // 1. Quick 1-click sign-in at top (mirrors Linear / Raycast / MEOW/ACC Web)
        let quickRow = JourneyStyle.stack([googleButton, browserButton], vertical: false, spacing: 10)
        quickRow.distribution = .fillEqually

        let leftRule = JourneyStyle.rule()
        let rightRule = JourneyStyle.rule()
        let dividerText = NSTextField(labelWithString: "or continue with email")
        dividerText.font = .systemFont(ofSize: 12, weight: .medium)
        dividerText.textColor = .secondaryLabelColor
        dividerText.setContentHuggingPriority(.required, for: .horizontal)
        let dividerRow = JourneyStyle.stack([leftRule, dividerText, rightRule], vertical: false, spacing: 12)
        dividerRow.alignment = .centerY
        leftRule.widthAnchor.constraint(equalTo: rightRule.widthAnchor).isActive = true

        // 2. Elevated native macOS form card for email credentials
        displayNameGroup = fieldGroup("Full name", displayNameField)

        let emailExtras = JourneyStyle.stack([emailHintLabel, emailSuggestionButton], spacing: 4)
        fillWidth(emailExtras, except: [emailSuggestionButton])
        let emailGroup = JourneyStyle.stack([JourneyStyle.label("Work email", size: 12, weight: .semibold), emailField, emailExtras], spacing: 6)
        fillWidth(emailGroup)

        // Password input + show/hide toggle + Caps Lock + live strength meter (Create Account)
        let passwordInputHost = NSView()
        passwordInputHost.translatesAutoresizingMaskIntoConstraints = false
        passwordField.translatesAutoresizingMaskIntoConstraints = false
        plainPasswordField.translatesAutoresizingMaskIntoConstraints = false
        passwordToggleButton.translatesAutoresizingMaskIntoConstraints = false
        passwordInputHost.addSubview(passwordField)
        passwordInputHost.addSubview(plainPasswordField)
        passwordInputHost.addSubview(passwordToggleButton)
        NSLayoutConstraint.activate([
            passwordField.leadingAnchor.constraint(equalTo: passwordInputHost.leadingAnchor),
            passwordField.trailingAnchor.constraint(equalTo: passwordInputHost.trailingAnchor),
            passwordField.topAnchor.constraint(equalTo: passwordInputHost.topAnchor),
            passwordField.bottomAnchor.constraint(equalTo: passwordInputHost.bottomAnchor),
            plainPasswordField.leadingAnchor.constraint(equalTo: passwordInputHost.leadingAnchor),
            plainPasswordField.trailingAnchor.constraint(equalTo: passwordInputHost.trailingAnchor),
            plainPasswordField.topAnchor.constraint(equalTo: passwordInputHost.topAnchor),
            plainPasswordField.bottomAnchor.constraint(equalTo: passwordInputHost.bottomAnchor),
            passwordToggleButton.trailingAnchor.constraint(equalTo: passwordInputHost.trailingAnchor, constant: -8),
            passwordToggleButton.centerYAnchor.constraint(equalTo: passwordInputHost.centerYAnchor),
            passwordToggleButton.widthAnchor.constraint(equalToConstant: 26),
            passwordToggleButton.heightAnchor.constraint(equalToConstant: 26),
        ])

        buildPasswordStrengthMeter()
        let passwordHeader = JourneyStyle.stack([
            JourneyStyle.label("Password", size: 12, weight: .semibold),
            NSView(),
            JourneyStyle.label("Minimum 8 characters", size: 11, secondary: true),
        ], vertical: false, spacing: 8)
        let passwordGroup = JourneyStyle.stack([passwordHeader, passwordInputHost, capsLockLabel, passwordMeterContainer], spacing: 6)
        fillWidth(passwordGroup)

        let formCard = NSBox()
        formCard.boxType = .custom
        formCard.cornerRadius = 12
        formCard.borderWidth = 1
        formCard.borderColor = .separatorColor
        formCard.fillColor = .controlBackgroundColor
        formCard.titlePosition = .noTitle
        formCard.translatesAutoresizingMaskIntoConstraints = false
        let formFields = JourneyStyle.stack([displayNameGroup, emailGroup, passwordGroup], spacing: 14)
        fillWidth(formFields)
        formCard.addSubview(formFields)
        JourneyStyle.pin(formFields, to: formCard, inset: 18)

        let body = JourneyStyle.stack([modeControl, quickRow, dividerRow, formCard], spacing: 14)
        body.setCustomSpacing(18, after: modeControl)
        fillWidth(body)
        return body
    }

    func buildPasswordStrengthMeter() {
        strengthBars.removeAll()
        requirementRows.removeAll()

        let barsStack = NSStackView()
        barsStack.orientation = .horizontal
        barsStack.distribution = .fillEqually
        barsStack.spacing = 6
        barsStack.translatesAutoresizingMaskIntoConstraints = false
        for _ in 0..<4 {
            let bar = NSBox()
            bar.boxType = .custom
            bar.cornerRadius = 2
            bar.borderWidth = 0
            bar.fillColor = .separatorColor
            bar.titlePosition = .noTitle
            bar.translatesAutoresizingMaskIntoConstraints = false
            bar.heightAnchor.constraint(equalToConstant: 4).isActive = true
            barsStack.addArrangedSubview(bar)
            strengthBars.append(bar)
        }

        let reqTitles = ["8+ characters", "Upper & lowercase", "Number or symbol"]
        var reqViews: [NSView] = []
        for title in reqTitles {
            let icon = NSImageView(image: NSImage(systemSymbolName: "circle", accessibilityDescription: nil) ?? NSImage())
            icon.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 11, weight: .medium)
            icon.contentTintColor = .tertiaryLabelColor
            let label = NSTextField(labelWithString: title)
            label.font = .systemFont(ofSize: 11.5, weight: .medium)
            label.textColor = .secondaryLabelColor
            requirementRows.append((icon, label))
            reqViews.append(JourneyStyle.stack([icon, label], vertical: false, spacing: 4))
        }
        let reqsRow = JourneyStyle.stack(reqViews + [NSView()], vertical: false, spacing: 14)

        passwordMeterContainer.orientation = .vertical
        passwordMeterContainer.alignment = .leading
        passwordMeterContainer.spacing = 8
        passwordMeterContainer.translatesAutoresizingMaskIntoConstraints = false
        passwordMeterContainer.addArrangedSubview(barsStack)
        passwordMeterContainer.addArrangedSubview(reqsRow)
        barsStack.widthAnchor.constraint(equalTo: passwordMeterContainer.widthAnchor).isActive = true
        reqsRow.widthAnchor.constraint(equalTo: passwordMeterContainer.widthAnchor).isActive = true
    }

    func buildWorkspaceBody() -> NSView {
        planCards = []
        let nameGroup = fieldGroup("Workspace name", workspaceNameField, hint: JourneyStyle.label("Shown to teammates in MEOW/ACC. You can rename it anytime.", size: 11, secondary: true))
        let note = JourneyStyle.label("Full Open Access: every MEOW/ACC account includes parallel Mac Pods, Agent Swarm, Projects, Bots, Window Overlay, and 0% BYOK token markup.", size: 12, secondary: true)
        note.maximumNumberOfLines = 3
        note.lineBreakMode = .byWordWrapping

        let body = JourneyStyle.stack([nameGroup, note], spacing: 14)
        fillWidth(body)
        return body
    }

    func buildBrowserBody() -> NSView {
        let codeBox = NSBox()
        codeBox.boxType = .custom
        codeBox.cornerRadius = 12
        codeBox.borderWidth = 1
        codeBox.borderColor = .separatorColor
        codeBox.fillColor = .textBackgroundColor
        codeBox.titlePosition = .noTitle
        codeBox.translatesAutoresizingMaskIntoConstraints = false
        deviceCodeLabel.translatesAutoresizingMaskIntoConstraints = false
        codeBox.addSubview(deviceCodeLabel)
        NSLayoutConstraint.activate([
            codeBox.heightAnchor.constraint(equalToConstant: 96),
            deviceCodeLabel.centerXAnchor.constraint(equalTo: codeBox.centerXAnchor),
            deviceCodeLabel.centerYAnchor.constraint(equalTo: codeBox.centerYAnchor),
        ])

        let waiting = JourneyStyle.label("Waiting for approval in your browser…", size: 13, secondary: true)
        let waitingRow = JourneyStyle.stack([browserSpinner, waiting], vertical: false, spacing: 8)
        let actionsRow = JourneyStyle.stack([waitingRow, NSView(), reopenBrowserButton, copyCodeButton], vertical: false, spacing: 8)

        let checklist = JourneyStyle.stack([
            numberedRow(1, "Check that the code in your browser matches the one above."),
            numberedRow(2, "Choose your workspace and confirm agreements in MEOW/ACC."),
            numberedRow(3, "Come back here — this window unlocks automatically."),
        ], spacing: 10)
        fillWidth(checklist)

        let body = JourneyStyle.stack([codeBox, actionsRow, checklist], spacing: 18)
        fillWidth(body)
        return body
    }

    // MARK: - Building blocks

    func fieldGroup(_ title: String, _ field: NSTextField, hint: NSTextField? = nil) -> NSStackView {
        var views: [NSView] = [JourneyStyle.label(title, size: 12, weight: .semibold), field]
        if let hint { views.append(hint) }
        let group = JourneyStyle.stack(views, spacing: 6)
        fillWidth(group)
        return group
    }

    func featureRow(symbol: String, title: String, detail: String) -> NSView {
        let row = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        let icon = NSImageView(image: NSImage(systemSymbolName: symbol, accessibilityDescription: nil) ?? NSImage())
        icon.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 20, weight: .regular)
        icon.contentTintColor = .controlAccentColor
        icon.translatesAutoresizingMaskIntoConstraints = false
        let text = JourneyStyle.stack([JourneyStyle.label(title, size: 15, weight: .semibold), JourneyStyle.label(detail, size: 13, secondary: true)], spacing: 3)
        fillWidth(text)
        row.addSubview(icon)
        row.addSubview(text)
        NSLayoutConstraint.activate([
            icon.leadingAnchor.constraint(equalTo: row.leadingAnchor),
            icon.topAnchor.constraint(equalTo: row.topAnchor, constant: 1),
            icon.widthAnchor.constraint(equalToConstant: 28),
            icon.bottomAnchor.constraint(lessThanOrEqualTo: row.bottomAnchor),
            text.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 14),
            text.trailingAnchor.constraint(equalTo: row.trailingAnchor),
            text.topAnchor.constraint(equalTo: row.topAnchor),
            text.bottomAnchor.constraint(equalTo: row.bottomAnchor),
        ])
        return row
    }

    func numberedRow(_ number: Int, _ text: String) -> NSView {
        let row = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        let icon = NSImageView(image: NSImage(systemSymbolName: "\(number).circle", accessibilityDescription: nil) ?? NSImage())
        icon.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 15, weight: .regular)
        icon.contentTintColor = .secondaryLabelColor
        icon.translatesAutoresizingMaskIntoConstraints = false
        let label = JourneyStyle.label(text, size: 13)
        label.translatesAutoresizingMaskIntoConstraints = false
        row.addSubview(icon)
        row.addSubview(label)
        NSLayoutConstraint.activate([
            icon.leadingAnchor.constraint(equalTo: row.leadingAnchor),
            icon.topAnchor.constraint(equalTo: row.topAnchor),
            icon.widthAnchor.constraint(equalToConstant: 22),
            icon.bottomAnchor.constraint(lessThanOrEqualTo: row.bottomAnchor),
            label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
            label.trailingAnchor.constraint(equalTo: row.trailingAnchor),
            label.topAnchor.constraint(equalTo: row.topAnchor, constant: 1),
            label.bottomAnchor.constraint(equalTo: row.bottomAnchor),
        ])
        return row
    }

    func agreementCard(tag: Int, symbol: String, title: String, summary: String, full: String, checkbox: NSButton) -> NSView {
        let box = NSBox()
        box.boxType = .custom
        box.cornerRadius = 10
        box.borderWidth = 1
        box.borderColor = .separatorColor
        box.fillColor = .controlBackgroundColor
        box.titlePosition = .noTitle
        box.translatesAutoresizingMaskIntoConstraints = false

        let icon = NSImageView(image: NSImage(systemSymbolName: symbol, accessibilityDescription: nil) ?? NSImage())
        icon.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 15, weight: .regular)
        icon.contentTintColor = .controlAccentColor
        let name = NSTextField(labelWithString: title)
        name.font = .systemFont(ofSize: 14, weight: .semibold)
        let badge = NSTextField(labelWithString: "v2026.12")
        badge.font = .monospacedSystemFont(ofSize: 11, weight: .medium)
        badge.textColor = .secondaryLabelColor
        let header = JourneyStyle.stack([icon, name, NSView(), badge], vertical: false, spacing: 8)

        let summaryLabel = JourneyStyle.label(summary, size: 13, secondary: true)
        let detail = JourneyStyle.label(full, size: 12)
        detail.isSelectable = true
        detail.isHidden = true
        agreementDetails[tag] = detail

        let toggle = NSButton(title: "", target: self, action: #selector(toggleAgreementDetail(_:)))
        toggle.tag = tag
        setLinkTitle(toggle, "Read full text")

        let inner = JourneyStyle.stack([header, summaryLabel, detail, toggle, JourneyStyle.rule(), checkbox], spacing: 10)
        fillWidth(inner, except: [toggle, checkbox])
        box.addSubview(inner)
        JourneyStyle.pin(inner, to: box, inset: 16)
        agreementBoxes.append((box, badge, checkbox))
        return box
    }

    func setLinkTitle(_ button: NSButton, _ title: String) {
        button.isBordered = false
        button.attributedTitle = NSAttributedString(string: title, attributes: [
            .foregroundColor: NSColor.linkColor,
            .font: NSFont.systemFont(ofSize: 12, weight: .medium),
        ])
        button.setAccessibilityLabel(title)
    }

    func fillWidth(_ stack: NSStackView, except: [NSView] = []) {
        for view in stack.arrangedSubviews where !except.contains(where: { $0 === view }) {
            view.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        }
    }
}

/// Selectable plan tile used on the Workspace step of account creation.
final class PlanOptionCard: NSBox {
    let tier: String
    let radio: NSButton
    var onSelect: ((String) -> Void)?
    var isSelected = false {
        didSet {
            radio.state = isSelected ? .on : .off
            borderColor = isSelected ? .controlAccentColor : .separatorColor
            borderWidth = isSelected ? 2 : 1
            fillColor = isSelected ? NSColor.controlAccentColor.withAlphaComponent(0.06) : .controlBackgroundColor
        }
    }

    init(tier: String, name: String, price: String, detail: String, badge: String?) {
        self.tier = tier
        radio = NSButton(radioButtonWithTitle: name, target: nil, action: nil)
        super.init(frame: .zero)
        boxType = .custom
        cornerRadius = 10
        borderWidth = 1
        borderColor = .separatorColor
        fillColor = .controlBackgroundColor
        titlePosition = .noTitle
        translatesAutoresizingMaskIntoConstraints = false

        radio.font = .systemFont(ofSize: 14, weight: .semibold)
        radio.target = self
        radio.action = #selector(radioClicked)
        radio.identifier = .init("gate.plan.\(tier)")

        var top: [NSView] = [radio]
        if let badge {
            let badgeLabel = NSTextField(labelWithString: badge)
            badgeLabel.font = .systemFont(ofSize: 10, weight: .bold)
            badgeLabel.textColor = .controlAccentColor
            top.append(badgeLabel)
        }
        let priceLabel = NSTextField(labelWithString: price)
        priceLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        priceLabel.textColor = .labelColor
        top += [NSView(), priceLabel]
        let topRow = JourneyStyle.stack(top, vertical: false, spacing: 8)

        let detailLabel = JourneyStyle.label(detail, size: 12, secondary: true)
        detailLabel.translatesAutoresizingMaskIntoConstraints = false

        addSubview(topRow)
        addSubview(detailLabel)
        NSLayoutConstraint.activate([
            topRow.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 14),
            topRow.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -14),
            topRow.topAnchor.constraint(equalTo: topAnchor, constant: 12),
            detailLabel.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 36),
            detailLabel.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -14),
            detailLabel.topAnchor.constraint(equalTo: topRow.bottomAnchor, constant: 4),
            detailLabel.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -12),
        ])
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    override func mouseDown(with event: NSEvent) {
        guard radio.isEnabled else { return }
        onSelect?(tier)
    }

    @objc private func radioClicked() { onSelect?(tier) }
}
