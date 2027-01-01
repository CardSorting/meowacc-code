// [LAYER: UI]
import AppKit

extension OperationalGateView {

    // MARK: - Configuration

    func configureControls() {
        styleField(displayNameField, placeholder: "Ada Lovelace")
        styleField(emailField, placeholder: "you@company.dev")
        styleField(passwordField, placeholder: "Password")
        styleField(plainPasswordField, placeholder: "Password")
        styleField(workspaceNameField, placeholder: "Northstar Studio")
        displayNameField.identifier = .init("gate.displayName")
        emailField.identifier = .init("gate.email")
        passwordField.identifier = .init("gate.password")
        plainPasswordField.identifier = .init("gate.password.plain")
        workspaceNameField.identifier = .init("gate.workspaceName")
        emailField.contentType = .username
        passwordField.contentType = .password
        plainPasswordField.isHidden = true

        emailHintLabel.textColor = .systemOrange
        emailHintLabel.isHidden = true
        emailSuggestionButton.isBordered = false
        emailSuggestionButton.target = self
        emailSuggestionButton.action = #selector(applyEmailSuggestion)
        emailSuggestionButton.identifier = .init("gate.email.suggestion")
        emailSuggestionButton.isHidden = true

        passwordToggleButton.isBordered = false
        passwordToggleButton.image = NSImage(systemSymbolName: "eye", accessibilityDescription: "Show password")
        passwordToggleButton.contentTintColor = .secondaryLabelColor
        passwordToggleButton.target = self
        passwordToggleButton.action = #selector(togglePasswordVisibility)
        passwordToggleButton.identifier = .init("gate.password.toggle")
        passwordToggleButton.setAccessibilityLabel("Show password")
        passwordToggleButton.toolTip = "Show or hide password"

        capsLockLabel.textColor = .systemOrange
        capsLockLabel.isHidden = !NSEvent.modifierFlags.contains(.capsLock)

        modeControl.selectedSegment = AuthMode.signIn.rawValue
        modeControl.segmentDistribution = .fillEqually
        modeControl.controlSize = .large
        modeControl.target = self
        modeControl.action = #selector(modeChanged)
        modeControl.identifier = .init("gate.mode")

        for (index, box) in [termsCheckbox, privacyCheckbox, telemetryCheckbox].enumerated() {
            box.target = self
            box.action = #selector(consentChanged)
            box.font = .systemFont(ofSize: 13, weight: .medium)
            box.identifier = .init("gate.consent.\(index)")
        }

        googleButton.bezelStyle = .rounded
        googleButton.controlSize = .large
        googleButton.image = Self.makeGoogleGlyphImage()
        googleButton.imagePosition = .imageLeading
        googleButton.target = self
        googleButton.action = #selector(googleSignInTriggered)
        googleButton.identifier = .init("gate.google")

        browserButton.bezelStyle = .rounded
        browserButton.controlSize = .large
        browserButton.image = NSImage(systemSymbolName: "safari", accessibilityDescription: nil)
        browserButton.imagePosition = .imageLeading
        browserButton.target = self
        browserButton.action = #selector(browserLinkTriggered)
        browserButton.identifier = .init("gate.browser")

        reopenBrowserButton.bezelStyle = .rounded
        reopenBrowserButton.image = NSImage(systemSymbolName: "arrow.up.right.square", accessibilityDescription: nil)
        reopenBrowserButton.imagePosition = .imageLeading
        reopenBrowserButton.target = self
        reopenBrowserButton.action = #selector(reopenBrowserTriggered)
        reopenBrowserButton.identifier = .init("gate.reopenBrowser")
        reopenBrowserButton.isHidden = true

        copyCodeButton.bezelStyle = .rounded
        copyCodeButton.image = NSImage(systemSymbolName: "doc.on.doc", accessibilityDescription: nil)
        copyCodeButton.imagePosition = .imageLeading
        copyCodeButton.target = self
        copyCodeButton.action = #selector(copyDeviceCode)

        deviceCodeLabel.font = .monospacedSystemFont(ofSize: 34, weight: .semibold)
        deviceCodeLabel.alignment = .center
        deviceCodeLabel.isSelectable = true
        deviceCodeLabel.setAccessibilityLabel("Device verification code")

        for spinner in [footerSpinner, browserSpinner] {
            spinner.style = .spinning
            spinner.controlSize = .small
            spinner.isDisplayedWhenStopped = false
        }

        backButton.bezelStyle = .rounded
        backButton.controlSize = .large
        backButton.target = self
        backButton.action = #selector(backTriggered)
        backButton.identifier = .init("gate.back")

        primaryButton.bezelStyle = .rounded
        primaryButton.controlSize = .large
        primaryButton.bezelColor = .controlAccentColor
        primaryButton.keyEquivalent = "\r"
        primaryButton.target = self
        primaryButton.action = #selector(primaryTriggered)
        primaryButton.identifier = .init("gate.primary")
        primaryButton.widthAnchor.constraint(greaterThanOrEqualToConstant: 156).isActive = true

        // Status banner styling
        checkoutRecoveryButton.bezelStyle = .rounded
        checkoutRecoveryButton.controlSize = .small
        checkoutRecoveryButton.bezelColor = .controlAccentColor
        checkoutRecoveryButton.image = NSImage(systemSymbolName: "arrow.up.right.square", accessibilityDescription: nil)
        checkoutRecoveryButton.imagePosition = .imageLeading
        checkoutRecoveryButton.target = self
        checkoutRecoveryButton.action = #selector(openCheckoutInBrowser)
        checkoutRecoveryButton.identifier = .init("gate.checkoutRecovery")
        checkoutRecoveryButton.isHidden = true

        switchToClassicButton.bezelStyle = .rounded
        switchToClassicButton.controlSize = .small
        switchToClassicButton.target = self
        switchToClassicButton.action = #selector(switchToClassicPlan)
        switchToClassicButton.identifier = .init("gate.switchToClassic")
        switchToClassicButton.isHidden = true

        statusBanner.boxType = .custom
        statusBanner.cornerRadius = 10
        statusBanner.borderWidth = 1
        statusBanner.titlePosition = .noTitle
        statusBanner.translatesAutoresizingMaskIntoConstraints = false
        statusBanner.isHidden = true
        statusIcon.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 14, weight: .medium)
        statusIcon.translatesAutoresizingMaskIntoConstraints = false
        statusLabel.isSelectable = true
        let recoveryRow = JourneyStyle.stack([checkoutRecoveryButton, switchToClassicButton, NSView()], vertical: false, spacing: 8)
        let statusContent = JourneyStyle.stack([statusLabel, recoveryRow], spacing: 8)
        fillWidth(statusContent)
        let statusRow = JourneyStyle.stack([statusIcon, statusContent], vertical: false, spacing: 8)
        statusRow.alignment = .top
        statusBanner.addSubview(statusRow)
        JourneyStyle.pin(statusRow, to: statusBanner, inset: 12)
        statusIcon.widthAnchor.constraint(equalToConstant: 18).isActive = true
    }

    func styleField(_ field: NSTextField, placeholder: String) {
        field.placeholderString = placeholder
        field.controlSize = .large
        field.font = .systemFont(ofSize: 14)
        field.bezelStyle = .roundedBezel
        field.target = self
        field.action = #selector(fieldReturnPressed)
        (field.cell as? NSTextFieldCell)?.sendsActionOnEndEditing = false
        NotificationCenter.default.addObserver(self, selector: #selector(textChanged(_:)), name: NSControl.textDidChangeNotification, object: field)
    }

    func installCapsLockMonitor() {
        capsLockMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
            DispatchQueue.main.async {
                self?.capsLockLabel.isHidden = !event.modifierFlags.contains(.capsLock)
            }
            return event
        }
    }

    // MARK: - Layout

    func buildLayout() {
        let rail = NSVisualEffectView()
        rail.material = .sidebar
        rail.blendingMode = .behindWindow
        rail.state = .followsWindowActiveState
        rail.translatesAutoresizingMaskIntoConstraints = false
        buildRail(in: rail)

        let divider = NSBox()
        divider.boxType = .separator
        divider.translatesAutoresizingMaskIntoConstraints = false

        let pane = NSView()
        pane.translatesAutoresizingMaskIntoConstraints = false
        buildContentPane(in: pane)

        addSubview(rail)
        addSubview(divider)
        addSubview(pane)
        NSLayoutConstraint.activate([
            rail.leadingAnchor.constraint(equalTo: leadingAnchor),
            rail.topAnchor.constraint(equalTo: topAnchor),
            rail.bottomAnchor.constraint(equalTo: bottomAnchor),
            rail.widthAnchor.constraint(equalToConstant: 260),
            divider.leadingAnchor.constraint(equalTo: rail.trailingAnchor),
            divider.topAnchor.constraint(equalTo: topAnchor),
            divider.bottomAnchor.constraint(equalTo: bottomAnchor),
            divider.widthAnchor.constraint(equalToConstant: 1),
            pane.leadingAnchor.constraint(equalTo: divider.trailingAnchor),
            pane.trailingAnchor.constraint(equalTo: trailingAnchor),
            pane.topAnchor.constraint(equalTo: topAnchor),
            pane.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    func buildRail(in rail: NSView) {
        brandIconView.image = BrandAssets.welcomeMascot ?? BrandAssets.appIcon ?? NSImage(systemSymbolName: "shield.checkered", accessibilityDescription: nil)
        brandIconView.imageScaling = .scaleProportionallyUpOrDown
        brandIconView.setAccessibilityElement(false)
        brandIconView.widthAnchor.constraint(equalToConstant: 48).isActive = true
        brandIconView.heightAnchor.constraint(equalToConstant: 48).isActive = true
        let name = NSTextField(labelWithString: "MEOWACC")
        name.font = .systemFont(ofSize: 16, weight: .semibold)
        let tagline = NSTextField(labelWithString: "Account setup")
        tagline.font = .systemFont(ofSize: 12)
        tagline.textColor = .secondaryLabelColor
        let brand = JourneyStyle.stack([brandIconView, JourneyStyle.stack([name, tagline], spacing: 2)], vertical: false, spacing: 12)

        var rows: [NSView] = []
        for (step, title) in [(Step.welcome, "Welcome"), (.agreements, "Agreements"), (.account, "Account"), (.workspace, "Workspace")] {
            let image = NSImageView()
            image.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 17, weight: .regular)
            image.widthAnchor.constraint(equalToConstant: 22).isActive = true
            image.heightAnchor.constraint(equalToConstant: 22).isActive = true
            let label = NSTextField(labelWithString: title)
            label.font = .systemFont(ofSize: 13)
            let row = JourneyStyle.stack([image, label], vertical: false, spacing: 10)
            indicatorRows[step] = (row, image, label)
            rows.append(row)
        }
        let steps = JourneyStyle.stack(rows, spacing: 16)

        let lock = NSImageView(image: NSImage(systemSymbolName: "lock.fill", accessibilityDescription: nil) ?? NSImage())
        lock.contentTintColor = .secondaryLabelColor
        lock.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 11, weight: .regular)
        let privacyNote = NSTextField(labelWithString: "Your code stays on this Mac")
        privacyNote.font = .systemFont(ofSize: 11)
        privacyNote.textColor = .secondaryLabelColor
        let footer = JourneyStyle.stack([lock, privacyNote], vertical: false, spacing: 6)

        rail.addSubview(brand)
        rail.addSubview(steps)
        rail.addSubview(footer)
        NSLayoutConstraint.activate([
            brand.leadingAnchor.constraint(equalTo: rail.leadingAnchor, constant: 24),
            brand.trailingAnchor.constraint(lessThanOrEqualTo: rail.trailingAnchor, constant: -20),
            brand.topAnchor.constraint(equalTo: rail.topAnchor, constant: 28),
            steps.leadingAnchor.constraint(equalTo: rail.leadingAnchor, constant: 28),
            steps.trailingAnchor.constraint(lessThanOrEqualTo: rail.trailingAnchor, constant: -20),
            steps.topAnchor.constraint(equalTo: brand.bottomAnchor, constant: 40),
            footer.leadingAnchor.constraint(equalTo: rail.leadingAnchor, constant: 24),
            footer.trailingAnchor.constraint(lessThanOrEqualTo: rail.trailingAnchor, constant: -20),
            footer.topAnchor.constraint(greaterThanOrEqualTo: steps.bottomAnchor, constant: 24),
            footer.bottomAnchor.constraint(equalTo: rail.bottomAnchor, constant: -22),
        ])
    }

    func buildContentPane(in pane: NSView) {
        bodies = [
            .welcome: buildWelcomeBody(),
            .agreements: buildAgreementsBody(),
            .account: buildAccountBody(),
            .workspace: buildWorkspaceBody(),
            .browser: buildBrowserBody(),
        ]
        let bodyStack = JourneyStyle.stack([Step.welcome, .agreements, .account, .workspace, .browser].compactMap { bodies[$0] }, spacing: 0)
        fillWidth(bodyStack)

        let column = JourneyStyle.stack([titleLabel, subtitleLabel, statusBanner, bodyStack], spacing: 10)
        column.setCustomSpacing(24, after: subtitleLabel)
        column.setCustomSpacing(16, after: statusBanner)
        fillWidth(column)

        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        let document = GateFlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(column)
        scroll.documentView = document

        let preferredWidth = column.widthAnchor.constraint(equalToConstant: 540)
        // Below NSWindow's resize priority (500) so the reading column never blocks shrinking the window.
        preferredWidth.priority = NSLayoutConstraint.Priority(490)
        let centerY = column.centerYAnchor.constraint(equalTo: document.centerYAnchor)
        centerY.priority = .defaultLow
        let fitHeight = document.heightAnchor.constraint(equalTo: scroll.contentView.heightAnchor)
        fitHeight.priority = NSLayoutConstraint.Priority(NSLayoutConstraint.Priority.defaultLow.rawValue - 1)

        let footerRule = JourneyStyle.rule()
        footerRule.translatesAutoresizingMaskIntoConstraints = false
        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        footerHintLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let footer = JourneyStyle.stack([backButton, footerHintLabel, spacer, footerSpinner, primaryButton], vertical: false, spacing: 12)

        pane.addSubview(scroll)
        pane.addSubview(footerRule)
        pane.addSubview(footer)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: pane.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: pane.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: pane.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: footerRule.topAnchor),
            document.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
            document.heightAnchor.constraint(greaterThanOrEqualTo: scroll.contentView.heightAnchor),
            fitHeight,
            column.centerXAnchor.constraint(equalTo: document.centerXAnchor),
            preferredWidth,
            column.widthAnchor.constraint(lessThanOrEqualTo: document.widthAnchor, constant: -80),
            column.topAnchor.constraint(greaterThanOrEqualTo: document.topAnchor, constant: 36),
            column.bottomAnchor.constraint(lessThanOrEqualTo: document.bottomAnchor, constant: -36),
            centerY,
            footerRule.leadingAnchor.constraint(equalTo: pane.leadingAnchor),
            footerRule.trailingAnchor.constraint(equalTo: pane.trailingAnchor),
            footer.leadingAnchor.constraint(equalTo: pane.leadingAnchor, constant: 28),
            footer.trailingAnchor.constraint(equalTo: pane.trailingAnchor, constant: -28),
            footer.topAnchor.constraint(equalTo: footerRule.bottomAnchor, constant: 16),
            footer.bottomAnchor.constraint(equalTo: pane.bottomAnchor, constant: -16),
        ])
    }
}

/// Top-anchored scroll document so short steps center and long steps scroll from the top.
private final class GateFlippedView: NSView {
    override var isFlipped: Bool { true }
}
