// [LAYER: UI]
import AppKit
import Foundation

/// Ultra-compact, flattened single-bar workspace header merging conversation title, truthful execution status/timing,
/// directly interactive living companion stage, anchored customization popover, and 1-click full-center Chess toggle.
/// Strictly 2 text lines max (~52pt tall in Companion/Interactive mode; ~36pt in Quiet/Focus modes). Zero modal windows.
final class WorkspaceCompanionStripView: NSView {
    var onReviewApproval: (() -> Void)?
    var onOpenCheckpoints: (() -> Void)?
    var onOpenChess: (() -> Void)?
    var onOpenWorkstations: (() -> Void)?
    var onSelectAttentionMode: ((AttentionMode) -> Void)?
    var onTogglePauseMotion: (() -> Void)?

    let canvas = CompanionAtelierCanvasView(frame: NSRect(x: 0, y: 0, width: 82, height: 44))
    let titleLabel = JourneyStyle.label("New conversation", size: 15, weight: .semibold)
    let checkpointsIconButton = NSButton(title: "", target: nil, action: nil)

    private let statusPill = NSView()
    private let statusPillLabel = NSTextField(labelWithString: "Ready")
    private let subtitleLabel = JourneyStyle.label("", size: 11.5, secondary: true)

    private lazy var reviewButton = JourneyButton("Review") { [weak self] in
        self?.onReviewApproval?()
    }
    private let chessButton = NSButton(title: "", target: nil, action: nil)
    private let popoverButton = NSButton(title: "", target: nil, action: nil)

    private let headerRow = NSStackView()
    private let quickPopover = NSPopover()
    private let quickPopoverController = CompanionQuickPopoverController()

    private var canvasWidthConstraint: NSLayoutConstraint?
    private var canvasHeightConstraint: NSLayoutConstraint?
    private var currentWorkspaceID: String = ""
    private var currentSnapshot: ExecutionTelemetrySnapshot = .idle(workspaceID: "", workspaceName: "Workspace", connected: true)
    private var currentPreferences: CompanionPreferences = CompanionPreferences()
    private var activeWorkspacesCount: Int = 1
    private var hasReturnedAfterIdle: Bool = false
    private var isCompactHeight: Bool = false
    private var isNarrowWidth: Bool = false
    private var lastAnnouncedPhase: ExecutionLifecyclePhase?
    private var transientWhisper: String?
    private var whisperTimer: Timer?
    private var liveStatusDetail: String = ""

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        buildUI()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        whisperTimer?.invalidate()
        whisperTimer = nil
        if quickPopover.isShown { quickPopover.close() }
        quickPopoverController.dispose()
        canvas.dispose()
        onReviewApproval = nil
        onOpenCheckpoints = nil
        onOpenChess = nil
        onOpenWorkstations = nil
        onSelectAttentionMode = nil
        onTogglePauseMotion = nil
    }

    func setConversationTitle(_ title: String) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        titleLabel.stringValue = trimmed.isEmpty ? "New conversation" : trimmed
        titleLabel.toolTip = titleLabel.stringValue
    }

    func setCheckpointsEnabled(_ enabled: Bool) {
        checkpointsIconButton.isEnabled = enabled
    }

    func setLiveStatusDetail(_ detail: String) {
        liveStatusDetail = detail.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func markUserReturned() {
        hasReturnedAfterIdle = true
    }

    func setResponsiveLayout(narrow: Bool, short: Bool) {
        guard narrow != isNarrowWidth || short != isCompactHeight else { return }
        isNarrowWidth = narrow
        isCompactHeight = short
        applyLayoutVisibility()
    }

    @objc func toggleQuickPopover() {
        if quickPopover.isShown {
            quickPopover.close()
            return
        }
        quickPopoverController.configure(workspaceID: currentWorkspaceID, snapshot: currentSnapshot)
        let anchor: NSView = !canvas.isHidden ? canvas : popoverButton
        quickPopover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .maxY)
    }

    private func buildUI() {
        // 1. Directly interactive living companion stage
        canvas.translatesAutoresizingMaskIntoConstraints = false
        canvas.presentationSize = .headerInline
        let cw = canvas.widthAnchor.constraint(equalToConstant: 82)
        let ch = canvas.heightAnchor.constraint(equalToConstant: 44)
        cw.isActive = true; ch.isActive = true
        canvasWidthConstraint = cw; canvasHeightConstraint = ch
        canvas.onCompanionTapped = { [weak self] in self?.handleCompanionTap() }
        canvas.onCompanionSecondaryClicked = { [weak self] in self?.toggleQuickPopover() }

        // 2. Title + cleanly padded inline status/timing pill on Row 1
        titleLabel.maximumNumberOfLines = 1
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.setContentHuggingPriority(.defaultHigh, for: .horizontal)
        titleLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        statusPill.translatesAutoresizingMaskIntoConstraints = false
        statusPill.wantsLayer = true
        statusPill.layer?.cornerRadius = 9
        statusPillLabel.font = .monospacedDigitSystemFont(ofSize: 10.5, weight: .semibold)
        statusPillLabel.lineBreakMode = .byTruncatingTail
        statusPillLabel.translatesAutoresizingMaskIntoConstraints = false
        statusPill.addSubview(statusPillLabel)
        NSLayoutConstraint.activate([
            statusPillLabel.leadingAnchor.constraint(equalTo: statusPill.leadingAnchor, constant: 8),
            statusPillLabel.trailingAnchor.constraint(equalTo: statusPill.trailingAnchor, constant: -8),
            statusPillLabel.topAnchor.constraint(equalTo: statusPill.topAnchor, constant: 2),
            statusPillLabel.bottomAnchor.constraint(equalTo: statusPill.bottomAnchor, constant: -2)
        ])
        statusPill.setContentHuggingPriority(.required, for: .horizontal)
        statusPill.setContentCompressionResistancePriority(.required, for: .horizontal)

        let titleRow = JourneyStyle.stack([titleLabel, statusPill, NSView()], vertical: false, spacing: 8)

        // 3. Single calm narrative / live batch line on Row 2
        subtitleLabel.maximumNumberOfLines = 1
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let textCol = JourneyStyle.stack([titleRow, subtitleLabel], vertical: true, spacing: 2)
        titleRow.widthAnchor.constraint(equalTo: textCol.widthAnchor).isActive = true
        subtitleLabel.widthAnchor.constraint(equalTo: textCol.widthAnchor).isActive = true
        textCol.setContentHuggingPriority(.init(1), for: .horizontal)

        // 4. Minimal right-side icon controls (zero button soup)
        reviewButton.controlSize = .small
        reviewButton.bezelColor = .systemOrange
        reviewButton.toolTip = "Review pending operation (⌘5)"
        reviewButton.isHidden = true

        configureIconButton(
            chessButton,
            symbol: "checkerboard.rectangle",
            label: "Play Chess",
            tip: "Play full-size 8×8 Chess against your companion while watching live updates in the right sidebar",
            action: #selector(chessButtonTapped)
        )
        chessButton.isHidden = true

        configureIconButton(
            checkpointsIconButton,
            symbol: "clock.arrow.circlepath",
            label: "Checkpoints",
            tip: "Restore project files before or after a message (⌘7)",
            action: #selector(checkpointsButtonTapped)
        )

        configureIconButton(
            popoverButton,
            symbol: "sparkles",
            label: "Companion & Attention Settings",
            tip: "Switch companion, customize fashion, change attention mode, or pause motion",
            action: #selector(toggleQuickPopover)
        )

        let actionsRow = JourneyStyle.stack([reviewButton, chessButton, checkpointsIconButton, popoverButton], vertical: false, spacing: 4)
        actionsRow.setContentHuggingPriority(.required, for: .horizontal)

        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.spacing = 10
        headerRow.translatesAutoresizingMaskIntoConstraints = false
        [canvas, textCol, actionsRow].forEach(headerRow.addArrangedSubview)

        // 5. Anchored transient popover (zero modal windows!)
        quickPopover.behavior = .transient
        quickPopover.contentViewController = quickPopoverController
        quickPopoverController.onOpenChess = { [weak self] in
            self?.quickPopover.close()
            self?.onOpenChess?()
        }
        quickPopoverController.onOpenWorkstations = { [weak self] in
            self?.quickPopover.close()
            self?.onOpenWorkstations?()
        }

        let separator = JourneyStyle.rule()
        let root = JourneyStyle.stack([headerRow, separator], vertical: true, spacing: 8)
        for child in root.arrangedSubviews {
            child.widthAnchor.constraint(equalTo: root.widthAnchor).isActive = true
        }
        addSubview(root)
        JourneyStyle.pin(root, to: self)
    }

    private func configureIconButton(_ btn: NSButton, symbol: String, label: String, tip: String, action: Selector) {
        btn.bezelStyle = .texturedRounded
        btn.controlSize = .small
        btn.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
        btn.imagePosition = .imageOnly
        btn.target = self
        btn.action = action
        btn.toolTip = tip
        btn.setAccessibilityLabel(label)
        btn.widthAnchor.constraint(equalToConstant: 26).isActive = true
        btn.heightAnchor.constraint(equalToConstant: 24).isActive = true
        btn.setContentHuggingPriority(.required, for: .horizontal)
    }

    private func handleCompanionTap() {
        let companionID = currentPreferences.companionID(for: currentWorkspaceID.isEmpty ? nil : currentWorkspaceID)
        let profile = companionID.profile
        let line = CompanionDialogueEngine.line(for: profile, snapshot: currentSnapshot, isReturningUser: hasReturnedAfterIdle)
        transientWhisper = "\(profile.name): “\(line)”"
        whisperTimer?.invalidate()
        whisperTimer = Timer.scheduledTimer(withTimeInterval: 4.0, repeats: false) { [weak self] _ in
            self?.transientWhisper = nil
            self?.refreshSubtitle()
        }
        refreshSubtitle()
    }

    func update(
        workspaceID: String,
        snapshot: ExecutionTelemetrySnapshot,
        preferences: CompanionPreferences,
        activeWorkspacesCount: Int
    ) {
        currentWorkspaceID = workspaceID
        currentSnapshot = snapshot
        currentPreferences = preferences
        self.activeWorkspacesCount = activeWorkspacesCount

        let companionID = preferences.companionID(for: workspaceID.isEmpty ? nil : workspaceID)
        let profile = companionID.profile
        let fashion = preferences.fashion(for: companionID)
        let mode = preferences.attentionMode

        canvas.animationsAllowedByMode = mode.allowsAmbientAnimation
        canvas.animationsPausedByUser = preferences.animationsPaused
        canvas.update(profile: profile, fashion: fashion, environment: preferences.environmentTheme, snapshot: snapshot)
        canvas.toolTip = "\(profile.name) · \(fashion.outfitCollection.label)\n\(snapshot.timing.detailedSummary)\nClick to interact · Right-click to customize"

        let timingShort: String = {
            if let total = snapshot.timing.totalElapsedMs, total >= 1000, snapshot.lifecyclePhase != .created {
                return " · \(ExecutionTimingBreakdown.formatDuration(total))"
            }
            return ""
        }()
        let pillTitle = snapshot.lifecyclePhase == .created && snapshot.activityKind == .idle
            ? "Ready"
            : "\(snapshot.lifecyclePhase.displayLabel)\(timingShort)"
        let pillColor = badgeTint(for: snapshot.lifecyclePhase)
        statusPillLabel.stringValue = pillTitle
        statusPillLabel.textColor = pillColor
        statusPill.layer?.backgroundColor = pillColor.withAlphaComponent(0.13).cgColor
        statusPill.toolTip = snapshot.timing.detailedSummary
        statusPillLabel.setAccessibilityLabel("Execution status: \(pillTitle)")

        reviewButton.isHidden = !snapshot.requiresUserAttention || snapshot.lifecyclePhase != .awaitingInput
        chessButton.isHidden = !mode.showsCompanionVisual

        refreshSubtitle()
        applyLayoutVisibility()

        let majorPhases: Set<ExecutionLifecyclePhase> = [.completed, .failed, .awaitingInput, .disconnected]
        if majorPhases.contains(snapshot.lifecyclePhase), lastAnnouncedPhase != snapshot.lifecyclePhase, window?.isKeyWindow == true {
            NSAccessibility.post(element: statusPillLabel, notification: .valueChanged)
        }
        lastAnnouncedPhase = snapshot.lifecyclePhase
    }

    private func refreshSubtitle() {
        let companionID = currentPreferences.companionID(for: currentWorkspaceID.isEmpty ? nil : currentWorkspaceID)
        let profile = companionID.profile
        let mode = currentPreferences.attentionMode

        if let whisper = transientWhisper, mode.allowsDialogue {
            subtitleLabel.stringValue = whisper
            subtitleLabel.toolTip = currentSnapshot.timing.detailedSummary
            return
        }

        let decomposed = currentSnapshot.timing.compactSummary(phase: currentSnapshot.lifecyclePhase)
        let base: String
        if currentSnapshot.activityKind == .idle {
            if mode.allowsDialogue && currentPreferences.dialogueEnabled {
                let line = CompanionDialogueEngine.line(for: profile, snapshot: currentSnapshot, isReturningUser: hasReturnedAfterIdle)
                base = "\(profile.name) · \(line)"
            } else {
                base = "Ready in \(currentSnapshot.workspaceName)"
            }
        } else if currentSnapshot.lifecyclePhase.isLiveWork && !liveStatusDetail.isEmpty {
            base = liveStatusDetail
        } else {
            let showTimingInLine = !decomposed.isEmpty && (mode == .focus || mode == .expanded || currentSnapshot.timing.queueMs != nil || currentSnapshot.timing.externalWaitMs != nil)
            base = showTimingInLine
                ? "\(currentSnapshot.narrativeSummary) · \(decomposed)"
                : currentSnapshot.narrativeSummary
        }
        subtitleLabel.stringValue = base
        subtitleLabel.toolTip = "\(currentSnapshot.technicalDetail)\n\(currentSnapshot.timing.detailedSummary)"
    }

    private func applyLayoutVisibility() {
        let mode = currentPreferences.attentionMode
        let showCanvas = mode.showsCompanionVisual && !isCompactHeight
        canvas.isHidden = !showCanvas
        canvasWidthConstraint?.constant = isNarrowWidth ? 44 : 82
        canvasHeightConstraint?.constant = 44
        subtitleLabel.isHidden = mode == .quiet && currentSnapshot.activityKind == .idle
        statusPill.isHidden = currentSnapshot.activityKind == .idle && mode == .quiet
    }

    private func badgeTint(for phase: ExecutionLifecyclePhase) -> NSColor {
        switch phase {
        case .completed: return .systemGreen
        case .failed: return .systemRed
        case .awaitingInput, .interrupted: return .systemOrange
        case .waiting, .queued: return .systemTeal
        case .disconnected, .unknown: return .secondaryLabelColor
        default: return .controlAccentColor
        }
    }

    @objc private func chessButtonTapped() { onOpenChess?() }
    @objc private func checkpointsButtonTapped() { onOpenCheckpoints?() }
}
