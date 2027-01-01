// [LAYER: UI]
import AppKit
import Foundation

/// Expanded Command & Hands-Free HUD content view with familiar macOS segmented navigation:
/// Operate (2-Row Control Header + Auto-Rolling Phase Stepper + Quick Chips + Voice/Steer Composer),
/// Vision (Live SCStream Feed + AX Tree + SoM), Safety (TCC + Zero-Trust Privacy Shield),
/// and Voice & Models (Provider/Profile/TTS/Dock). Secondary tabs live in `OverlayHUDPanels.swift`.
final class OverlayHUDContentView: NSView, NSTextFieldDelegate {
    var onCollapse: (() -> Void)?
    var onTogglePin: (() -> Void)?
    var onSelectTab: ((OverlayTab) -> Void)?
    var onSubmitInstruction: ((String) -> Void)?
    var onSteerActiveRun: ((String) -> Void)?
    var onToggleMic: (() -> Void)?
    var onToggleHandsFree: ((Bool) -> Void)?
    var onToggleHumanOverride: (() -> Void)?
    var onEmergencyStop: (() -> Void)?
    var onApprove: ((Bool) -> Void)?
    var onSelectControlMode: ((OverlayControlMode) -> Void)?
    var onSelectSpeedTier: ((OverlaySpeedTierOption) -> Void)?
    var onToggleLiveStream: ((Bool) -> Void)?
    var onToggleRecording: ((Bool) -> Void)?
    var onFfmpegScreenshot: (() -> Void)?
    var onClearAnnotations: (() -> Void)?
    var onSelectPosture: ((String) -> Void)?
    var onObserveNow: (() -> Void)?
    var onToggleSomBadges: ((Bool) -> Void)?
    var onUndoLast: (() -> Void)?
    var onOpenPermissionSettings: ((String) -> Void)?
    var onRefreshPermissions: (() -> Void)?
    var onToggleAutoOverride: ((Bool) -> Void)?
    var onToggleSensitiveGuard: ((Bool) -> Void)?
    var onToggleReticle: ((Bool) -> Void)?
    var onTogglePrivacyShield: ((Bool) -> Void)?
    var onShieldFrontApp: (() -> Void)?
    var onRemoveShieldedApp: ((String) -> Void)?
    var onHighlightVisionElement: ((ObservedUIElement) -> Void)?
    var onCopyVisionToken: ((String) -> Void)?
    var onSelectDeliveryMode: ((CuaDeliveryMode) -> Void)?
    var onSelectCursorMotionStyle: ((CuaMotionStyle) -> Void)?
    var onSelectFocusScreenMode: ((OverlayFocusScreenMode) -> Void)?
    var onToggleAutoShowExternal: ((Bool) -> Void)?
    var onVisionSearchChanged: ((String) -> Void)?
    var onCopyAuditTrace: (() -> Void)?
    var onStorageAction: ((String) -> Void)?
    var onQueueAction: ((String) -> Void)?
    var onQuickAction: ((String) -> Void)?
    var onPhaseAction: ((String) -> Void)?
    var onSelectModel: ((String, String) -> Void)?
    var onSelectReasoningEffort: ((String) -> Void)?
    var onSelectVisionDetail: ((String) -> Void)?
    var onSelectProfile: ((String) -> Void)?
    var onToggleTts: ((Bool) -> Void)?
    var onSelectAnchorEdge: ((OverlayAnchorEdge) -> Void)?
    var onSelectKeyProvider: ((String) -> Void)?
    var onSaveApiKey: ((String, String) -> Void)?
    var onClearApiKey: ((String) -> Void)?
    var onVerifyApiKey: ((String, String?) -> Void)?
    var onOpenApiKeyDashboard: ((String) -> Void)?
    var onActivateKeyProvider: ((String) -> Void)?
    var onOpenApiKeySettings: (() -> Void)?
    var onCodexSignIn: (() -> Void)?
    var onCodexSwitchAccount: ((String) -> Void)?
    var onCodexToggleAutoSwitch: ((Bool) -> Void)?
    var onCodexSignOut: (() -> Void)?
    var onCodexActivate: (() -> Void)?
    var onClaudeImportCli: (() -> Void)?
    var onClaudePasteToken: (() -> Void)?
    var onClaudeActivate: (() -> Void)?

    // Header (2-row breathable layout)
    let targetAppBadge = NSTextField(labelWithString: "Desktop")
    let liveStreamDot = NSView()
    let controlModeControl = NSSegmentedControl(labels: OverlayControlMode.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    let speedTierControl = NSSegmentedControl(labels: OverlaySpeedTierOption.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    let handsFreeButton = NSButton(title: "Hands-Free", target: nil, action: nil)
    let pinButton = NSButton()
    let collapseButton = NSButton()
    var isCurrentlyRunning: Bool = false

    // Tabs
    let tabControl = NSSegmentedControl(labels: OverlayTab.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    let tabContainer = NSView()

    // Tab 0: Operate
    let operateView = NSView()
    let alertBanner = OverlayAlertBannerView()
    let missingKeyCard = NSView()
    let missingKeyLabel = NSTextField(labelWithString: "Add your OpenAI API key to run GPT-6.3 Astra.")
    let overrideBannerCard = NSView()
    let overrideBannerLabel = NSTextField(labelWithString: "You have control — agent paused.")
    let approvalCard = NSView()
    let approvalTitle = NSTextField(labelWithString: "Approval Required")
    let approvalBody = NSTextField(wrappingLabelWithString: "")
    let phaseCard = NSView()
    let phaseTitleLabel = NSTextField(labelWithString: "")
    let phaseProgressBar = NSProgressIndicator()
    let phaseStepsLabel = NSTextField(labelWithString: "")
    let quickChipsRow = NSStackView()
    let transcriptScroll = NSScrollView()
    let transcriptStack = NSStackView()
    let composerField = NSTextField()
    let micComposerButton = NSButton()
    let sendButton = NSButton(title: "Send", target: nil, action: nil)
    let stopRunButton = NSButton(title: "Stop", target: nil, action: nil)

    // Secondary Tabs (built in OverlayHUDPanels.swift)
    let visionView = NSView()
    let visionSummaryLabel = NSTextField(wrappingLabelWithString: "Click Observe Now or start Live Feed to inspect the active macOS app.")
    let visionScreenshotView = NSImageView()
    let liveStreamButton = NSButton(title: "Live Feed", target: nil, action: nil)
    let recordButton = NSButton(title: "Rec MP4", target: nil, action: nil)
    let somToggle = NSButton(checkboxWithTitle: "Show Set-of-Marks badges on screen", target: nil, action: nil)
    let visionSearchField = NSSearchField()
    let visionListText = NSTextView()
    var lastFilteredVisionElements: [(token: String, element: ObservedUIElement)] = []

    let safetyView = NSView()
    let hs27GuardLabel = NSTextField(labelWithString: "HS-27 Guard: Standby")
    let shieldedAppPopup = NSPopUpButton()
    let deliveryModePopup = NSPopUpButton()
    let cursorMotionPopup = NSPopUpButton()
    let focusScreenModePopup = NSPopUpButton()
    let autoShowExternalCheck = NSButton(checkboxWithTitle: "Auto-show Focus Aura & Control Pill when MCP / CLI agents run", target: nil, action: nil)
    var permLabels = [String: NSTextField]()
    let autoOverrideCheck = NSButton(checkboxWithTitle: "Auto-pause when I move the mouse or press a key (Human Override)", target: nil, action: nil)
    let sensitiveGuardCheck = NSButton(checkboxWithTitle: "Require approval for vaults, password fields, sends & checkouts", target: nil, action: nil)
    let reticleCheck = NSButton(checkboxWithTitle: "Show visual tutor graphics, AI cursor & active edge rim", target: nil, action: nil)
    let privacyShieldCheck = NSButton(checkboxWithTitle: "Zero-Trust Privacy Shield (OS-exclude vaults from ScreenCaptureKit)", target: nil, action: nil)
    let shieldedAppsLabel = NSTextField(wrappingLabelWithString: "")
    let storageSummaryLabel = NSTextField(labelWithString: "Vault: healthy")
    let queueSummaryLabel = NSTextField(labelWithString: "BroccoliQ: healthy · W:0 A:0 D:0 F:0 C:0")

    let settingsView = NSView()
    let activeAuthRouteLabel = NSTextField(labelWithString: "Active Route: OpenAI API Key")
    let activeAuthIsolationLabel = NSTextField(labelWithString: "")
    let codexStatusDot = NSView()
    let codexStatusLabel = NSTextField(labelWithString: "Not signed in")
    let codexAccountPopup = NSPopUpButton()
    let codexSignInButton = NSButton(title: "Sign in with ChatGPT", target: nil, action: nil)
    let codexUseButton = NSButton(title: "Use Codex", target: nil, action: nil)
    let codexSignOutButton = NSButton(title: "Sign Out", target: nil, action: nil)
    let codexAutoSwitchCheck = NSButton(checkboxWithTitle: "Auto-switch ChatGPT account when usage limit is reached", target: nil, action: nil)
    let codexFeedbackLabel = NSTextField(wrappingLabelWithString: "")
    let claudeStatusDot = NSView()
    let claudeStatusLabel = NSTextField(labelWithString: "Not Connected")
    let claudeUseButton = NSButton(title: "Use Claude", target: nil, action: nil)
    let claudeFeedbackLabel = NSTextField(wrappingLabelWithString: "")
    let xaiAuthSection = OverlayXaiAuthSection()
    var codexAccountsCache: [ChatGPTAccount] = []
    let keyProviderPopup = NSPopUpButton()
    let keyStatusDot = NSView()
    let keyStatusBadge = NSTextField(labelWithString: "Checking…")
    let apiKeySecureField = NSSecureTextField()
    let apiKeyPlainField = NSTextField()
    let apiKeyRevealButton = NSButton()
    let apiKeySaveButton = NSButton(title: "Save Key", target: nil, action: nil)
    let apiKeyUseButton = NSButton(title: "Use Provider", target: nil, action: nil)
    let apiKeyTestButton = NSButton(title: "Test Key", target: nil, action: nil)
    let apiKeyClearButton = NSButton(title: "Clear", target: nil, action: nil)
    let apiKeyFeedbackLabel = NSTextField(wrappingLabelWithString: "")
    var isApiKeyRevealed: Bool = false
    let profilePopup = NSPopUpButton()
    let modelProviderPopup = NSPopUpButton()
    let modelPopup = NSPopUpButton()
    var scopedProviderIds: [String] = []
    var scopedModelOptions: [OverlayModelOption] = []
    let reasoningControl = NSSegmentedControl(labels: ["Low", "Med", "High", "XHigh"], trackingMode: .selectOne, target: nil, action: nil)
    let visionDetailControl = NSSegmentedControl(labels: ["Original (Astra)", "High", "Auto"], trackingMode: .selectOne, target: nil, action: nil)
    let ttsCheck = NSButton(checkboxWithTitle: "Read agent responses aloud (Text-to-Speech)", target: nil, action: nil)
    let anchorPopup = NSPopUpButton()
    let telemetryFooter = NSTextField(labelWithString: "")
    var modelOptions: [OverlayModelOption] = []
    var activeTabConstraints: [NSLayoutConstraint] = []
    var mountedTab: OverlayTab? = nil
    var lastTranscriptSignature: String = ""
    var lastVisionSceneSignature: String = ""
    var lastVisionScreenshotId: ObjectIdentifier? = nil
    private var commandHistory: [String] = []
    private var historyIndex: Int? = nil
    private var draftBeforeHistory: String = ""

    static let reasoningSlugs = ["low", "medium", "high", "xhigh"]
    static let visionDetailSlugs = ["original", "high", "auto"]
    static let profilePairs: [(id: String, label: String)] = [
        ("computer-use-operator", "Computer Use Operator (Default)"),
        ("hands-free-copilot", "Hands-Free Voice Copilot"),
        ("guarded-observer", "Guarded Desktop Observer (Read-Only)")
    ]

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        buildUI()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) not supported") }

    func focusComposer() {
        window?.makeFirstResponder(composerField)
    }

    /// Exposed for unit testing: returns the number of mounted tab views inside `tabContainer` (always 1).
    var mountedTabCount: Int { tabContainer.subviews.count }

    private func buildUI() {
        let header = buildHeader()
        tabControl.segmentStyle = .rounded
        tabControl.controlSize = .regular
        tabControl.selectedSegment = 0
        tabControl.target = self
        tabControl.action = #selector(handleTabChange)

        buildOperateTab()
        buildVisionTab()
        buildSafetyTab()
        buildSettingsTab()

        tabContainer.translatesAutoresizingMaskIntoConstraints = false
        mountActiveTab(.operate)

        telemetryFooter.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        telemetryFooter.textColor = .tertiaryLabelColor
        telemetryFooter.lineBreakMode = .byTruncatingTail

        let root = NSStackView(views: [header, tabControl, tabContainer, telemetryFooter])
        root.orientation = .vertical
        root.alignment = .leading
        root.spacing = 8
        root.edgeInsets = NSEdgeInsets(top: 11, left: 14, bottom: 9, right: 14)
        root.translatesAutoresizingMaskIntoConstraints = false
        addSubview(root)
        NSLayoutConstraint.activate([
            root.leadingAnchor.constraint(equalTo: leadingAnchor),
            root.trailingAnchor.constraint(equalTo: trailingAnchor),
            root.topAnchor.constraint(equalTo: topAnchor),
            root.bottomAnchor.constraint(equalTo: bottomAnchor),
            header.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -28),
            tabControl.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -28),
            tabContainer.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -28),
            telemetryFooter.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -28)
        ])
    }

    /// Breathable 2-row Control-Center / Raycast header:
    /// Row 1: Target App Badge + Live dot · Hands-Free · Pin · Collapse
    /// Row 2: [Act | Guide | Confirm] · [Fastest | Balanced | Deep Astra]
    private func buildHeader() -> NSView {
        liveStreamDot.wantsLayer = true
        liveStreamDot.layer?.cornerRadius = 4
        liveStreamDot.layer?.backgroundColor = NSColor.systemGreen.cgColor
        liveStreamDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            liveStreamDot.widthAnchor.constraint(equalToConstant: 8),
            liveStreamDot.heightAnchor.constraint(equalToConstant: 8)
        ])

        targetAppBadge.font = NSFont.systemFont(ofSize: 13, weight: .semibold)
        targetAppBadge.textColor = .labelColor
        targetAppBadge.lineBreakMode = .byTruncatingTail

        handsFreeButton.bezelStyle = .rounded
        handsFreeButton.controlSize = .small
        handsFreeButton.setButtonType(.pushOnPushOff)
        handsFreeButton.image = NSImage(systemSymbolName: "waveform", accessibilityDescription: "Hands-Free")
        handsFreeButton.imagePosition = .imageLeading
        handsFreeButton.target = self
        handsFreeButton.action = #selector(handleHandsFreeToggle)

        pinButton.isBordered = false
        pinButton.image = NSImage(systemSymbolName: "pin", accessibilityDescription: "Pin Open")
        pinButton.toolTip = "Keep HUD pinned open"
        pinButton.setAccessibilityTitle("Pin HUD Open")
        pinButton.setAccessibilityLabel("Pin HUD Open")
        pinButton.target = self
        pinButton.action = #selector(handlePin)

        collapseButton.isBordered = false
        collapseButton.image = NSImage(systemSymbolName: "chevron.up", accessibilityDescription: "Collapse to Pill")
        collapseButton.toolTip = "Collapse to Ambient Pill (Esc)"
        collapseButton.setAccessibilityTitle("Collapse to Pill")
        collapseButton.setAccessibilityLabel("Collapse to Pill")
        collapseButton.target = self
        collapseButton.action = #selector(handleCollapse)

        let topSpacer = NSView()
        topSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let topRow = NSStackView(views: [liveStreamDot, targetAppBadge, topSpacer, handsFreeButton, pinButton, collapseButton])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.spacing = 7

        controlModeControl.controlSize = .small
        controlModeControl.selectedSegment = 0
        controlModeControl.toolTip = "Act: direct control · Guide: visual circles/arrows only · Confirm: ask before every action (⌘M)"
        controlModeControl.target = self
        controlModeControl.action = #selector(handleControlModeChange)

        speedTierControl.controlSize = .small
        speedTierControl.selectedSegment = 1
        speedTierControl.toolTip = "Speed & intelligence tier (Fastest 4 FPS · Balanced 2 FPS · Deep Astra xhigh)"
        speedTierControl.target = self
        speedTierControl.action = #selector(handleSpeedTierChange)

        let modeSpacer = NSView()
        modeSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let controlRow = NSStackView(views: [controlModeControl, modeSpacer, speedTierControl])
        controlRow.orientation = .horizontal
        controlRow.alignment = .centerY
        controlRow.spacing = 8

        let container = NSStackView(views: [topRow, controlRow])
        container.orientation = .vertical
        container.alignment = .leading
        container.spacing = 6
        NSLayoutConstraint.activate([
            topRow.widthAnchor.constraint(equalTo: container.widthAnchor),
            controlRow.widthAnchor.constraint(equalTo: container.widthAnchor)
        ])
        return container
    }

    private func buildOperateTab() {
        // Missing-Key Call-to-Action Card (1-click jump to Settings -> OpenAI API Key)
        missingKeyCard.wantsLayer = true
        missingKeyCard.layer?.cornerRadius = 9
        missingKeyCard.layer?.backgroundColor = NSColor.systemOrange.withAlphaComponent(0.11).cgColor
        missingKeyCard.layer?.borderColor = NSColor.systemOrange.withAlphaComponent(0.36).cgColor
        missingKeyCard.layer?.borderWidth = 1
        missingKeyCard.isHidden = true

        missingKeyLabel.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
        missingKeyLabel.textColor = .labelColor
        missingKeyLabel.lineBreakMode = .byTruncatingTail
        let codexCtaBtn = NSButton(title: "Sign in Codex", target: self, action: #selector(handleCodexSignIn))
        codexCtaBtn.bezelStyle = .rounded; codexCtaBtn.controlSize = .small
        let addKeyBtn = NSButton(title: "API Keys →", target: self, action: #selector(handleOpenApiKeySettings))
        addKeyBtn.bezelStyle = .rounded; addKeyBtn.controlSize = .small
        let mkSpacer = NSView(); mkSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let mkRow = NSStackView(views: [missingKeyLabel, mkSpacer, codexCtaBtn, addKeyBtn])
        mkRow.orientation = .horizontal; mkRow.alignment = .centerY; mkRow.spacing = 8
        mkRow.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        mkRow.translatesAutoresizingMaskIntoConstraints = false
        missingKeyCard.addSubview(mkRow)
        NSLayoutConstraint.activate([
            mkRow.leadingAnchor.constraint(equalTo: missingKeyCard.leadingAnchor),
            mkRow.trailingAnchor.constraint(equalTo: missingKeyCard.trailingAnchor),
            mkRow.topAnchor.constraint(equalTo: missingKeyCard.topAnchor),
            mkRow.bottomAnchor.constraint(equalTo: missingKeyCard.bottomAnchor)
        ])

        // Human Override Control Banner (Chrome Remote Desktop / macOS Screen Sharing pattern)
        overrideBannerCard.wantsLayer = true
        overrideBannerCard.layer?.cornerRadius = 9
        overrideBannerCard.layer?.backgroundColor = NSColor.systemIndigo.withAlphaComponent(0.14).cgColor
        overrideBannerCard.layer?.borderColor = NSColor.systemIndigo.withAlphaComponent(0.42).cgColor
        overrideBannerCard.layer?.borderWidth = 1
        overrideBannerCard.isHidden = true

        overrideBannerLabel.font = NSFont.systemFont(ofSize: 11.5, weight: .semibold)
        overrideBannerLabel.textColor = .labelColor
        overrideBannerLabel.lineBreakMode = .byTruncatingTail
        let resumeBtn = NSButton(title: "Resume Agent", target: self, action: #selector(handleResumeOverride))
        resumeBtn.bezelStyle = .rounded; resumeBtn.controlSize = .small
        let ovSpacer = NSView(); ovSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let ovRow = NSStackView(views: [overrideBannerLabel, ovSpacer, resumeBtn])
        ovRow.orientation = .horizontal; ovRow.alignment = .centerY; ovRow.spacing = 8
        ovRow.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        ovRow.translatesAutoresizingMaskIntoConstraints = false
        overrideBannerCard.addSubview(ovRow)
        NSLayoutConstraint.activate([
            ovRow.leadingAnchor.constraint(equalTo: overrideBannerCard.leadingAnchor),
            ovRow.trailingAnchor.constraint(equalTo: overrideBannerCard.trailingAnchor),
            ovRow.topAnchor.constraint(equalTo: overrideBannerCard.topAnchor),
            ovRow.bottomAnchor.constraint(equalTo: overrideBannerCard.bottomAnchor)
        ])

        // Inline Approval Card
        approvalCard.wantsLayer = true
        approvalCard.layer?.cornerRadius = 10
        approvalCard.layer?.backgroundColor = NSColor.systemOrange.withAlphaComponent(0.14).cgColor
        approvalCard.layer?.borderColor = NSColor.systemOrange.withAlphaComponent(0.45).cgColor
        approvalCard.layer?.borderWidth = 1
        approvalCard.isHidden = true

        approvalTitle.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        approvalTitle.textColor = .systemOrange
        approvalBody.font = NSFont.systemFont(ofSize: 12)
        approvalBody.textColor = .labelColor

        let allowBtn = NSButton(title: "Allow Once (⌘⏎)", target: self, action: #selector(handleAllowOnce))
        allowBtn.bezelStyle = .rounded; allowBtn.controlSize = .small
        let denyBtn = NSButton(title: "Deny (⌘⌫)", target: self, action: #selector(handleDenyApproval))
        denyBtn.bezelStyle = .rounded; denyBtn.controlSize = .small
        let appButtons = NSStackView(views: [allowBtn, denyBtn])
        appButtons.orientation = .horizontal; appButtons.spacing = 6

        let appStack = NSStackView(views: [approvalTitle, approvalBody, appButtons])
        appStack.orientation = .vertical; appStack.alignment = .leading; appStack.spacing = 4
        appStack.edgeInsets = NSEdgeInsets(top: 8, left: 10, bottom: 8, right: 10)
        appStack.translatesAutoresizingMaskIntoConstraints = false
        approvalCard.addSubview(appStack)
        NSLayoutConstraint.activate([
            appStack.leadingAnchor.constraint(equalTo: approvalCard.leadingAnchor),
            appStack.trailingAnchor.constraint(equalTo: approvalCard.trailingAnchor),
            appStack.topAnchor.constraint(equalTo: approvalCard.topAnchor),
            appStack.bottomAnchor.constraint(equalTo: approvalCard.bottomAnchor)
        ])

        // Auto-Rolling Phase Stepper Card
        phaseCard.wantsLayer = true
        phaseCard.layer?.cornerRadius = 9
        phaseCard.layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.10).cgColor
        phaseCard.layer?.borderColor = NSColor.controlAccentColor.withAlphaComponent(0.32).cgColor
        phaseCard.layer?.borderWidth = 1
        phaseCard.isHidden = true

        phaseTitleLabel.font = NSFont.systemFont(ofSize: 11.5, weight: .semibold)
        phaseTitleLabel.textColor = .labelColor
        phaseTitleLabel.lineBreakMode = .byTruncatingTail
        phaseStepsLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        phaseStepsLabel.textColor = .secondaryLabelColor
        phaseStepsLabel.lineBreakMode = .byTruncatingTail

        phaseProgressBar.isIndeterminate = false
        phaseProgressBar.minValue = 0
        phaseProgressBar.maxValue = 100
        phaseProgressBar.controlSize = .small

        let verBtn = NSButton(title: "Verify", target: self, action: #selector(handlePhaseVerify))
        verBtn.bezelStyle = .rounded; verBtn.controlSize = .mini
        let advBtn = NSButton(title: "Next", target: self, action: #selector(handlePhaseAdvance))
        advBtn.bezelStyle = .rounded; advBtn.controlSize = .mini
        let retryBtn = NSButton(title: "Retry", target: self, action: #selector(handlePhaseRetry))
        retryBtn.bezelStyle = .rounded; retryBtn.controlSize = .mini
        let skipBtn = NSButton(title: "Skip", target: self, action: #selector(handlePhaseSkip))
        skipBtn.bezelStyle = .rounded; skipBtn.controlSize = .mini
        let backBtn = NSButton(title: "Rollback", target: self, action: #selector(handlePhaseRollback))
        backBtn.bezelStyle = .rounded; backBtn.controlSize = .mini
        let resetBtn = NSButton(title: "Clear", target: self, action: #selector(handlePhaseReset))
        resetBtn.bezelStyle = .rounded; resetBtn.controlSize = .mini
        let pSpacer = NSView(); pSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let pTop = NSStackView(views: [phaseTitleLabel, pSpacer, verBtn, advBtn, retryBtn, skipBtn, backBtn, resetBtn])
        pTop.orientation = .horizontal; pTop.alignment = .centerY; pTop.spacing = 4

        let pStack = NSStackView(views: [pTop, phaseProgressBar, phaseStepsLabel])
        pStack.orientation = .vertical; pStack.alignment = .leading; pStack.spacing = 3
        pStack.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        pStack.translatesAutoresizingMaskIntoConstraints = false
        phaseCard.addSubview(pStack)
        NSLayoutConstraint.activate([
            pStack.leadingAnchor.constraint(equalTo: phaseCard.leadingAnchor),
            pStack.trailingAnchor.constraint(equalTo: phaseCard.trailingAnchor),
            pStack.topAnchor.constraint(equalTo: phaseCard.topAnchor),
            pStack.bottomAnchor.constraint(equalTo: phaseCard.bottomAnchor),
            pTop.widthAnchor.constraint(equalTo: pStack.widthAnchor, constant: -20),
            phaseProgressBar.widthAnchor.constraint(equalTo: pStack.widthAnchor, constant: -20)
        ])

        // Transcript Scroll
        transcriptStack.orientation = .vertical
        transcriptStack.alignment = .leading
        transcriptStack.spacing = 8
        transcriptStack.edgeInsets = NSEdgeInsets(top: 6, left: 4, bottom: 6, right: 4)
        transcriptStack.translatesAutoresizingMaskIntoConstraints = false

        let docView = FlippedDocumentView()
        docView.translatesAutoresizingMaskIntoConstraints = false
        docView.addSubview(transcriptStack)
        NSLayoutConstraint.activate([
            transcriptStack.leadingAnchor.constraint(equalTo: docView.leadingAnchor),
            transcriptStack.trailingAnchor.constraint(equalTo: docView.trailingAnchor),
            transcriptStack.topAnchor.constraint(equalTo: docView.topAnchor),
            transcriptStack.bottomAnchor.constraint(equalTo: docView.bottomAnchor)
        ])
        transcriptScroll.documentView = docView
        transcriptScroll.hasVerticalScroller = true
        transcriptScroll.drawsBackground = false
        transcriptScroll.borderType = .noBorder
        docView.widthAnchor.constraint(equalTo: transcriptScroll.contentView.widthAnchor).isActive = true

        // Quick-Action Command Chips (1-click Raycast/Cursor ergonomics)
        let chipGuide = makeQuickChip(title: "Guide Me", symbol: "scope", id: "guide_me")
        let chipObserve = makeQuickChip(title: "Observe Screen", symbol: "eye", id: "observe")
        let chipPlan = makeQuickChip(title: "Auto-Roll Plan", symbol: "checklist", id: "auto_roll_plan")
        quickChipsRow.setViews([chipGuide, chipObserve, chipPlan], in: .leading)
        quickChipsRow.orientation = .horizontal
        quickChipsRow.spacing = 6

        // Composer Row
        composerField.placeholderString = "Tell HEAV3NS-OVER what to do on your Mac, or press ⌥V to speak…"
        composerField.font = NSFont.systemFont(ofSize: 13)
        composerField.bezelStyle = .roundedBezel
        composerField.delegate = self

        micComposerButton.isBordered = false
        micComposerButton.image = NSImage(systemSymbolName: "mic.fill", accessibilityDescription: "Voice Dictation")
        micComposerButton.toolTip = "Voice Dictation (⌥V)"
        micComposerButton.setAccessibilityTitle("Voice Dictation")
        micComposerButton.setAccessibilityLabel("Voice Dictation")
        micComposerButton.target = self
        micComposerButton.action = #selector(handleMic)

        sendButton.bezelStyle = .rounded; sendButton.keyEquivalent = "\r"
        sendButton.target = self; sendButton.action = #selector(handleSend)
        stopRunButton.bezelStyle = .rounded; stopRunButton.contentTintColor = .systemRed
        stopRunButton.target = self; stopRunButton.action = #selector(handleStop)
        stopRunButton.isHidden = true

        let composerRow = NSStackView(views: [composerField, micComposerButton, sendButton, stopRunButton])
        composerRow.orientation = .horizontal; composerRow.alignment = .centerY; composerRow.spacing = 6

        let stack = NSStackView(views: [alertBanner, missingKeyCard, overrideBannerCard, approvalCard, phaseCard, transcriptScroll, quickChipsRow, composerRow])
        stack.orientation = .vertical; stack.alignment = .leading; stack.spacing = 7
        stack.translatesAutoresizingMaskIntoConstraints = false
        operateView.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: operateView.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: operateView.trailingAnchor),
            stack.topAnchor.constraint(equalTo: operateView.topAnchor),
            stack.bottomAnchor.constraint(equalTo: operateView.bottomAnchor),
            alertBanner.widthAnchor.constraint(equalTo: stack.widthAnchor),
            missingKeyCard.widthAnchor.constraint(equalTo: stack.widthAnchor),
            overrideBannerCard.widthAnchor.constraint(equalTo: stack.widthAnchor),
            approvalCard.widthAnchor.constraint(equalTo: stack.widthAnchor),
            phaseCard.widthAnchor.constraint(equalTo: stack.widthAnchor),
            transcriptScroll.widthAnchor.constraint(equalTo: stack.widthAnchor),
            composerRow.widthAnchor.constraint(equalTo: stack.widthAnchor)
        ])
    }

    private func makeQuickChip(title: String, symbol: String, id: String) -> NSButton {
        let btn = NSButton(title: title, target: self, action: #selector(handleQuickChip(_:)))
        btn.identifier = NSUserInterfaceItemIdentifier(id)
        btn.bezelStyle = .rounded
        btn.controlSize = .small
        btn.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
        btn.imagePosition = .imageLeading
        return btn
    }

    func apply(state: OverlayStateStore) {
        if let scene = state.latestScene {
            let revTag = state.latestUiTreeRevision > 0 ? " · Rev #\(state.latestUiTreeRevision)" : ""
            targetAppBadge.stringValue = scene.windowTitle.isEmpty || scene.windowTitle == scene.appName
                ? "\(scene.appName)\(revTag)"
                : "\(scene.appName) · \(String(scene.windowTitle.prefix(28)))\(revTag)"
        } else {
            targetAppBadge.stringValue = state.isRuntimeConnected ? "Desktop Ready" : state.connectionStatus
        }
        liveStreamDot.layer?.backgroundColor = (state.isLiveScreenStreaming ? NSColor.systemGreen : (state.isRuntimeConnected ? NSColor.controlAccentColor : NSColor.tertiaryLabelColor)).cgColor

        controlModeControl.selectedSegment = state.controlMode.rawValue
        if let sIdx = OverlaySpeedTierOption.allCases.firstIndex(of: state.speedTier) {
            speedTierControl.selectedSegment = sIdx
        }
        isCurrentlyRunning = state.isAgentRunning
        handsFreeButton.state = state.handsFreeEnabled ? .on : .off
        sendButton.title = state.isAgentRunning ? "Steer" : "Send"
        composerField.placeholderString = state.isAgentRunning
            ? "Steer live while HEAV3NS-OVER works (⏎ to redirect, Esc Esc to stop)…"
            : (state.controlMode == .guide
                ? "Ask HEAV3NS-OVER to visually highlight where to click (Guide Mode)…"
                : "Tell HEAV3NS-OVER what to do on your Mac, or press ⌥V to speak…")
        pinButton.image = NSImage(systemSymbolName: state.isPinnedOpen ? "pin.fill" : "pin", accessibilityDescription: "Pin")
        pinButton.contentTintColor = state.isPinnedOpen ? .controlAccentColor : .secondaryLabelColor

        tabControl.selectedSegment = state.activeTab.rawValue
        mountActiveTab(state.activeTab)

        alertBanner.apply(state: state)

        let showMissingKey = !state.activeProviderNeedsKey ? false : (state.effectiveDisplayAlert == nil)
        missingKeyCard.isHidden = !showMissingKey
        if showMissingKey {
            let label = WorkspaceModelSelection.displayName(for: state.activeProvider.lowercased())
            missingKeyLabel.stringValue = "\(label) not connected — sign in with Codex / Grok or add an API key."
        }

        overrideBannerCard.isHidden = !state.humanOverrideActive
        if state.humanOverrideActive {
            let reason = state.humanOverrideReason?.replacingOccurrences(of: "_", with: " ") ?? "manual pause"
            overrideBannerLabel.stringValue = "You have control (\(reason)) — desktop lane paused."
        }

        if let pending = state.pendingApproval {
            approvalTitle.stringValue = "Approval Required · \(pending.tool)"
            approvalBody.stringValue = pending.reason
            approvalCard.isHidden = false
        } else {
            approvalCard.isHidden = true
        }

        if let plan = state.activePhasePlan, !plan.phases.isEmpty {
            let pct = Double(plan.passedCount) / Double(max(1, plan.phases.count)) * 100.0
            phaseProgressBar.doubleValue = pct
            if let idx = plan.activeIndex {
                let active = plan.phases[idx]
                phaseTitleLabel.stringValue = "Phase \(idx + 1)/\(plan.phases.count) · Pass \(max(1, active.passNumber))/\(active.maxPasses) · \(active.title)"
            } else {
                phaseTitleLabel.stringValue = "Auto-Roll Plan Complete (\(plan.passedCount)/\(plan.phases.count) passed · \(plan.totalPassesExecuted) passes)"
            }
            phaseStepsLabel.stringValue = plan.phases.enumerated().map { idx, p in
                let icon = p.status == "passed" ? "✓" : (p.status == "active" ? "▶" : (p.status == "failed" ? "✕" : (p.status == "skipped" ? "⏭" : "○")))
                return "\(icon)\(idx + 1).\(p.title)"
            }.joined(separator: "  ")
            phaseCard.isHidden = false
        } else {
            phaseCard.isHidden = true
        }

        quickChipsRow.isHidden = state.isAgentRunning
        micComposerButton.contentTintColor = state.voiceState.isListening ? .systemGreen : .secondaryLabelColor
        stopRunButton.isHidden = !state.isAgentRunning
        if state.voiceState.isListening && !state.partialTranscript.isEmpty {
            composerField.stringValue = state.partialTranscript
        }
        rebuildTranscript(state.transcript, state: state)
        applySecondaryTabs(state: state)
    }

    /// Exclusively mounts ONLY the active tab inside `tabContainer` so hidden tabs' Auto Layout
    /// constraints never push `hudView`'s size or trigger spurious window relayouts.
    func mountActiveTab(_ tab: OverlayTab) {
        if mountedTab == tab { return }
        if mountedTab == .settings && tab != .settings {
            setApiKeyRevealed(false)
        }
        let target: NSView = {
            switch tab {
            case .operate: return operateView
            case .vision: return visionView
            case .safety: return safetyView
            case .settings: return settingsView
            }
        }()
        NSLayoutConstraint.deactivate(activeTabConstraints)
        activeTabConstraints.removeAll()
        for sub in [operateView, visionView, safetyView, settingsView] where sub !== target {
            sub.removeFromSuperview()
        }
        target.translatesAutoresizingMaskIntoConstraints = false
        if target.superview !== tabContainer {
            tabContainer.addSubview(target)
        }
        target.isHidden = false
        activeTabConstraints = [
            target.leadingAnchor.constraint(equalTo: tabContainer.leadingAnchor),
            target.trailingAnchor.constraint(equalTo: tabContainer.trailingAnchor),
            target.topAnchor.constraint(equalTo: tabContainer.topAnchor),
            target.bottomAnchor.constraint(equalTo: tabContainer.bottomAnchor)
        ]
        NSLayoutConstraint.activate(activeTabConstraints)
        mountedTab = tab
    }

    private func rebuildTranscript(_ entries: [OverlayTranscriptEntry], state: OverlayStateStore) {
        let sig = "\(entries.count)|\(entries.last?.id ?? "")|\(state.isAgentRunning)|\(state.liveActionSummary)"
        if sig == lastTranscriptSignature {
            return
        }
        lastTranscriptSignature = sig
        for v in transcriptStack.arrangedSubviews {
            transcriptStack.removeArrangedSubview(v)
            v.removeFromSuperview()
        }
        if entries.isEmpty {
            let empty = NSTextField(wrappingLabelWithString: "Press ⌥V to speak, type a command (or /observe · /plan · /verify · /bg · /fg), or click a quick chip below. Move your mouse or tap Esc×2 at any time to take control immediately.")
            empty.font = NSFont.systemFont(ofSize: 12.5)
            empty.textColor = .secondaryLabelColor
            transcriptStack.addArrangedSubview(empty)
            return
        }
        for entry in entries.suffix(24) {
            let bubble = NSView()
            bubble.wantsLayer = true
            bubble.layer?.cornerRadius = 10
            bubble.layer?.backgroundColor = entry.isUser
                ? NSColor.controlAccentColor.withAlphaComponent(0.16).cgColor
                : NSColor.quaternaryLabelColor.withAlphaComponent(0.18).cgColor
            let title = NSTextField(labelWithString: entry.isUser ? "You" : "HEAV3NS-OVER")
            title.font = NSFont.systemFont(ofSize: 10.5, weight: .semibold)
            title.textColor = entry.isUser ? .controlAccentColor : .secondaryLabelColor
            let body = NSTextField(wrappingLabelWithString: entry.text)
            body.font = NSFont.systemFont(ofSize: 12.5)
            body.textColor = .labelColor
            body.isSelectable = true
            let inner = NSStackView(views: [title, body])
            inner.orientation = .vertical; inner.alignment = .leading; inner.spacing = 3
            inner.edgeInsets = NSEdgeInsets(top: 7, left: 10, bottom: 7, right: 10)
            inner.translatesAutoresizingMaskIntoConstraints = false
            bubble.addSubview(inner)
            NSLayoutConstraint.activate([
                inner.leadingAnchor.constraint(equalTo: bubble.leadingAnchor),
                inner.trailingAnchor.constraint(equalTo: bubble.trailingAnchor),
                inner.topAnchor.constraint(equalTo: bubble.topAnchor),
                inner.bottomAnchor.constraint(equalTo: bubble.bottomAnchor)
            ])
            transcriptStack.addArrangedSubview(bubble)
            bubble.widthAnchor.constraint(equalTo: transcriptStack.widthAnchor, constant: -8).isActive = true
        }
        if state.isAgentRunning {
            let live = NSTextField(labelWithString: state.liveActionSummary)
            live.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
            live.textColor = .controlAccentColor
            transcriptStack.addArrangedSubview(live)
        }
        if let doc = transcriptScroll.documentView {
            doc.scroll(NSPoint(x: 0, y: doc.bounds.height))
        }
    }

    // MARK: - Actions
    @objc func handleCollapse() { onCollapse?() }
    @objc func handlePin() { onTogglePin?() }
    @objc func handleTabChange() { if let tab = OverlayTab(rawValue: tabControl.selectedSegment) { onSelectTab?(tab) } }
    @objc func handleControlModeChange() { if let mode = OverlayControlMode(rawValue: controlModeControl.selectedSegment) { onSelectControlMode?(mode) } }
    @objc func handleSpeedTierChange() {
        let idx = speedTierControl.selectedSegment
        if OverlaySpeedTierOption.allCases.indices.contains(idx) { onSelectSpeedTier?(OverlaySpeedTierOption.allCases[idx]) }
    }
    @objc func handleHandsFreeToggle() { onToggleHandsFree?(handsFreeButton.state == .on) }
    @objc func handleMic() { onToggleMic?() }
    @objc func handleSend() {
        let text = composerField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        if commandHistory.last != text {
            commandHistory.append(text)
            if commandHistory.count > 32 { commandHistory.removeFirst() }
        }
        historyIndex = nil
        draftBeforeHistory = ""
        composerField.stringValue = ""
        if isCurrentlyRunning { onSteerActiveRun?(text) } else { onSubmitInstruction?(text) }
    }
    @objc func handleStop() { onEmergencyStop?() }
    @objc func handleResumeOverride() { onToggleHumanOverride?() }
    @objc func handleAllowOnce() { onApprove?(true) }
    @objc func handleDenyApproval() { onApprove?(false) }
    @objc func handleQuickChip(_ sender: NSButton) {
        if let id = sender.identifier?.rawValue { onQuickAction?(id) }
    }
    @objc func handlePhaseVerify() { onPhaseAction?("verify") }
    @objc func handlePhaseAdvance() { onPhaseAction?("advance") }
    @objc func handlePhaseRetry() { onPhaseAction?("retry") }
    @objc func handlePhaseSkip() { onPhaseAction?("skip") }
    @objc func handlePhaseRollback() { onPhaseAction?("rollback") }
    @objc func handlePhaseReset() { onPhaseAction?("reset") }
    @objc func handleOpenApiKeySettings() { onOpenApiKeySettings?() }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if control === apiKeySecureField || control === apiKeyPlainField {
            if commandSelector == #selector(NSResponder.insertNewline(_:)) {
                handleSaveApiKey()
                return true
            }
            if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
                onCollapse?()
                return true
            }
            return false
        }
        if commandSelector == #selector(NSResponder.insertNewline(_:)) { handleSend(); return true }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) { onCollapse?(); return true }
        if commandSelector == #selector(NSResponder.moveUp(_:)), !commandHistory.isEmpty {
            if let idx = historyIndex {
                historyIndex = max(0, idx - 1)
            } else {
                draftBeforeHistory = composerField.stringValue
                historyIndex = commandHistory.count - 1
            }
            if let idx = historyIndex { composerField.stringValue = commandHistory[idx] }
            return true
        }
        if commandSelector == #selector(NSResponder.moveDown(_:)), let idx = historyIndex {
            if idx + 1 < commandHistory.count {
                historyIndex = idx + 1
                composerField.stringValue = commandHistory[idx + 1]
            } else {
                historyIndex = nil
                composerField.stringValue = draftBeforeHistory
            }
            return true
        }
        return false
    }
}

final class FlippedDocumentView: NSView {
    override var isFlipped: Bool { true }
}
