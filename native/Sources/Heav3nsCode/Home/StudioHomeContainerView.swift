// [LAYER: UI]
import AppKit

/// Unified Native Studio Home Shell composing:
/// - Left: `HomeNavigationRailView` (`MAJO`, `Kanban`, `IDE`, `Overlay` + live Bot Roster)
/// - Top: `HomeTopBarView` (Model pill + quiet safety status)
/// - Center: Active destination (`HomeBotChatView` default, `HomeKanbanBoardView`, `ideHubView`, or `HomeOverlayStudioView`)
@MainActor
final class StudioHomeContainerView: NSView {
    let navRail: HomeNavigationRailView
    let topBar = HomeTopBarView()
    let botChatView = HomeBotChatView()
    let kanbanBoardView = HomeKanbanBoardView()
    let overlayStudioView = HomeOverlayStudioView()

    private let ideHubView: NSView
    private let centerHost = NSView()
    private let runtime: SharedStudioRuntime
    private var currentDestination: HomeDestination = .bots
    private var selectedBotId: String = "ceo-parent"
    private var orgSubtitle: String
    private var firewallPopover: NSPopover?
    private var mcpPopover: NSPopover?
    private var mcpPopoverController: McpQuickConnectViewController?
    private var mcpScopeToWorkspace = false
    private var mcpLocalOnly = false

    var onChooseWorkspace: (() -> Void)?
    var onOpenModels: (() -> Void)?
    var onOpenAccounts: (() -> Void)?
    var onOpenBilling: (() -> Void)?
    var onOpenOps: (() -> Void)?
    var onOpenSwarmRadar: (() -> Void)?
    var onOpenChess: (() -> Void)?
    var onOpenShortcuts: (() -> Void)?

    var activeDestination: HomeDestination { currentDestination }
    var activeBotId: String { selectedBotId }

    init(
        runtime: SharedStudioRuntime? = nil,
        ideHubView: NSView,
        orgSubtitle: String,
        showSwarmRadar: Bool = true,
        startRuntimeImmediately: Bool = true
    ) {
        self.runtime = runtime ?? .shared
        self.ideHubView = ideHubView
        self.orgSubtitle = orgSubtitle
        self.navRail = HomeNavigationRailView(showSwarmRadar: showSwarmRadar)
        if !MeowAccSession.shared.canAccessBots {
            self.currentDestination = .ide
        }
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.canvasBackground.cgColor
        buildLayout()
        wireCallbacks()
        if startRuntimeImmediately {
            self.runtime.ensureStarted()
        }
        renderState()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    private func buildLayout() {
        centerHost.translatesAutoresizingMaskIntoConstraints = false
        ideHubView.translatesAutoresizingMaskIntoConstraints = false
        centerHost.setContentHuggingPriority(.init(1), for: .horizontal)
        centerHost.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        centerHost.setContentHuggingPriority(.init(1), for: .vertical)

        let rightColumn = JourneyStyle.stack([topBar, centerHost], spacing: 0)
        rightColumn.setContentHuggingPriority(.init(1), for: .horizontal)
        rightColumn.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        topBar.widthAnchor.constraint(equalTo: rightColumn.widthAnchor).isActive = true
        centerHost.widthAnchor.constraint(equalTo: rightColumn.widthAnchor).isActive = true

        let shell = JourneyStyle.stack([navRail, rightColumn], vertical: false, spacing: 0)
        shell.alignment = .top
        shell.distribution = .fill
        addSubview(shell)
        JourneyStyle.pin(shell, to: self)
        navRail.heightAnchor.constraint(equalTo: shell.heightAnchor).isActive = true
        rightColumn.heightAnchor.constraint(equalTo: shell.heightAnchor).isActive = true

        for v in [botChatView, kanbanBoardView, ideHubView, overlayStudioView] {
            centerHost.addSubview(v)
            JourneyStyle.pin(v, to: centerHost)
        }
        applyVisibleCenterView()
    }

    private func applyVisibleCenterView() {
        botChatView.isHidden = currentDestination != .bots
        kanbanBoardView.isHidden = currentDestination != .board
        ideHubView.isHidden = currentDestination != .ide
        overlayStudioView.isHidden = currentDestination != .overlay
    }

    func selectDestination(_ dest: HomeDestination) {
        currentDestination = dest
        applyVisibleCenterView()
        switch dest {
        case .bots:
            runtime.loadThread(botId: selectedBotId)
        case .board:
            runtime.refreshKanban()
        case .ide, .overlay:
            break
        }
        renderState()
    }

    func selectBot(_ botId: String) {
        selectedBotId = botId
        if currentDestination != .bots {
            selectDestination(.bots)
        } else {
            runtime.loadThread(botId: botId)
            renderState()
        }
    }

    func updateOrgSubtitle(_ subtitle: String) {
        orgSubtitle = subtitle
        renderState()
    }

    /// Updates account/workspace chrome in place without tearing down the active destination or composer draft.
    func syncMembershipChrome(orgSubtitle: String, showSwarmRadar: Bool) {
        self.orgSubtitle = orgSubtitle
        navRail.setSwarmRadarVisible(showSwarmRadar)
        applyVisibleCenterView()
        renderState()
    }

    func toggleSidebar() {
        navRail.toggleCollapsed()
    }

    private func wireCallbacks() {
        runtime.onStateChanged = { [weak self] in self?.renderState() }

        navRail.onSelectDestination = { [weak self] dest in
            guard let self else { return }
            if dest == .bots {
                self.selectedBotId = "ceo-parent"
                self.runtime.selectDirectChat()
            }
            self.selectDestination(dest)
        }
        navRail.onSelectProject = { [weak self] projectId in
            guard let self else { return }
            self.selectedBotId = "ceo-parent"
            self.runtime.selectProject(projectId)
            self.selectDestination(.bots)
        }
        navRail.onCreateProject = { [weak self] in
            guard let self else { return }
            self.selectedBotId = "ceo-parent"
            self.runtime.enterNewProjectDraft()
            self.selectDestination(.bots)
            self.botChatView.focusComposer()
        }
        navRail.onOpenProjectFolder = { [weak self] projectId in
            self?.runtime.openProjectFolder(projectId: projectId)
        }
        navRail.onRenameProject = { [weak self] projectId in
            self?.presentRenameProjectSheet(projectId: projectId)
        }
        navRail.onArchiveProject = { [weak self] projectId in
            self?.runtime.archiveProject(projectId: projectId)
        }
        navRail.onOpenOps = { [weak self] in self?.onOpenOps?() }
        navRail.onOpenBilling = { [weak self] in self?.onOpenBilling?() }
        navRail.onOpenSwarmRadar = { [weak self] in self?.onOpenSwarmRadar?() }
        navRail.onOpenChess = { [weak self] in self?.onOpenChess?() }
        navRail.onOpenShortcuts = { [weak self] in self?.onOpenShortcuts?() }
        navRail.onOpenSettings = { [weak self] in self?.onOpenAccounts?() }

        topBar.onChooseWorkspace = { [weak self] in self?.onChooseWorkspace?() }
        topBar.onOpenModels = { [weak self] in self?.onOpenModels?() }
        topBar.onOpenAccounts = { [weak self] in self?.onOpenAccounts?() }
        topBar.onOpenBilling = { [weak self] in self?.onOpenBilling?() }
        topBar.onTakeOverOrResume = { [weak self] in self?.toggleHumanTakeOver() }
        topBar.onPauseOrResumeAutopilot = { [weak self] in self?.toggleAutopilotPause() }
        topBar.onReviewFirewallBypass = { [weak self] in self?.presentFirewallBypassReviewSheet() }
        topBar.onOpenMcpConnect = { [weak self] in self?.toggleMcpQuickConnectPopover() }
        topBar.onQuickCopyMcp = { [weak self] in self?.copyMcpConfigToClipboard() }

        botChatView.onSendDirectChat = { [weak self] prompt in
            self?.selectedBotId = "ceo-parent"
            self?.runtime.sendDirectChat(prompt: prompt)
        }
        botChatView.onStartNewDirectChat = { [weak self] in
            self?.selectedBotId = "ceo-parent"
            self?.runtime.startNewDirectChat()
            self?.botChatView.focusComposer()
        }
        botChatView.onSelectDirectSession = { [weak self] sessionId in
            self?.selectedBotId = "ceo-parent"
            self?.runtime.selectDirectSession(sessionId)
        }
        botChatView.onRenameDirectSession = { [weak self] sessionId in
            self?.presentRenameDirectSessionSheet(sessionId: sessionId)
        }
        botChatView.onArchiveDirectSession = { [weak self] sessionId in
            self?.runtime.archiveDirectSession(sessionId: sessionId)
        }
        botChatView.onOpenDirectChatFolder = { [weak self] in
            self?.runtime.openDirectChatFolder()
        }
        botChatView.onOpenDeliverableFile = { [weak self] path in
            self?.runtime.openDeliverableFile(path: path)
        }
        botChatView.onCopyFolderPath = { [weak self] path in
            self?.runtime.copyFolderPathToClipboard(path)
        }
        botChatView.onSendProjectMessage = { [weak self] prompt in
            self?.selectedBotId = "ceo-parent"
            self?.runtime.sendProjectMessage(prompt: prompt)
        }
        botChatView.onSendChat = { [weak self] botId, prompt in
            self?.runtime.sendBotChat(botId: botId, prompt: prompt)
        }
        botChatView.onLaunchProject = { [weak self] projectId in
            self?.runtime.launchProject(projectId: projectId)
        }
        botChatView.onAbortProject = { [weak self] projectId in
            self?.runtime.abortProject(projectId: projectId)
        }
        botChatView.onOpenProjectFolder = { [weak self] projectId in
            self?.runtime.openProjectFolder(projectId: projectId)
        }
        botChatView.onReconcileProject = { [weak self] projectId in
            self?.runtime.reconcileProject(projectId: projectId)
        }
        botChatView.onRenameProject = { [weak self] projectId in
            self?.presentRenameProjectSheet(projectId: projectId)
        }
        botChatView.onArchiveProject = { [weak self] projectId in
            self?.runtime.archiveProject(projectId: projectId)
        }
        botChatView.onResolveEscalation = { [weak self] escId in
            self?.presentResolveEscalationSheet(escalationId: escId)
        }
        botChatView.onPauseOrResumeAutopilot = { [weak self] in self?.toggleAutopilotPause() }
        botChatView.onOpenIDE = { [weak self] in self?.selectDestination(.ide) }
        botChatView.onOpenOverlay = { [weak self] in self?.selectDestination(.overlay) }

        kanbanBoardView.onMoveCard = { [weak self] jobId, col in
            self?.runtime.moveKanbanCard(jobId: jobId, to: col)
        }
        kanbanBoardView.onRefresh = { [weak self] in
            self?.runtime.reconcileOrchestration()
        }
        kanbanBoardView.onTakeOverOrResume = { [weak self] in self?.toggleHumanTakeOver() }
        kanbanBoardView.onQueueDocsSync = { [weak self] in self?.runtime.queueDocsSyncJob() }
        kanbanBoardView.onVerifyPhaseGate = { [weak self] passed in
            self?.runtime.verifyPhaseGate(passed: passed)
        }

        overlayStudioView.onToggleWindowOverlay = { [weak self] in
            guard let self else { return }
            guard MeowAccSession.shared.canAccessOverlay else { self.selectDestination(.overlay); return }
            self.runtime.toggleWindowOverlay()
        }
        overlayStudioView.onToggleHandsFree = { [weak self] in
            guard let self else { return }
            guard MeowAccSession.shared.canAccessOverlay else { self.selectDestination(.overlay); return }
            self.runtime.toggleHandsFreeVoice()
        }
        overlayStudioView.onEmergencyStop = { [weak self] in self?.runtime.emergencyTakeOver() }
        overlayStudioView.onResumeAgent = { [weak self] in self?.runtime.resumeGuiLane() }
        overlayStudioView.onSelectFocusScreenMode = { [weak self] mode in
            self?.runtime.ensureOverlayCoordinator().selectFocusScreenMode(mode)
            self?.renderState()
        }
        overlayStudioView.onToggleReticle = { [weak self] enabled in
            guard let coord = self?.runtime.ensureOverlayCoordinator() else { return }
            coord.state.setReticleEnabled(enabled)
            coord.persistPreferences()
            self?.renderState()
        }
        overlayStudioView.onToggleAutoShowExternal = { [weak self] enabled in
            self?.runtime.ensureOverlayCoordinator().setAutoShowOnExternalPresence(enabled)
            self?.renderState()
        }
        overlayStudioView.onToggleAutoOverride = { [weak self] enabled in
            guard let coord = self?.runtime.ensureOverlayCoordinator() else { return }
            coord.state.setAutoHumanOverrideEnabled(enabled)
            coord.persistPreferences()
            self?.renderState()
        }
        overlayStudioView.onRefreshPermissions = { [weak self] in self?.renderState() }
        overlayStudioView.onOpenAccessibilitySettings = { MacOSPermissionsManager().openSystemSettingsPane(for: "accessibility") }
        overlayStudioView.onOpenScreenRecordingSettings = { MacOSPermissionsManager().openSystemSettingsPane(for: "screen") }
    }

    private func toggleAutopilotPause() {
        if runtime.autopilot.activeMission?.status == "paused" {
            runtime.resumeAutopilot()
        } else if runtime.autopilot.activeMission?.status == "running" {
            runtime.pauseAutopilot()
        } else {
            selectBot("ceo-parent")
        }
    }

    func startNewDirectChatFromShortcut() {
        selectedBotId = "ceo-parent"
        runtime.startNewDirectChat()
        selectDestination(.bots)
        botChatView.focusComposer()
    }

    func startNewProjectFromShortcut() {
        selectedBotId = "ceo-parent"
        runtime.enterNewProjectDraft()
        selectDestination(.bots)
        botChatView.focusComposer()
    }

    func openActiveFilesFolderFromMenu() {
        if let pid = runtime.activeProjectId {
            runtime.openProjectFolder(projectId: pid)
        } else {
            runtime.openDirectChatFolder()
        }
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if flags == .command, let chars = event.charactersIgnoringModifiers {
            switch chars {
            case "1": selectDestination(.bots); return true
            case "3": selectDestination(.ide); return true
            case "4": selectDestination(.overlay); return true
            case "b", "B": toggleSidebar(); return true
            case "k", "K": presentQuickSwitcher(); return true
            case "n", "N":
                startNewDirectChatFromShortcut()
                return true
            default: break
            }
        } else if flags == [.command, .shift], let chars = event.charactersIgnoringModifiers {
            switch chars.lowercased() {
            case "n":
                startNewProjectFromShortcut()
                return true
            case "c":
                copyMcpConfigToClipboard()
                return true
            default:
                break
            }
        }
        return super.performKeyEquivalent(with: event)
    }

    func presentQuickSwitcher() {
        let alert = NSAlert()
        alert.messageText = "MAJO Studio Quick Switcher (⌘K)"
        alert.informativeText = "Jump instantly to any Direct Chat, Project, files folder, or workspace view."
        let popup = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 340, height: 26))
        var actions: [(String, () -> Void)] = [
            ("✨ + New Direct Chat (⌘N)", { [weak self] in
                self?.startNewDirectChatFromShortcut()
            }),
            ("📁 + New Project · Team Builder (⇧⌘N)", { [weak self] in
                self?.startNewProjectFromShortcut()
            }),
            ("📂 Open Direct Chat Files Folder (\(runtime.deliverablesLocationLabel)/Direct Chat)", { [weak self] in
                self?.runtime.openDirectChatFolder()
            }),
            ("💻 IDE Workspaces (⌘3)", { [weak self] in self?.selectDestination(.ide) }),
            ("✨ Hands-Free & Window Overlay (⌘4)", { [weak self] in self?.selectDestination(.overlay) }),
            ("🧠 Model & Provider… (⇧⌘M)", { [weak self] in self?.onOpenModels?() }),
            ("🔌 MCP Quick-Connect & Deploy…", { [weak self] in self?.toggleMcpQuickConnectPopover() }),
            ("📋 Copy MCP JSON Config (⇧⌘C)", { [weak self] in self?.copyMcpConfigToClipboard() }),
            ("👤 Manage MEOW/ACC Account…", { [weak self] in self?.onOpenBilling?() }),
            ("📂 Open IDE Workspace… (⌘O)", { [weak self] in self?.onChooseWorkspace?() }),
            ("🎙️ Toggle Hands-Free Voice (⌥V)", { [weak self] in
                self?.runtime.toggleHandsFreeVoice()
            }),
            ("✋ Take Over / Resume Mac GUI (⌃⌥Esc)", { [weak self] in self?.toggleHumanTakeOver() })
        ]
        for proj in runtime.projects.prefix(10) {
            let pid = proj.id
            actions.append(("📁 Project: \(proj.title) (\(proj.phase.displayLabel))", { [weak self] in
                guard let self else { return }
                self.selectedBotId = "ceo-parent"
                self.runtime.selectProject(pid)
                self.selectDestination(.bots)
            }))
        }
        for sess in runtime.directSessions.prefix(8) {
            let sid = sess.id
            actions.append(("💬 Chat: \(sess.title)", { [weak self] in
                guard let self else { return }
                guard MeowAccSession.shared.canAccessBots else { self.selectDestination(.bots); return }
                self.selectedBotId = "ceo-parent"
                self.runtime.selectDirectSession(sid)
                self.selectDestination(.bots)
            }))
        }
        popup.addItems(withTitles: actions.map(\.0))
        alert.accessoryView = popup
        alert.addButton(withTitle: "Jump")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn {
            let idx = popup.indexOfSelectedItem
            if actions.indices.contains(idx) { actions[idx].1() }
        }
    }

    private func presentRenameProjectSheet(projectId: String) {
        guard let proj = runtime.projects.first(where: { $0.id == projectId }) else { return }
        let alert = NSAlert()
        alert.messageText = "Rename Project"
        alert.informativeText = "Updates both the Project name and its folder inside \(runtime.deliverablesLocationLabel)/Projects automatically."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 320, height: 26))
        field.stringValue = proj.title
        alert.accessoryView = field
        alert.addButton(withTitle: "Rename")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn {
            let next = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if !next.isEmpty, next != proj.title {
                runtime.renameProject(projectId: projectId, title: next)
            }
        }
    }

    private func presentRenameDirectSessionSheet(sessionId: String) {
        guard let sess = runtime.directSessions.first(where: { $0.id == sessionId }) else { return }
        let alert = NSAlert()
        alert.messageText = "Rename Chat"
        alert.informativeText = "Give this Direct Chat conversation a clearer title."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 320, height: 26))
        field.stringValue = sess.title
        alert.accessoryView = field
        alert.addButton(withTitle: "Rename")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn {
            let next = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if !next.isEmpty, next != sess.title {
                runtime.renameDirectSession(sessionId: sessionId, title: next)
            }
        }
    }

    private func toggleHumanTakeOver() {
        if runtime.kanban.humanOverrideActive {
            runtime.resumeGuiLane()
        } else {
            runtime.emergencyTakeOver(reason: "studio_topbar_take_over")
        }
    }

    func currentMcpLaunchOptions() -> McpLaunchOptions {
        let binURL = EngineManager.shared.resolveNativeMcpBinary()
        let activeWorkspace: String?
        if let proj = runtime.activeProject, !proj.workspacePath.isEmpty {
            activeWorkspace = proj.workspacePath
        } else {
            let directPath = runtime.resolvedDirectChatFolderPath()
            activeWorkspace = directPath.isEmpty ? runtime.studioFolder.path : directPath
        }
        return McpLaunchOptions(
            binaryPath: binURL?.path,
            workspacePath: activeWorkspace,
            scopeToWorkspace: mcpScopeToWorkspace,
            localOnly: mcpLocalOnly,
            allowDirectTools: false
        )
    }

    @discardableResult
    func copyMcpConfigToClipboard(format: McpConfigFormat = .universalJSON) -> String {
        let snippet = McpDeployService.renderSnippet(format: format, options: currentMcpLaunchOptions())
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(snippet, forType: .string)
        topBar.flashMcpCopiedFeedback()
        return snippet
    }

    func toggleMcpQuickConnectPopover() {
        if let existing = mcpPopover, existing.isShown {
            existing.performClose(nil)
            mcpPopoverController?.dispose()
            mcpPopoverController = nil
            mcpPopover = nil
            return
        }
        firewallPopover?.performClose(nil)
        mcpPopoverController?.dispose()
        let opts = currentMcpLaunchOptions()
        let isExternalMcp = runtime.overlayCoordinator?.state.externalPresence.map {
            $0.active && $0.source.lowercased() == "mcp"
        } ?? false
        let vc = McpQuickConnectViewController(options: opts, externalMcpActive: isExternalMcp)
        vc.onCopiedSnippet = { [weak self] _ in
            self?.topBar.flashMcpCopiedFeedback()
        }
        vc.onOptionsChanged = { [weak self] updated in
            self?.mcpScopeToWorkspace = updated.scopeToWorkspace
            self?.mcpLocalOnly = updated.localOnly
        }
        let pop = NSPopover()
        pop.behavior = .transient
        pop.appearance = NSAppearance(named: .darkAqua)
        pop.contentViewController = vc
        pop.contentSize = NSSize(width: 432, height: 500)
        pop.show(relativeTo: topBar.mcpAnchorView.bounds, of: topBar.mcpAnchorView, preferredEdge: .minY)
        mcpPopoverController = vc
        mcpPopover = pop
    }

    private func presentFirewallBypassReviewSheet() {
        guard let ticket = runtime.firewall.pendingBypasses.first else {
            if let existing = firewallPopover, existing.isShown {
                existing.performClose(nil)
                return
            }
            mcpPopover?.performClose(nil)
            mcpPopoverController?.dispose()
            mcpPopoverController = nil
            mcpPopover = nil
            let pop = NSPopover()
            pop.behavior = .transient
            pop.appearance = NSAppearance(named: .darkAqua)
            let vc = NSViewController()
            let title = StudioTheme.label("TITAN-FIREWALL Active", size: 13, weight: .semibold, color: StudioTheme.mintStatus)
            let sub = StudioTheme.label("Zero pending bypasses.", size: 12, color: StudioTheme.primaryText)
            let stats = StudioTheme.label(
                "Inspected: \(runtime.firewall.totalInspected) · Blocked: \(runtime.firewall.blockedCount)\nProd/DB catches: \(runtime.firewall.prodDbCatches) · Auto-rewinds: \(runtime.firewall.autoRewindsTriggered)",
                size: 11.5, color: StudioTheme.secondaryText
            )
            let stack = JourneyStyle.stack([title, sub, stats], spacing: 6)
            stack.edgeInsets = NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
            let container = NSView(frame: NSRect(x: 0, y: 0, width: 280, height: 92))
            container.addSubview(stack)
            JourneyStyle.pin(stack, to: container, inset: 0)
            vc.view = container
            pop.contentViewController = vc
            pop.contentSize = NSSize(width: 280, height: 92)
            pop.show(relativeTo: topBar.firewallAnchorView.bounds, of: topBar.firewallAnchorView, preferredEdge: .minY)
            firewallPopover = pop
            return
        }
        let alert = NSAlert()
        alert.messageText = "TITAN-FIREWALL Confirmation Required (\(ticket.agentId))"
        alert.informativeText = "Action: \(ticket.action)\nTarget: \(ticket.targetPreview)\nReason: \(ticket.reason)\n\nIdentify the cause of action to approve a 1-time scoped bypass (unfreezing the bot) or deny & guide the bot to prevent deadlocks."
        let causeField = NSTextField(frame: NSRect(x: 0, y: 0, width: 340, height: 26))
        causeField.placeholderString = "Cause of action / human guidance (required)"
        alert.accessoryView = causeField
        if ticket.bypassable {
            alert.addButton(withTitle: "Approve 1-Time Bypass & Unfreeze")
        }
        alert.addButton(withTitle: "Deny & Guide Bot")
        alert.addButton(withTitle: "Cancel")
        let response = alert.runModal()
        let cause = causeField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveCause = cause.isEmpty ? "Confirmed via TITAN Studio Review Sheet" : cause
        if ticket.bypassable && response == .alertFirstButtonReturn {
            runtime.approveFirewallBypass(ticketId: ticket.id, causeOfAction: effectiveCause)
        } else if (ticket.bypassable && response == .alertSecondButtonReturn)
            || (!ticket.bypassable && response == .alertFirstButtonReturn) {
            runtime.denyFirewallBypass(ticketId: ticket.id, causeOfAction: effectiveCause)
        }
    }

    private func presentResolveEscalationSheet(escalationId: String) {
        let alert = NSAlert()
        alert.messageText = "Resolve CEO Escalation Gate"
        alert.informativeText = "Provide authorization, decision, or follow-up guidance so Parent CEO can resume Auto-Pilot."
        let noteField = NSTextField(frame: NSRect(x: 0, y: 0, width: 320, height: 26))
        noteField.placeholderString = "Resolution note (e.g. Auth refreshed / Approved)"
        alert.accessoryView = noteField
        alert.addButton(withTitle: "Resolve & Resume")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn {
            let note = noteField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            runtime.resolveEscalation(id: escalationId, note: note.isEmpty ? "Approved by user" : note)
        }
    }

    func renderState() {
        let bots = runtime.bots
        let activeBot = bots.first { $0.id == selectedBotId } ?? bots.first ?? StudioBotProfile.defaults[0]
        selectedBotId = activeBot.id

        let activeProject = activeBot.id == "ceo-parent" ? runtime.activeProject : nil
        let isDraftProject = activeBot.id == "ceo-parent" && activeProject == nil && runtime.projectDraftMode
        let activeDirect = (activeBot.id == "ceo-parent" && activeProject == nil && !isDraftProject) ? runtime.activeDirectSession : nil

        navRail.apply(
            destination: currentDestination,
            projects: runtime.projects,
            activeProjectId: activeProject?.id,
            isProjectDraftActive: isDraftProject,
            kanban: runtime.kanban,
            orgSubtitle: orgSubtitle
        )
        let externalMcpActive = runtime.overlayCoordinator?.state.externalPresence.map {
            $0.active && $0.source.lowercased() == "mcp"
        } ?? false
        let mcpBinaryAvailable = EngineManager.shared.resolveNativeMcpBinary() != nil
        topBar.apply(
            providerModel: runtime.activeProviderModel,
            connectionStatus: runtime.connectionStatus,
            isReady: runtime.client.isReady,
            kanban: runtime.kanban,
            overlayActive: runtime.overlayCoordinator?.isOverlayActive == true,
            autopilot: runtime.autopilot,
            firewall: runtime.firewall,
            mcpExternalActive: externalMcpActive,
            mcpBinaryAvailable: mcpBinaryAvailable
        )
        let displayedMessages: [StudioBotMessage]
        let isWorking: Bool
        if let proj = activeProject {
            displayedMessages = runtime.projectThreads[proj.id] ?? []
            isWorking = runtime.workingProjectIds.contains(proj.id)
        } else if isDraftProject {
            displayedMessages = []
            isWorking = runtime.pendingDraftProjectPrompt != nil
        } else if let direct = activeDirect {
            displayedMessages = runtime.directThreads[direct.id] ?? []
            isWorking = runtime.workingDirectSessionIds.contains(direct.id)
        } else {
            displayedMessages = runtime.threads[activeBot.id] ?? []
            isWorking = runtime.workingBotIds.contains(activeBot.id)
                || (activeBot.id == "ceo-parent" && runtime.pendingDraftDirectPrompt != nil)
        }
        botChatView.apply(
            bot: activeBot,
            messages: displayedMessages,
            kanban: runtime.kanban,
            autopilot: runtime.autopilot,
            isWorking: isWorking,
            projects: runtime.projects,
            activeProject: activeProject,
            projectDraftMode: isDraftProject,
            directSessions: runtime.directSessions,
            activeDirectSession: activeDirect,
            deliverablesLocationLabel: runtime.deliverablesLocationLabel,
            directChatWorkspacePath: runtime.resolvedDirectChatFolderPath(),
            directChatFileCount: runtime.directChatFileCount,
            directChatRecentFiles: runtime.directChatRecentFiles,
            projectFileCounts: runtime.projectFileCounts,
            projectRecentFiles: runtime.projectRecentFiles
        )
        kanbanBoardView.apply(kanban: runtime.kanban, blackboard: runtime.blackboard, autopilot: runtime.autopilot)
        overlayStudioView.apply(coordinator: runtime.overlayCoordinator, kanban: runtime.kanban)
    }

    func dispose() {
        firewallPopover?.performClose(nil)
        firewallPopover = nil
        mcpPopover?.performClose(nil)
        mcpPopover = nil
        mcpPopoverController?.dispose()
        mcpPopoverController = nil
        navRail.dispose()
        topBar.dispose()
        botChatView.dispose()
        kanbanBoardView.dispose()
        overlayStudioView.dispose()
        onChooseWorkspace = nil
        onOpenModels = nil
        onOpenAccounts = nil
        onOpenBilling = nil
        onOpenOps = nil
        onOpenSwarmRadar = nil
        onOpenChess = nil
        onOpenShortcuts = nil
    }
}
