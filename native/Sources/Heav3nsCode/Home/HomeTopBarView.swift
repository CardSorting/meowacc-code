// [LAYER: UI]
import AppKit

/// Minimal, chat-first top studio bar:
/// Left: Model picker pill (+ contextual Auto-Pilot status only while active/escalated);
/// Right: Contextual Take-Over pill, Plan pill, MCP Quick-Connect + Copy Icon, and quiet Safety Shield icon.
final class HomeTopBarView: NSView {
    var onChooseWorkspace: (() -> Void)?
    var onOpenModels: (() -> Void)?
    var onOpenAccounts: (() -> Void)?
    var onOpenBilling: (() -> Void)?
    var onTakeOverOrResume: (() -> Void)?
    var onPauseOrResumeAutopilot: (() -> Void)?
    var onReviewFirewallBypass: (() -> Void)?
    var onOpenMcpConnect: (() -> Void)?
    var onQuickCopyMcp: (() -> Void)?

    private var autopilotPillButton: StudioActionButton!
    private var planPillButton: StudioActionButton!
    private var mcpButton: StudioActionButton!
    private var mcpCopyButton: StudioActionButton!
    private var firewallButton: StudioActionButton!
    private var takeOverButton: StudioActionButton!
    private var providerButton: StudioActionButton!
    private var firewallFixedWidth: NSLayoutConstraint?
    private var mcpCopyResetTimer: Timer?
    var firewallAnchorView: NSView { firewallButton }
    var mcpAnchorView: NSView { mcpButton }
    var mcpQuickCopyButton: NSButton { mcpCopyButton }

    override init(frame: NSRect) {
        super.init(frame: frame)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.canvasBackground.cgColor
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    private func buildLayout() {
        providerButton = StudioActionButton(
            title: "Select Model",
            symbol: "cpu",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
            textColor: StudioTheme.primaryText,
            borderColor: StudioTheme.hairlineBorder,
            height: 28
        ) { [weak self] in
            if let onOpenModels = self?.onOpenModels { onOpenModels() }
            else { self?.onOpenAccounts?() }
        }
        providerButton.toolTip = "Switch AI model or provider (⇧⌘M)"
        providerButton.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        providerButton.widthAnchor.constraint(lessThanOrEqualToConstant: 260).isActive = true

        autopilotPillButton = StudioActionButton(
            title: "Active",
            symbol: "crown.fill",
            fill: StudioTheme.elevatedSurface,
            textColor: StudioTheme.warmAccent,
            borderColor: StudioTheme.hairlineBorder,
            height: 28
        ) { [weak self] in self?.onPauseOrResumeAutopilot?() }
        autopilotPillButton.toolTip = "Pause or resume MAJO Auto-Pilot"
        autopilotPillButton.isHidden = true

        takeOverButton = StudioActionButton(
            title: "Take Over",
            symbol: "hand.raised",
            fill: StudioTheme.elevatedSurface,
            textColor: StudioTheme.amberLock,
            borderColor: StudioTheme.hairlineBorder,
            height: 28
        ) { [weak self] in self?.onTakeOverOrResume?() }
        takeOverButton.toolTip = "Take over or resume Shared Mac GUI control (⌃⌥Esc)"
        takeOverButton.isHidden = true

        planPillButton = StudioActionButton(
            title: "Classic · Upgrade $8/mo",
            symbol: "sparkles",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
            textColor: StudioTheme.warmAccent,
            borderColor: StudioTheme.hairlineBorder,
            height: 26
        ) { [weak self] in
            if let onOpenBilling = self?.onOpenBilling { onOpenBilling() }
            else { MeowAccSession.shared.openBillingInBrowser() }
        }
        planPillButton.identifier = .init("topbar.planPill")
        planPillButton.isHidden = true

        mcpButton = StudioActionButton(
            title: "MCP",
            symbol: "point.3.connected.trianglepath.dotted",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
            textColor: StudioTheme.primaryText,
            borderColor: StudioTheme.hairlineBorder,
            height: 28
        ) { [weak self] in self?.onOpenMcpConnect?() }
        mcpButton.identifier = .init("topbar.mcpButton")
        mcpButton.toolTip = "Open MCP Quick-Connect, Live Handshake Test & One-Click Deploy"

        mcpCopyButton = StudioActionButton(
            title: "Copy MCP Config",
            symbol: "doc.on.doc",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
            textColor: StudioTheme.secondaryText,
            borderColor: StudioTheme.hairlineBorder,
            height: 28,
            iconOnly: true
        ) { [weak self] in self?.onQuickCopyMcp?() }
        mcpCopyButton.identifier = .init("topbar.mcpCopyButton")
        mcpCopyButton.widthAnchor.constraint(equalToConstant: 28).isActive = true
        mcpCopyButton.toolTip = "Copy MCP JSON config to clipboard (⇧⌘C)"

        let mcpCluster = JourneyStyle.stack([mcpButton, mcpCopyButton], vertical: false, spacing: 3)

        firewallButton = StudioActionButton(
            title: "Safety",
            symbol: "shield.checkered",
            fill: .clear,
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 28,
            iconOnly: true
        ) { [weak self] in self?.onReviewFirewallBypass?() }
        let fwW = firewallButton.widthAnchor.constraint(equalToConstant: 30)
        fwW.isActive = true
        firewallFixedWidth = fwW
        firewallButton.toolTip = "TITAN Safety Firewall — All clear"

        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        spacer.setContentCompressionResistancePriority(.init(1), for: .horizontal)

        let row = JourneyStyle.stack([
            providerButton,
            autopilotPillButton,
            spacer,
            takeOverButton,
            planPillButton,
            mcpCluster,
            firewallButton
        ], vertical: false, spacing: 6)
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 18),
            row.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -16),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: 44)
        ])

        let divider = StudioTheme.rule()
        addSubview(divider)
        NSLayoutConstraint.activate([
            divider.leadingAnchor.constraint(equalTo: leadingAnchor),
            divider.trailingAnchor.constraint(equalTo: trailingAnchor),
            divider.bottomAnchor.constraint(equalTo: bottomAnchor)
        ])
    }

    func apply(
        providerModel: String,
        connectionStatus: String,
        isReady: Bool,
        kanban: StudioKanbanSnapshot,
        overlayActive: Bool,
        autopilot: StudioAutopilotSnapshot = .empty,
        firewall: StudioFirewallStatus = .empty,
        mcpExternalActive: Bool = false,
        mcpBinaryAvailable: Bool = true
    ) {
        if mcpExternalActive {
            mcpButton.setStyledTitle(
                "MCP Live",
                textColor: StudioTheme.mintStatus,
                fill: StudioTheme.mintStatus.withAlphaComponent(0.14),
                borderColor: StudioTheme.mintStatus.withAlphaComponent(0.45)
            )
            mcpButton.toolTip = "External MCP client is actively connected — click to inspect or deploy"
        } else if !mcpBinaryAvailable {
            mcpButton.setStyledTitle(
                "MCP",
                textColor: StudioTheme.amberLock,
                fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
                borderColor: StudioTheme.amberLock.withAlphaComponent(0.45)
            )
            mcpButton.toolTip = "MCP native binary not found — click to view setup & build instructions"
        } else {
            mcpButton.setStyledTitle(
                "MCP",
                textColor: StudioTheme.primaryText,
                fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
                borderColor: StudioTheme.hairlineBorder
            )
            mcpButton.toolTip = "Open MCP Quick-Connect, Live Handshake Test & One-Click Deploy"
        }
        let catches = firewall.blockedCount + firewall.quarantinedCount
        let needsFirewallAttention = !firewall.pendingBypasses.isEmpty || !firewall.frozenBots.isEmpty
        firewallButton.setIconOnly(!needsFirewallAttention, symbolPointSize: 13.5)
        firewallFixedWidth?.isActive = !needsFirewallAttention
        if !firewall.pendingBypasses.isEmpty {
            firewallButton.setStyledTitle("Review (\(firewall.pendingBypasses.count))", textColor: StudioTheme.coralDanger, fill: StudioTheme.elevatedSurface, borderColor: StudioTheme.coralDanger.withAlphaComponent(0.5))
            firewallButton.toolTip = "TITAN Safety Firewall: \(firewall.pendingBypasses.count) pending confirmation(s)"
        } else if !firewall.frozenBots.isEmpty {
            firewallButton.setStyledTitle("Frozen (\(firewall.frozenBots.count))", textColor: StudioTheme.coralDanger, fill: StudioTheme.elevatedSurface, borderColor: StudioTheme.coralDanger.withAlphaComponent(0.5))
            firewallButton.toolTip = "TITAN Safety Firewall: \(firewall.frozenBots.count) paused bot(s)"
        } else if catches > 0 {
            firewallButton.setStyledTitle("Safety", textColor: StudioTheme.amberLock, fill: .clear, borderColor: .clear)
            firewallButton.toolTip = "TITAN Safety Firewall active — \(catches) action(s) halted"
        } else {
            firewallButton.setStyledTitle("Safety", textColor: StudioTheme.mintStatus, fill: .clear, borderColor: .clear)
            firewallButton.toolTip = "TITAN Safety Firewall active — All clear"
        }

        providerButton.setStyledTitle(providerModel, textColor: StudioTheme.primaryText)
        let runtimeNote = overlayActive ? "Micro + Overlay live" : (isReady ? "Connected" : connectionStatus)
        providerButton.toolTip = "Model: \(providerModel) · \(runtimeNote) (⇧⌘M to switch)"

        if !autopilot.openEscalations.isEmpty {
            autopilotPillButton.isHidden = false
            autopilotPillButton.setStyledTitle("Needs Input (\(autopilot.openEscalations.count))", textColor: StudioTheme.coralDanger)
        } else if let m = autopilot.activeMission, m.status == "running" || m.status == "paused" {
            autopilotPillButton.isHidden = false
            let isPaused = m.status == "paused"
            autopilotPillButton.setStyledTitle(isPaused ? "Paused" : "Auto-Pilot Active", textColor: isPaused ? StudioTheme.amberLock : StudioTheme.mintStatus)
        } else {
            autopilotPillButton.isHidden = true
        }

        if kanban.humanOverrideActive {
            takeOverButton.isHidden = false
            takeOverButton.setStyledTitle("Resume Bots", textColor: StudioTheme.coralDanger)
            takeOverButton.toolTip = "Mac control is paused — click to resume bots"
        } else if let holder = kanban.guiLockHolder {
            takeOverButton.isHidden = false
            takeOverButton.setStyledTitle("Take Over", textColor: StudioTheme.amberLock)
            takeOverButton.toolTip = "Mac GUI in use by \(holder.owner) — click to take over (⌃⌥Esc)"
        } else {
            takeOverButton.isHidden = true
        }

        let meowStatus = MeowAccSession.shared.status
        if meowStatus.authenticated {
            planPillButton.isHidden = false
            planPillButton.setStyledTitle(
                meowStatus.planDisplayLabel,
                textColor: StudioTheme.secondaryText,
                fill: StudioTheme.elevatedSurface.withAlphaComponent(0.65),
                borderColor: StudioTheme.hairlineBorder
            )
            planPillButton.toolTip = "\(meowStatus.membershipBadgeText) — \(meowStatus.upgradeActionTitle)"
        } else {
            planPillButton.isHidden = true
        }
    }

    /// Flashes a crisp checkmark confirmation on the upper-right MCP copy icon and auto-resets cleanly.
    func flashMcpCopiedFeedback() {
        mcpCopyResetTimer?.invalidate()
        if let checkImg = NSImage(systemSymbolName: "checkmark", accessibilityDescription: "Copied MCP Config") {
            let cfg = NSImage.SymbolConfiguration(pointSize: 13, weight: .semibold, scale: .medium)
            mcpCopyButton.image = checkImg.withSymbolConfiguration(cfg) ?? checkImg
        }
        mcpCopyButton.setStyledTitle(
            "Copied MCP Config",
            textColor: StudioTheme.mintStatus,
            fill: StudioTheme.mintStatus.withAlphaComponent(0.14),
            borderColor: StudioTheme.mintStatus.withAlphaComponent(0.45)
        )
        mcpCopyButton.toolTip = "Copied MCP JSON config to clipboard"
        mcpCopyResetTimer = Timer.scheduledTimer(withTimeInterval: 1.8, repeats: false) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let copyImg = NSImage(systemSymbolName: "doc.on.doc", accessibilityDescription: "Copy MCP Config") {
                    let cfg = NSImage.SymbolConfiguration(pointSize: 13.5, weight: .medium, scale: .medium)
                    self.mcpCopyButton.image = copyImg.withSymbolConfiguration(cfg) ?? copyImg
                }
                self.mcpCopyButton.setStyledTitle(
                    "Copy MCP Config",
                    textColor: StudioTheme.secondaryText,
                    fill: StudioTheme.elevatedSurface.withAlphaComponent(0.75),
                    borderColor: StudioTheme.hairlineBorder
                )
                self.mcpCopyButton.toolTip = "Copy MCP JSON config to clipboard (⇧⌘C)"
            }
        }
    }

    func dispose() {
        mcpCopyResetTimer?.invalidate()
        mcpCopyResetTimer = nil
        providerButton.dispose()
        autopilotPillButton.dispose()
        planPillButton.dispose()
        mcpButton.dispose()
        mcpCopyButton.dispose()
        takeOverButton.dispose()
        firewallButton.dispose()
        onChooseWorkspace = nil
        onOpenModels = nil
        onOpenAccounts = nil
        onOpenBilling = nil
        onTakeOverOrResume = nil
        onPauseOrResumeAutopilot = nil
        onReviewFirewallBypass = nil
        onOpenMcpConnect = nil
        onQuickCopyMcp = nil
    }
}
