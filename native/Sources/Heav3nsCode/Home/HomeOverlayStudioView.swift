// [LAYER: UI]
import AppKit

/// World-class `HEAV3NS-OVER` Control & Focus Screen Studio shown when the user selects **Overlay**
/// in the left rail. Gives immediate, reassuring clarity over WHO has control of the Mac, WHAT the
/// agent is doing live (both Studio and external MCP/CLI runs), Focus Screen visual mode controls,
/// live action timeline, and structured macOS TCC permissions.
final class HomeOverlayStudioView: NSView {
    private static let stepTimeFormatter: DateFormatter = {
        let f = DateFormatter(); f.dateFormat = "HH:mm:ss"; return f
    }()
    var onToggleWindowOverlay: (() -> Void)?
    var onToggleHandsFree: (() -> Void)?
    var onEmergencyStop: (() -> Void)?
    var onResumeAgent: (() -> Void)?
    var onSelectFocusScreenMode: ((OverlayFocusScreenMode) -> Void)?
    var onToggleReticle: ((Bool) -> Void)?
    var onToggleAutoShowExternal: ((Bool) -> Void)?
    var onToggleAutoOverride: ((Bool) -> Void)?
    var onRefreshPermissions: (() -> Void)?
    var onOpenAccessibilitySettings: (() -> Void)?
    var onOpenScreenRecordingSettings: (() -> Void)?

    private let controlStatusDot = NSView()
    private let controlOwnerTitle = StudioTheme.label("You Have Control", size: 17, weight: .semibold, color: StudioTheme.primaryText)
    private let controlOwnerSub = StudioTheme.label("No agent is currently operating your screen. Floating Overlay HUD is ready on demand.", size: 12.5, color: StudioTheme.secondaryText)
    private let sourceBadge = NSTextField(labelWithString: "STANDBY")
    private let guiLockLabel = StudioTheme.label("Shared Mac GUI Lock: Free", size: 12, color: StudioTheme.mintStatus)
    private let guardTelemetryLabel = StudioTheme.label("HS-27 Guard: Standby · Delivery: Background-First", size: 11.5, color: StudioTheme.secondaryText)

    private var windowOverlayBtn: StudioActionButton!
    private var handsFreeBtn: StudioActionButton!
    private var takeOverBtn: StudioActionButton!
    private var resumeBtn: StudioActionButton!

    private let focusModeControl = NSSegmentedControl(
        labels: OverlayFocusScreenMode.allCases.map(\.title),
        trackingMode: .selectOne,
        target: nil,
        action: nil
    )
    private let focusModeDescLabel = StudioTheme.label(OverlayFocusScreenMode.edgeGlow.shortDescription, size: 12, color: StudioTheme.secondaryText)
    private let reticleToggle = NSButton(checkboxWithTitle: "Show live AI Agent Cursor, nametag, click ripples & window frame", target: nil, action: nil)
    private let autoShowExternalToggle = NSButton(checkboxWithTitle: "Automatically surface Focus Aura & Control Pill when MCP / CLI agents control this Mac", target: nil, action: nil)
    private let autoOverrideToggle = NSButton(checkboxWithTitle: "Instant Human Override on physical mouse move, click, or Esc×2", target: nil, action: nil)

    private let timelineStack = NSStackView()
    private let timelineEmptyLabel = StudioTheme.label("Live actions will appear here step-by-step whenever an agent controls Chrome or macOS.", size: 12, color: StudioTheme.secondaryText)
    private var lastTimelineSignature = ""

    private var permValueLabels = [String: NSTextField]()
    private var permDots = [String: NSView]()
    private var buttons = [StudioActionButton]()

    override init(frame: NSRect) {
        super.init(frame: frame)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.canvasBackground.cgColor
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    private func buildLayout() {
        let title = StudioTheme.label("Focus Screen & Live Overlay", size: 24, weight: .semibold, color: StudioTheme.primaryText)
        let sub = StudioTheme.label("See exactly when an agent has control, track its live cursor and actions across apps or MCP runs, and take back control in one click or Esc×2.", size: 13, color: StudioTheme.secondaryText)

        // 1. Live Ownership Hero Card
        let heroCard = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 14)
        controlStatusDot.wantsLayer = true
        controlStatusDot.layer?.cornerRadius = 5
        controlStatusDot.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
        controlStatusDot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            controlStatusDot.widthAnchor.constraint(equalToConstant: 10),
            controlStatusDot.heightAnchor.constraint(equalToConstant: 10)
        ])

        sourceBadge.font = NSFont.monospacedSystemFont(ofSize: 10, weight: .semibold)
        sourceBadge.textColor = StudioTheme.secondaryText
        sourceBadge.wantsLayer = true
        sourceBadge.layer?.cornerRadius = 5
        sourceBadge.layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.14).cgColor

        let heroHeaderSpacer = NSView()
        heroHeaderSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let heroTop = JourneyStyle.stack([controlStatusDot, controlOwnerTitle, sourceBadge, heroHeaderSpacer], vertical: false, spacing: 8)
        heroTop.alignment = .centerY

        windowOverlayBtn = StudioTheme.warmCTAButton("Show Floating HUD (⌥Space)", symbol: "sparkles.rectangle.stack") { [weak self] in
            self?.onToggleWindowOverlay?()
        }
        handsFreeBtn = StudioTheme.pillButton("Hands-Free Voice (⌥V)", symbol: "mic.fill") { [weak self] in
            self?.onToggleHandsFree?()
        }
        takeOverBtn = StudioTheme.pillButton("Take Over Now (⌃⌥Esc)", symbol: "hand.raised.fill", fill: StudioTheme.coralDanger.withAlphaComponent(0.18), textColor: StudioTheme.coralDanger) { [weak self] in
            self?.onEmergencyStop?()
        }
        resumeBtn = StudioTheme.pillButton("Resume Agent", symbol: "play.fill", fill: NSColor.systemIndigo.withAlphaComponent(0.18), textColor: .systemIndigo) { [weak self] in
            self?.onResumeAgent?()
        }
        resumeBtn.isHidden = true

        let ctaRow = JourneyStyle.stack([windowOverlayBtn, handsFreeBtn, takeOverBtn, resumeBtn, NSView()], vertical: false, spacing: 8)
        let heroInner = JourneyStyle.stack([heroTop, controlOwnerSub, guiLockLabel, guardTelemetryLabel, ctaRow], spacing: 9)
        heroCard.addSubview(heroInner)
        JourneyStyle.pin(heroInner, to: heroCard, inset: 18)
        for v in heroInner.arrangedSubviews { v.widthAnchor.constraint(equalTo: heroInner.widthAnchor).isActive = true }

        // 2. Focus Screen & Visual Reassurance Card
        let focusCard = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 12)
        let focusTitle = StudioTheme.label("Focus Screen & Agent Presence", size: 14, weight: .semibold, color: StudioTheme.primaryText)
        focusModeControl.segmentStyle = .rounded
        focusModeControl.controlSize = .regular
        focusModeControl.selectedSegment = 0
        focusModeControl.target = self
        focusModeControl.action = #selector(handleFocusModeChange)
        let focusRow = JourneyStyle.stack([
            StudioTheme.label("Focus Style", size: 12.5, weight: .medium, color: StudioTheme.primaryText),
            focusModeControl,
            NSView()
        ], vertical: false, spacing: 10)
        focusRow.alignment = .centerY

        reticleToggle.target = self; reticleToggle.action = #selector(handleReticleToggle)
        reticleToggle.state = .on
        autoShowExternalToggle.target = self; autoShowExternalToggle.action = #selector(handleAutoShowExternalToggle)
        autoShowExternalToggle.state = .on
        autoOverrideToggle.target = self; autoOverrideToggle.action = #selector(handleAutoOverrideToggle)
        autoOverrideToggle.state = .on

        let focusInner = JourneyStyle.stack([focusTitle, focusRow, focusModeDescLabel, reticleToggle, autoShowExternalToggle, autoOverrideToggle], spacing: 8)
        focusCard.addSubview(focusInner)
        JourneyStyle.pin(focusInner, to: focusCard, inset: 16)
        for v in focusInner.arrangedSubviews { v.widthAnchor.constraint(equalTo: focusInner.widthAnchor).isActive = true }

        // 3. Live Agent Activity Feed Card
        let feedCard = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 12)
        let feedTitle = StudioTheme.label("Live Activity Feed", size: 14, weight: .semibold, color: StudioTheme.primaryText)
        timelineStack.orientation = .vertical
        timelineStack.alignment = .leading
        timelineStack.spacing = 6
        timelineStack.addArrangedSubview(timelineEmptyLabel)
        let feedInner = JourneyStyle.stack([feedTitle, timelineStack], spacing: 10)
        feedCard.addSubview(feedInner)
        JourneyStyle.pin(feedInner, to: feedCard, inset: 16)
        for v in feedInner.arrangedSubviews { v.widthAnchor.constraint(equalTo: feedInner.widthAnchor).isActive = true }

        // 4. Structured macOS Permissions Card
        let permsCard = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 12)
        let permsTitle = StudioTheme.label("macOS Desktop Control Permissions", size: 14, weight: .semibold, color: StudioTheme.primaryText)
        let permRows = [
            makePermissionRow(key: "accessibility", title: "Accessibility", subtitle: "Clicks, keystrokes, and Accessibility tree reading"),
            makePermissionRow(key: "screen", title: "Screen Recording", subtitle: "Visual grounding and active window capture"),
            makePermissionRow(key: "microphone", title: "Microphone", subtitle: "Hands-Free Voice instructions & instant verbal stop"),
            makePermissionRow(key: "speech", title: "Speech Recognition", subtitle: "On-device voice command parsing")
        ]
        let axBtn = StudioTheme.pillButton("Accessibility Settings…", symbol: "figure.stand") { [weak self] in self?.onOpenAccessibilitySettings?() }
        let scBtn = StudioTheme.pillButton("Screen Recording…", symbol: "rectangle.dashed.badge.record") { [weak self] in self?.onOpenScreenRecordingSettings?() }
        let refBtn = StudioTheme.pillButton("Re-Check", symbol: "arrow.clockwise") { [weak self] in self?.onRefreshPermissions?() }
        let permsBtns = JourneyStyle.stack([axBtn, scBtn, refBtn, NSView()], vertical: false, spacing: 8)
        let permsInner = JourneyStyle.stack([permsTitle] + permRows + [permsBtns], spacing: 8)
        permsCard.addSubview(permsInner)
        JourneyStyle.pin(permsInner, to: permsCard, inset: 16)
        for v in permsInner.arrangedSubviews { v.widthAnchor.constraint(equalTo: permsInner.widthAnchor).isActive = true }

        buttons = [windowOverlayBtn, handsFreeBtn, takeOverBtn, resumeBtn, axBtn, scBtn, refBtn]

        let docView = FlippedOverlayStudioDocumentView()
        docView.translatesAutoresizingMaskIntoConstraints = false
        let root = JourneyStyle.stack([title, sub, heroCard, focusCard, feedCard, permsCard], spacing: 14)
        docView.addSubview(root)
        JourneyStyle.pin(root, to: docView, inset: 24)
        for v in root.arrangedSubviews { v.widthAnchor.constraint(equalTo: root.widthAnchor).isActive = true }

        let scroll = NSScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.documentView = docView
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        addSubview(scroll)
        JourneyStyle.pin(scroll, to: self)
        docView.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor).isActive = true
    }

    private func makePermissionRow(key: String, title: String, subtitle: String) -> NSView {
        let dot = NSView()
        dot.wantsLayer = true
        dot.layer?.cornerRadius = 4
        dot.layer?.backgroundColor = StudioTheme.secondaryText.cgColor
        dot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([dot.widthAnchor.constraint(equalToConstant: 8), dot.heightAnchor.constraint(equalToConstant: 8)])
        permDots[key] = dot

        let nameLbl = StudioTheme.label(title, size: 12.5, weight: .medium, color: StudioTheme.primaryText)
        let subLbl = StudioTheme.label(subtitle, size: 11.5, color: StudioTheme.secondaryText)
        let statusLbl = StudioTheme.label("Checking…", size: 11.5, weight: .semibold, color: StudioTheme.secondaryText)
        permValueLabels[key] = statusLbl

        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let row = JourneyStyle.stack([dot, nameLbl, subLbl, spacer, statusLbl], vertical: false, spacing: 8)
        row.alignment = .centerY
        return row
    }

    func apply(coordinator: OverlayCoordinator?, kanban: StudioKanbanSnapshot) {
        let st = coordinator?.state
        let panelVisible = coordinator?.panelWindow.panel.isVisible == true
        let voiceLive = coordinator != nil && st?.voiceState != .idle
        let controlling = st?.isAnyAgentControlling == true
        let paused = st?.humanOverrideActive == true || kanban.humanOverrideActive

        if paused {
            controlStatusDot.layer?.backgroundColor = NSColor.systemIndigo.cgColor
            controlOwnerTitle.stringValue = "You Have Control · Agent Paused"
            controlOwnerSub.stringValue = st?.reassuranceSecondaryLine ?? "Human Override active — all desktop & MCP GUI actions are paused."
            sourceBadge.stringValue = " PAUSED "
            sourceBadge.textColor = .systemIndigo
            sourceBadge.layer?.backgroundColor = NSColor.systemIndigo.withAlphaComponent(0.18).cgColor
        } else if controlling, let st {
            controlStatusDot.layer?.backgroundColor = NSColor.controlAccentColor.cgColor
            controlOwnerTitle.stringValue = "\(st.activeAgentDisplayName) is Controlling \(st.activeTargetAppName)"
            controlOwnerSub.stringValue = st.pillHeadline
            let badgeText = st.activeStepBadgeText ?? "LIVE"
            sourceBadge.stringValue = " \(badgeText) "
            sourceBadge.textColor = .controlAccentColor
            sourceBadge.layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.18).cgColor
        } else if let alert = st?.effectiveDisplayAlert {
            let alertColor: NSColor = alert.severity == .error ? StudioTheme.coralDanger : (alert.severity == .warning ? StudioTheme.amberLock : .controlAccentColor)
            controlStatusDot.layer?.backgroundColor = alertColor.cgColor
            controlOwnerTitle.stringValue = alert.title
            controlOwnerSub.stringValue = "\(alert.detail) · \(alert.remediation)"
            sourceBadge.stringValue = " \(alert.pillRoleBadge) "
            sourceBadge.textColor = alertColor
            sourceBadge.layer?.backgroundColor = alertColor.withAlphaComponent(0.18).cgColor
        } else {
            controlStatusDot.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
            controlOwnerTitle.stringValue = "You Have Control"
            controlOwnerSub.stringValue = panelVisible
                ? "Floating Overlay HUD is visible on top of all spaces. Start a voice, HUD, or MCP run anytime."
                : "No agent is operating your screen. Click Show Floating HUD or delegate an MCP task to watch live."
            sourceBadge.stringValue = panelVisible ? " HUD READY " : " STANDBY "
            sourceBadge.textColor = StudioTheme.mintStatus
            sourceBadge.layer?.backgroundColor = StudioTheme.mintStatus.withAlphaComponent(0.16).cgColor
        }

        windowOverlayBtn.title = panelVisible ? "Hide Floating HUD (⌥Space)" : "Show Floating HUD (⌥Space)"
        handsFreeBtn.title = voiceLive ? "Stop Voice (⌥V)" : "Hands-Free Voice (⌥V)"
        resumeBtn.isHidden = !paused

        if let holder = kanban.guiLockHolder {
            guiLockLabel.stringValue = "Shared Mac GUI Lock: Held by \(holder.owner)"
            guiLockLabel.textColor = StudioTheme.amberLock
        } else if paused {
            guiLockLabel.stringValue = "Shared Mac GUI Lock: Paused by Human Override"
            guiLockLabel.textColor = StudioTheme.coralDanger
        } else {
            guiLockLabel.stringValue = "Shared Mac GUI Lock: Free"
            guiLockLabel.textColor = StudioTheme.mintStatus
        }

        if let st {
            let shieldTag = st.privacyShieldEnabled ? "Privacy Shield: \(st.shieldedApps.count) apps" : "Privacy Shield: Off"
            guardTelemetryLabel.stringValue = "\(st.hs27SelfClickGuardSummary) · Cursor: \(st.cursorMotionStyle.label) · \(shieldTag)"
            if let fIdx = OverlayFocusScreenMode.allCases.firstIndex(of: st.focusScreenMode) {
                focusModeControl.selectedSegment = fIdx
            }
            focusModeDescLabel.stringValue = st.focusScreenMode.shortDescription
            reticleToggle.state = st.reticleEnabled ? .on : .off
            autoShowExternalToggle.state = st.autoShowOnExternalPresence ? .on : .off
            autoOverrideToggle.state = st.autoHumanOverrideEnabled ? .on : .off
            rebuildTimeline(steps: st.unifiedLiveSteps)
        }

        let perms = MacOSPermissionsManager().snapshot()
        applyPerm("accessibility", status: perms.accessibility)
        applyPerm("screen", status: perms.screenRecording)
        applyPerm("microphone", status: perms.microphone)
        applyPerm("speech", status: perms.speechRecognition)
    }

    private func applyPerm(_ key: String, status: PermissionStatus) {
        permValueLabels[key]?.stringValue = status.displayLabel
        let color: NSColor = status == .granted ? StudioTheme.mintStatus : (status == .denied ? StudioTheme.coralDanger : StudioTheme.amberLock)
        permValueLabels[key]?.textColor = color
        permDots[key]?.layer?.backgroundColor = color.cgColor
    }

    private func rebuildTimeline(steps: [ExternalCuaPresenceStep]) {
        let sig = steps.map { "\($0.seq):\($0.title):\($0.atMs)" }.joined(separator: "|")
        guard sig != lastTimelineSignature else { return }
        lastTimelineSignature = sig
        for v in timelineStack.arrangedSubviews {
            timelineStack.removeArrangedSubview(v)
            v.removeFromSuperview()
        }
        guard !steps.isEmpty else {
            timelineStack.addArrangedSubview(timelineEmptyLabel)
            return
        }
        let fmt = Self.stepTimeFormatter
        for step in steps.suffix(6).reversed() {
            let icon = NSImageView()
            icon.image = NSImage(systemSymbolName: symbolForStepKind(step.kind), accessibilityDescription: step.kind)
            icon.contentTintColor = .controlAccentColor
            icon.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([icon.widthAnchor.constraint(equalToConstant: 14), icon.heightAnchor.constraint(equalToConstant: 14)])

            let ts = fmt.string(from: Date(timeIntervalSince1970: Double(step.atMs) / 1000.0))
            let timeLbl = StudioTheme.label(ts, size: 11, color: StudioTheme.secondaryText)
            timeLbl.font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
            let titleLbl = StudioTheme.label(step.title, size: 12, weight: .medium, color: StudioTheme.primaryText)
            let detailText = [step.targetApp, step.detail].filter { !$0.isEmpty }.joined(separator: " · ")
            let detailLbl = StudioTheme.label(detailText, size: 11.5, color: StudioTheme.secondaryText)
            let row = JourneyStyle.stack([icon, timeLbl, titleLbl, detailLbl, NSView()], vertical: false, spacing: 8)
            row.alignment = .centerY
            timelineStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: timelineStack.widthAnchor).isActive = true
        }
    }

    private func symbolForStepKind(_ kind: String) -> String {
        switch kind.lowercased() {
        case "click", "double_click", "hover": return "cursorarrow.click"
        case "fill", "type", "press", "key": return "keyboard"
        case "scroll_down", "scroll_up", "scroll": return "arrow.up.arrow.down"
        case "upload_file": return "arrow.up.doc"
        case "navigate", "goto", "open": return "safari"
        case "snapshot", "observe": return "eye"
        default: return "sparkles"
        }
    }

    @objc private func handleFocusModeChange() {
        let idx = focusModeControl.selectedSegment
        guard OverlayFocusScreenMode.allCases.indices.contains(idx) else { return }
        onSelectFocusScreenMode?(OverlayFocusScreenMode.allCases[idx])
    }

    @objc private func handleReticleToggle() { onToggleReticle?(reticleToggle.state == .on) }
    @objc private func handleAutoShowExternalToggle() { onToggleAutoShowExternal?(autoShowExternalToggle.state == .on) }
    @objc private func handleAutoOverrideToggle() { onToggleAutoOverride?(autoOverrideToggle.state == .on) }

    func dispose() {
        buttons.forEach { $0.dispose() }
        onToggleWindowOverlay = nil
        onToggleHandsFree = nil
        onEmergencyStop = nil
        onResumeAgent = nil
        onSelectFocusScreenMode = nil
        onToggleReticle = nil
        onToggleAutoShowExternal = nil
        onToggleAutoOverride = nil
        onRefreshPermissions = nil
        onOpenAccessibilitySettings = nil
        onOpenScreenRecordingSettings = nil
    }
}

private final class FlippedOverlayStudioDocumentView: NSView {
    override var isFlipped: Bool { true }
}
