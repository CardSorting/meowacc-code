// [LAYER: UI]
import AppKit

/// Centered, calm singular chat workspace powering two clean modes:
/// 1. **MAJO Direct Chat** (startup default): a standard conversational assistant like ChatGPT
///    that NEVER triggers task formation, team building, or swarming.
/// 2. **Project Chat** (selected from the Discord-style Projects rail or `+`): a self-contained
///    singular chat window with MAJO Team Builder onboarding, walkthrough discovery prompts,
///    deliberation-first scoping, and explicit Launch Team execution.
final class HomeBotChatView: NSView, NSTextViewDelegate {
    var onSendDirectChat: ((String) -> Void)?
    var onStartNewDirectChat: (() -> Void)?
    var onSelectDirectSession: ((String) -> Void)?
    var onRenameDirectSession: ((String) -> Void)?
    var onArchiveDirectSession: ((String) -> Void)?
    var onOpenDirectChatFolder: (() -> Void)?
    var onOpenDeliverableFile: ((String) -> Void)?
    var onCopyFolderPath: ((String) -> Void)?
    var onSendProjectMessage: ((String) -> Void)?
    var onSendChat: ((String, String) -> Void)?
    var onResolveEscalation: ((String) -> Void)?
    var onPauseOrResumeAutopilot: (() -> Void)?
    var onLaunchProject: ((String) -> Void)?
    var onAbortProject: ((String) -> Void)?
    var onOpenProjectFolder: ((String) -> Void)?
    var onReconcileProject: ((String) -> Void)?
    var onRenameProject: ((String) -> Void)?
    var onArchiveProject: ((String) -> Void)?
    var onOpenIDE: (() -> Void)?
    var onOpenOverlay: (() -> Void)?

    private var activeBot: StudioBotProfile = StudioBotProfile.defaults[0]
    var projects: [StudioProjectRecord] = []
    var activeProject: StudioProjectRecord?
    var projectDraftMode = false
    var directSessions: [StudioDirectChatSession] = []
    var activeDirectSession: StudioDirectChatSession?
    var deliverablesLocationLabel = "Desktop/MAJO"
    var directChatWorkspacePath = ""
    var directChatRecentFiles: [StudioDeliverableFile] = []
    var projectRecentFiles: [String: [StudioDeliverableFile]] = [:]
    private var currentSessionDraftKey = "direct:new"
    private var draftsBySessionKey = [String: String]()
    private var openEscalationId: String?

    private let titleLabel = StudioTheme.label("MAJO", size: 20, weight: .semibold, color: StudioTheme.primaryText)
    private let stagePillLabel = StudioTheme.label("", size: 11, weight: .semibold, color: StudioTheme.warmAccent)
    private let stagePillCard = StudioTheme.card(fill: StudioTheme.activeNavSurface, border: StudioTheme.warmAccent.withAlphaComponent(0.35), radius: 7)
    var directChatsBtn: StudioActionButton!
    private var newDirectChatBtn: StudioActionButton!
    private let roleLabel = StudioTheme.label("Conversational assistant", size: 12.5, color: StudioTheme.secondaryText)
    var openFolderBtn: StudioActionButton!
    var projectActionsBtn: StudioActionButton!

    private let escalationBanner = StudioTheme.card(fill: StudioTheme.elevatedSurface, border: StudioTheme.coralDanger, radius: 10)
    private let escalationLabel = StudioTheme.label("", size: 12, weight: .medium, color: StudioTheme.primaryText)
    private var resolveEscalationBtn: StudioActionButton!

    let messagesStack = NSStackView()
    private let scrollView = NSScrollView()
    private let promptTextView = NSTextView()
    private let composerPlaceholder: NSTextField = {
        let lbl = NSTextField(labelWithString: "Message MAJO… (⌘↩ to send)")
        lbl.font = .systemFont(ofSize: 13.5)
        lbl.textColor = StudioTheme.secondaryText
        lbl.lineBreakMode = .byTruncatingTail
        lbl.translatesAutoresizingMaskIntoConstraints = false
        return lbl
    }()

    private var sendBtn: StudioActionButton!
    private let composerHintLabel = StudioTheme.label("Direct Chat · conversational & native tools", size: 11, color: StudioTheme.secondaryText)

    private struct MessagesRenderFingerprint: Equatable {
        let botId: String
        let activeProject: StudioProjectRecord?
        let activeDirectSessionId: String?
        let projectDraftMode: Bool
        let isWorking: Bool
        let missionStatus: String?
        let missionActiveCount: Int
        let missionDoneCount: Int
        let messages: [StudioBotMessage]
    }

    private var lastRenderedFingerprint: MessagesRenderFingerprint?
    private(set) var messagesRebuildCount = 0

    private var headerButtons = [StudioActionButton]()
    private var footerButtons = [StudioActionButton]()
    private var starterButtons = [StudioActionButton]()
    var proposalButtons = [StudioActionButton]()

    override init(frame: NSRect) {
        super.init(frame: frame)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.canvasBackground.cgColor
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    var isProjectSession: Bool {
        activeBot.id == "ceo-parent" && (activeProject != nil || projectDraftMode)
    }

    private func buildLayout() {
        stagePillCard.addSubview(stagePillLabel)
        NSLayoutConstraint.activate([
            stagePillLabel.leadingAnchor.constraint(equalTo: stagePillCard.leadingAnchor, constant: 8),
            stagePillLabel.trailingAnchor.constraint(equalTo: stagePillCard.trailingAnchor, constant: -8),
            stagePillLabel.topAnchor.constraint(equalTo: stagePillCard.topAnchor, constant: 3),
            stagePillLabel.bottomAnchor.constraint(equalTo: stagePillCard.bottomAnchor, constant: -3)
        ])
        stagePillCard.isHidden = true

        directChatsBtn = StudioActionButton(
            title: "Chats ▾",
            symbol: "clock.arrow.circlepath",
            fill: StudioTheme.elevatedSurface,
            textColor: StudioTheme.secondaryText,
            borderColor: StudioTheme.hairlineBorder,
            height: 24
        ) { [weak self] in
            self?.presentDirectChatsMenu()
        }
        directChatsBtn.toolTip = "Switch between recent Direct Chats or start a new chat"
        directChatsBtn.isHidden = true

        newDirectChatBtn = StudioActionButton(
            title: "New Chat",
            symbol: "square.and.pencil",
            fill: .clear,
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 28,
            iconOnly: true
        ) { [weak self] in
            self?.onStartNewDirectChat?()
        }
        newDirectChatBtn.widthAnchor.constraint(equalToConstant: 30).isActive = true
        newDirectChatBtn.toolTip = "Start a new Direct Chat"

        openFolderBtn = StudioActionButton(
            title: "Files",
            symbol: "folder",
            fill: StudioTheme.elevatedSurface,
            textColor: StudioTheme.secondaryText,
            borderColor: StudioTheme.hairlineBorder,
            height: 24
        ) { [weak self] in
            self?.handleOpenFolderButtonTap()
        }
        openFolderBtn.toolTip = "Open files folder in Finder"
        openFolderBtn.isHidden = false

        projectActionsBtn = StudioActionButton(
            title: "Project Options",
            symbol: "ellipsis.circle",
            fill: .clear,
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 28,
            iconOnly: true
        ) { [weak self] in
            self?.presentProjectActionsMenu()
        }
        projectActionsBtn.widthAnchor.constraint(equalToConstant: 30).isActive = true
        projectActionsBtn.toolTip = "Project folder and archive options"
        projectActionsBtn.isHidden = true
        headerButtons = [directChatsBtn, newDirectChatBtn, openFolderBtn, projectActionsBtn]

        roleLabel.maximumNumberOfLines = 1
        roleLabel.lineBreakMode = .byTruncatingTail
        let titleLine = JourneyStyle.stack([titleLabel, stagePillCard, directChatsBtn], vertical: false, spacing: 8)
        let titleCol = JourneyStyle.stack([titleLine, roleLabel], spacing: 2)
        let spacer = NSView(); spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let headerRow = JourneyStyle.stack([titleCol, spacer, newDirectChatBtn, openFolderBtn, projectActionsBtn], vertical: false, spacing: 6)

        resolveEscalationBtn = StudioTheme.warmCTAButton("Respond", symbol: "checkmark.shield") { [weak self] in
            if let id = self?.openEscalationId { self?.onResolveEscalation?(id) }
        }
        let escRow = JourneyStyle.stack([escalationLabel, NSView(), resolveEscalationBtn], vertical: false, spacing: 10)
        escalationBanner.addSubview(escRow)
        JourneyStyle.pin(escRow, to: escalationBanner, inset: 10)
        escalationBanner.isHidden = true

        messagesStack.orientation = .vertical
        messagesStack.alignment = .leading
        messagesStack.spacing = 12
        messagesStack.translatesAutoresizingMaskIntoConstraints = false

        let docContainer = StudioFlippedView()
        docContainer.translatesAutoresizingMaskIntoConstraints = false
        docContainer.addSubview(messagesStack)
        JourneyStyle.pin(messagesStack, to: docContainer, inset: 4)

        scrollView.documentView = docContainer
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = false
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        docContainer.widthAnchor.constraint(equalTo: scrollView.contentView.widthAnchor).isActive = true

        let composerCard = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 14)
        promptTextView.isRichText = false
        promptTextView.font = .systemFont(ofSize: 14)
        promptTextView.textColor = StudioTheme.primaryText
        promptTextView.insertionPointColor = StudioTheme.warmAccent
        promptTextView.backgroundColor = .clear
        promptTextView.drawsBackground = false
        promptTextView.delegate = self
        promptTextView.textContainerInset = NSSize(width: 4, height: 6)
        promptTextView.setAccessibilityLabel("Message composer")

        let promptScroll = NSScrollView()
        promptScroll.documentView = promptTextView
        promptScroll.hasVerticalScroller = true
        promptScroll.autohidesScrollers = true
        promptScroll.drawsBackground = false
        promptScroll.translatesAutoresizingMaskIntoConstraints = false
        promptScroll.heightAnchor.constraint(equalToConstant: 72).isActive = true

        composerPlaceholder.maximumNumberOfLines = 1
        composerPlaceholder.lineBreakMode = .byTruncatingTail
        composerPlaceholder.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        composerPlaceholder.setContentHuggingPriority(.init(1), for: .horizontal)
        composerPlaceholder.translatesAutoresizingMaskIntoConstraints = false

        sendBtn = StudioActionButton(
            title: "Send",
            symbol: "arrow.up",
            fill: StudioTheme.warmAccent,
            textColor: StudioTheme.warmAccentInk,
            borderColor: StudioTheme.warmAccent,
            height: 32
        ) { [weak self] in self?.submitPrimary() }
        sendBtn.toolTip = "Send message (⌘↩)"
        footerButtons = [sendBtn, resolveEscalationBtn]

        let barSpacer = NSView()
        barSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let composerBar = JourneyStyle.stack([composerHintLabel, barSpacer, sendBtn], vertical: false, spacing: 8)
        let composerStack = JourneyStyle.stack([promptScroll, composerBar], spacing: 8)
        composerCard.addSubview(composerStack)
        JourneyStyle.pin(composerStack, to: composerCard, inset: 12)
        for v in composerStack.arrangedSubviews {
            v.widthAnchor.constraint(equalTo: composerStack.widthAnchor).isActive = true
        }
        composerCard.addSubview(composerPlaceholder)
        NSLayoutConstraint.activate([
            composerPlaceholder.leadingAnchor.constraint(equalTo: promptScroll.leadingAnchor, constant: 9),
            composerPlaceholder.trailingAnchor.constraint(equalTo: promptScroll.trailingAnchor, constant: -12),
            composerPlaceholder.topAnchor.constraint(equalTo: promptScroll.topAnchor, constant: 7)
        ])

        let root = JourneyStyle.stack([headerRow, escalationBanner, scrollView, composerCard], spacing: 12)
        addSubview(root)
        let maxW = root.widthAnchor.constraint(lessThanOrEqualToConstant: 780)
        let prefW = root.widthAnchor.constraint(equalTo: widthAnchor, constant: -48)
        prefW.priority = .defaultHigh
        NSLayoutConstraint.activate([
            root.centerXAnchor.constraint(equalTo: centerXAnchor),
            root.topAnchor.constraint(equalTo: topAnchor, constant: 18),
            root.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -18),
            root.leadingAnchor.constraint(greaterThanOrEqualTo: leadingAnchor, constant: 20),
            root.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -20),
            maxW,
            prefW
        ])
        for v in root.arrangedSubviews {
            v.widthAnchor.constraint(equalTo: root.widthAnchor).isActive = true
        }
        scrollView.setContentHuggingPriority(.init(1), for: .vertical)
        refreshComposerControls()
    }

    func apply(
        bot: StudioBotProfile,
        messages: [StudioBotMessage],
        kanban: StudioKanbanSnapshot,
        autopilot: StudioAutopilotSnapshot = .empty,
        isWorking: Bool = false,
        projects: [StudioProjectRecord] = [],
        activeProject: StudioProjectRecord? = nil,
        projectDraftMode: Bool = false,
        directSessions: [StudioDirectChatSession] = [],
        activeDirectSession: StudioDirectChatSession? = nil,
        deliverablesLocationLabel: String = "Desktop/MAJO",
        directChatWorkspacePath: String = "",
        directChatFileCount: Int = 0,
        directChatRecentFiles: [StudioDeliverableFile] = [],
        projectFileCounts: [String: Int] = [:],
        projectRecentFiles: [String: [StudioDeliverableFile]] = [:]
    ) {
        activeBot = bot
        self.projects = projects
        self.directSessions = directSessions
        self.deliverablesLocationLabel = deliverablesLocationLabel
        self.directChatWorkspacePath = directChatWorkspacePath
        self.directChatRecentFiles = directChatRecentFiles
        self.projectRecentFiles = projectRecentFiles
        let nextProject = bot.id == "ceo-parent" ? activeProject : nil
        let nextDraft = bot.id == "ceo-parent" ? projectDraftMode : false
        let nextDirect = (bot.id == "ceo-parent" && nextProject == nil && !nextDraft) ? activeDirectSession : nil
        let nextSessionKey: String = {
            if let proj = nextProject { return "project:\(proj.id)" }
            if nextDraft { return "project:draft" }
            if let direct = nextDirect { return "direct:\(direct.id)" }
            return "direct:new"
        }()
        if nextSessionKey != currentSessionDraftKey {
            draftsBySessionKey[currentSessionDraftKey] = promptTextView.string
            currentSessionDraftKey = nextSessionKey
            promptTextView.string = draftsBySessionKey[nextSessionKey] ?? ""
        }
        self.activeProject = nextProject
        self.projectDraftMode = nextDraft
        self.activeDirectSession = nextDirect

        let isCeo = bot.id == "ceo-parent"
        if let proj = self.activeProject {
            titleLabel.stringValue = proj.title
            stagePillLabel.stringValue = proj.phase.displayLabel
            let stageTint: NSColor = proj.phase == .executing
                ? StudioTheme.mintStatus
                : (proj.phase == .proposed ? StudioTheme.warmAccent : StudioTheme.secondaryText)
            stagePillLabel.textColor = stageTint
            stagePillCard.borderColor = stageTint.withAlphaComponent(0.4)
            stagePillCard.isHidden = false
            directChatsBtn.isHidden = true
            newDirectChatBtn.isHidden = true
            openFolderBtn.isHidden = proj.workspacePath.isEmpty
            let projFileCount = projectFileCounts[proj.id] ?? 0
            openFolderBtn.setStyledTitle(
                projFileCount > 0 ? "Files (\(projFileCount)) ▾" : "Files",
                textColor: projFileCount > 0 ? StudioTheme.primaryText : StudioTheme.secondaryText,
                fill: StudioTheme.elevatedSurface,
                borderColor: projFileCount > 0 ? StudioTheme.warmAccent.withAlphaComponent(0.4) : StudioTheme.hairlineBorder
            )
            openFolderBtn.toolTip = "Open project deliverables in Finder (\(deliverablesLocationLabel)/Projects/\(proj.title))"
            projectActionsBtn.isHidden = false
            switch proj.phase {
            case .deliberating:
                roleLabel.stringValue = "Team Builder · deliberating scope before coordinating any action"
            case .proposed:
                roleLabel.stringValue = "Team Builder · proposal ready — launch team or keep refining"
            case .executing:
                let count = proj.proposedTeam.count
                let teamTag = count > 0 ? "\(count) specialist\(count == 1 ? "" : "s") active" : "agency team active"
                roleLabel.stringValue = "Project active · \(teamTag) · files in \(deliverablesLocationLabel)/Projects"
            case .completed:
                roleLabel.stringValue = "Project completed · deliverables saved in \(deliverablesLocationLabel)/Projects"
            case .archived:
                roleLabel.stringValue = "Project archived"
            }
            roleLabel.toolTip = proj.workspacePath
        } else if self.projectDraftMode && isCeo {
            titleLabel.stringValue = "New Project"
            stagePillLabel.stringValue = "Team Builder"
            stagePillLabel.textColor = StudioTheme.warmAccent
            stagePillCard.borderColor = StudioTheme.warmAccent.withAlphaComponent(0.4)
            stagePillCard.isHidden = false
            directChatsBtn.isHidden = true
            newDirectChatBtn.isHidden = true
            openFolderBtn.isHidden = true
            projectActionsBtn.isHidden = true
            roleLabel.stringValue = "In-house agency · back-and-forth discovery before assembling a team"
            roleLabel.toolTip = "Project files are saved automatically in \(deliverablesLocationLabel)/Projects — no folder setup or git needed."
        } else {
            titleLabel.stringValue = self.activeDirectSession?.title ?? bot.name
            stagePillCard.isHidden = true
            directChatsBtn.isHidden = !(isCeo && !directSessions.isEmpty)
            if !directSessions.isEmpty {
                directChatsBtn.setStyledTitle(
                    "Chats (\(directSessions.count)) ▾",
                    textColor: StudioTheme.secondaryText,
                    fill: StudioTheme.elevatedSurface,
                    borderColor: StudioTheme.hairlineBorder
                )
            }
            newDirectChatBtn.isHidden = !isCeo
            openFolderBtn.isHidden = !isCeo
            openFolderBtn.setStyledTitle(
                directChatFileCount > 0 ? "Files (\(directChatFileCount)) ▾" : "Files",
                textColor: directChatFileCount > 0 ? StudioTheme.primaryText : StudioTheme.secondaryText,
                fill: StudioTheme.elevatedSurface,
                borderColor: directChatFileCount > 0 ? StudioTheme.warmAccent.withAlphaComponent(0.4) : StudioTheme.hairlineBorder
            )
            openFolderBtn.toolTip = "Open Direct Chat files folder in Finder (\(deliverablesLocationLabel)/Direct Chat)"
            projectActionsBtn.isHidden = true
            roleLabel.stringValue = isCeo ? "Conversational assistant · Mac & workspace tools" : bot.role
            roleLabel.toolTip = isCeo ? "Direct conversational assistant with native Computer Use & workspace tools — files save automatically to \(deliverablesLocationLabel)/Direct Chat." : bot.role
        }

        // Only surface escalations scoped strictly to the active Project's missionId (never bleed into Direct Chat).
        let scopedEscalation: StudioAutopilotEscalation? = self.activeProject?.missionId.flatMap { mid in
            autopilot.openEscalations.first { $0.missionId == mid }
        }
        if let esc = scopedEscalation {
            openEscalationId = esc.id
            escalationLabel.stringValue = "Needs your input: \(esc.title) — \(esc.detail)"
            escalationBanner.isHidden = false
        } else {
            openEscalationId = nil
            escalationLabel.stringValue = ""
            escalationBanner.isHidden = true
        }

        refreshComposerControls()

        let matchingMission = self.activeProject?.missionId.flatMap { mid in
            autopilot.activeMission?.id == mid ? autopilot.activeMission : nil
        }
        let nextFingerprint = MessagesRenderFingerprint(
            botId: bot.id,
            activeProject: self.activeProject,
            activeDirectSessionId: self.activeDirectSession?.id,
            projectDraftMode: self.projectDraftMode,
            isWorking: isWorking,
            missionStatus: matchingMission?.status,
            missionActiveCount: matchingMission?.activeJobIds.count ?? 0,
            missionDoneCount: matchingMission?.completedJobIds.count ?? 0,
            messages: Array(messages.suffix(80))
        )
        if nextFingerprint == lastRenderedFingerprint {
            return
        }
        lastRenderedFingerprint = nextFingerprint
        messagesRebuildCount += 1

        starterButtons.forEach { $0.dispose() }
        starterButtons.removeAll()
        proposalButtons.forEach { $0.dispose() }
        proposalButtons.removeAll()
        messagesStack.arrangedSubviews.forEach { messagesStack.removeArrangedSubview($0); $0.removeFromSuperview() }

        if messages.isEmpty {
            renderEmptyState(isProjectOnboarding: isProjectSession, botName: bot.name)
        } else {
            for msg in messages.suffix(80) {
                let bubble = StudioTheme.card(
                    fill: msg.isUser ? StudioTheme.elevatedSurface : StudioTheme.cardBackground,
                    border: msg.isUser ? StudioTheme.warmAccent.withAlphaComponent(0.32) : StudioTheme.hairlineBorder,
                    radius: 12
                )
                let senderText = msg.isUser ? "You" : (self.activeProject != nil ? "MAJO · Team Builder" : bot.name)
                let headerText = msg.badge.map { "\(senderText) · \($0)" } ?? senderText
                let header = StudioTheme.label(headerText, size: 11, weight: .semibold, color: msg.isUser ? StudioTheme.warmAccent : StudioTheme.mintStatus)
                let body = StudioTheme.label(msg.text, size: 13.5, color: StudioTheme.primaryText)
                body.isSelectable = true
                let stack = JourneyStyle.stack([header, body], spacing: 4)
                bubble.addSubview(stack)
                JourneyStyle.pin(stack, to: bubble, inset: 12)
                for v in stack.arrangedSubviews { v.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true }
                messagesStack.addArrangedSubview(bubble)
                bubble.widthAnchor.constraint(equalTo: messagesStack.widthAnchor).isActive = true
            }
            if let proj = self.activeProject {
                appendProjectPhaseCardIfNeeded(for: proj, autopilot: autopilot)
            }
            if isWorking {
                let workingCard = StudioTheme.card(
                    fill: StudioTheme.cardBackground.withAlphaComponent(0.7),
                    border: StudioTheme.hairlineBorder,
                    radius: 10
                )
                let dot = StudioTheme.statusDot(color: StudioTheme.warmAccent, size: 7)
                let workingText = isProjectSession
                    ? "MAJO Team Builder is scoping your project…"
                    : "\(bot.name) is thinking…"
                let text = StudioTheme.label(workingText, size: 12, color: StudioTheme.secondaryText)
                let row = JourneyStyle.stack([dot, text, NSView()], vertical: false, spacing: 8)
                workingCard.addSubview(row)
                JourneyStyle.pin(row, to: workingCard, inset: 10)
                messagesStack.addArrangedSubview(workingCard)
                workingCard.widthAnchor.constraint(equalTo: messagesStack.widthAnchor).isActive = true
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, let last = self.messagesStack.arrangedSubviews.last else { return }
                last.scrollToVisible(last.bounds)
            }
        }
    }

    private func renderEmptyState(isProjectOnboarding: Bool, botName: String) {
        var emptyViews: [NSView] = []
        let starters: [(String, String, String)]
        if isProjectOnboarding {
            let eyebrow = StudioTheme.label("TEAM BUILDER · ONBOARDING & DISCOVERY", size: 10.5, weight: .semibold, color: StudioTheme.warmAccent)
            let heroTitle = StudioTheme.label("Let's scope your project together", size: 22, weight: .semibold, color: StudioTheme.primaryText)
            let heroSub = StudioTheme.label(
                "Before coordinating any action, I'll walk you through a quick discovery to shape the brief and assemble the right in-house team. Pick a walkthrough prompt or describe your idea below.",
                size: 13,
                color: StudioTheme.secondaryText
            )
            emptyViews = [eyebrow, heroTitle, heroSub]
            starters = [
                ("compass.drawing", "Walk me through scoping an idea from scratch", "Walk me through scoping a new project from scratch — ask me discovery questions about the goal, audience, constraints, and what success looks like before we design a team."),
                ("megaphone", "Plan & launch a product, brand, or campaign", "I want to plan and launch a new brand or campaign. Walk me through discovery on positioning, deliverables, tone, and timeline before assembling the team."),
                ("hammer", "Design & build an app, website, or tool", "I want to design and build an app or website. Let's deliberate on the user flow, features, and constraints before proposing the specialist team."),
                ("doc.text.magnifyingglass", "Research a market & produce a strategy brief", "I need an in-depth competitive research brief and strategy deck. Ask me the key discovery questions first so we agree on deliverables and the research team.")
            ]
        } else {
            let heroTitle = StudioTheme.label(
                activeBot.id == "ceo-parent" ? "What can I help you with?" : "Ask \(botName) anything",
                size: 22,
                weight: .semibold,
                color: StudioTheme.primaryText
            )
            let heroSub = StudioTheme.label(
                "Chat directly with MAJO — or click + under Projects in the left sidebar to start a Team Builder project.",
                size: 13,
                color: StudioTheme.secondaryText
            )
            emptyViews = [heroTitle, heroSub]
            starters = [
                ("lightbulb", "Brainstorm ideas or think through a problem", "Help me think through an idea and weigh the main trade-offs."),
                ("macwindow", "Observe my Mac screen and help with a workflow", "Look at what is currently on my Mac screen and walk me through the next step."),
                ("wrench.and.screwdriver", "Inspect this workspace, run a check, or answer a question", "Inspect this workspace structure, check health, and answer a quick question for me.")
            ]
        }

        for (symbol, label, prompt) in starters {
            let btn = StudioActionButton(
                title: "  \(label)",
                symbol: symbol,
                fill: StudioTheme.cardBackground,
                textColor: StudioTheme.primaryText,
                borderColor: StudioTheme.hairlineBorder,
                height: 38,
                alignment: .left
            ) { [weak self] in
                guard let self else { return }
                self.promptTextView.string = prompt
                self.updatePlaceholderVisibility()
                self.focusComposer()
            }
            starterButtons.append(btn)
            emptyViews.append(btn)
        }
        if activeBot.id == "ceo-parent" {
            let storageText = isProjectOnboarding
                ? "Touchless files · Each project automatically gets its own folder in \(deliverablesLocationLabel)/Projects — no folder setup or git needed."
                : "Touchless files · Anything MAJO creates or saves lands cleanly in \(deliverablesLocationLabel)/Direct Chat — no folder setup or git needed."
            let storageHint = StudioTheme.label(storageText, size: 11.5, color: StudioTheme.secondaryText)
            storageHint.maximumNumberOfLines = 2
            emptyViews.append(storageHint)
        }
        let emptyStack = JourneyStyle.stack(emptyViews, spacing: 10)
        emptyStack.edgeInsets = NSEdgeInsets(top: 24, left: 0, bottom: 8, right: 0)
        messagesStack.addArrangedSubview(emptyStack)
        emptyStack.widthAnchor.constraint(equalTo: messagesStack.widthAnchor).isActive = true
        for v in emptyViews { v.widthAnchor.constraint(equalTo: emptyStack.widthAnchor).isActive = true }
    }

    func focusComposer() {
        window?.makeFirstResponder(promptTextView)
    }

    private func refreshComposerControls() {
        if let proj = activeProject, activeBot.id == "ceo-parent" {
            composerHintLabel.stringValue = "Project · \(proj.phase.displayLabel)"
            switch proj.phase {
            case .deliberating:
                composerPlaceholder.stringValue = "Answer Team Builder's discovery questions or refine scope… (⌘↩)"
            case .proposed:
                composerPlaceholder.stringValue = "Reply to adjust scope, or say 'go' to launch the team… (⌘↩)"
            case .executing:
                composerPlaceholder.stringValue = "Steer your project team or ask for a status update… (⌘↩)"
            case .completed, .archived:
                composerPlaceholder.stringValue = "Describe what you want to tackle next in \(proj.title)… (⌘↩)"
            }
        } else if projectDraftMode && activeBot.id == "ceo-parent" {
            composerHintLabel.stringValue = "New Project · Team Builder discovery"
            composerPlaceholder.stringValue = "Describe your project idea — we'll deliberate before assembling a team… (⌘↩)"
        } else if activeBot.id == "ceo-parent" {
            composerHintLabel.stringValue = "Direct Chat · conversational & native tools"
            composerPlaceholder.stringValue = "Ask MAJO anything… (⌘↩ to send)"
        } else {
            composerHintLabel.stringValue = activeBot.name
            composerPlaceholder.stringValue = "Message \(activeBot.name)… (⌘↩ to send)"
        }
        updatePlaceholderVisibility()
    }

    private func updatePlaceholderVisibility() {
        composerPlaceholder.isHidden = !promptTextView.string.isEmpty
    }

    func textDidChange(_ notification: Notification) {
        updatePlaceholderVisibility()
    }

    func textView(_ textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard commandSelector == #selector(NSResponder.insertNewline(_:)),
              let flags = NSApp.currentEvent?.modifierFlags else { return false }
        if flags.contains(.command) {
            submitPrimary()
            return true
        }
        return false
    }

    private func submitPrimary() {
        let text = promptTextView.string.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        promptTextView.string = ""
        draftsBySessionKey[currentSessionDraftKey] = ""
        updatePlaceholderVisibility()
        if activeBot.id == "ceo-parent" {
            if isProjectSession {
                onSendProjectMessage?(text)
            } else {
                onSendDirectChat?(text)
            }
        } else {
            onSendChat?(activeBot.id, text)
        }
    }

    func dispose() {
        headerButtons.forEach { $0.dispose() }
        footerButtons.forEach { $0.dispose() }
        starterButtons.forEach { $0.dispose() }
        proposalButtons.forEach { $0.dispose() }
        promptTextView.delegate = nil
        onSendDirectChat = nil
        onStartNewDirectChat = nil
        onSelectDirectSession = nil
        onRenameDirectSession = nil
        onArchiveDirectSession = nil
        onOpenDirectChatFolder = nil
        onOpenDeliverableFile = nil
        onCopyFolderPath = nil
        onSendProjectMessage = nil
        onSendChat = nil
        onResolveEscalation = nil
        onPauseOrResumeAutopilot = nil
        onLaunchProject = nil
        onAbortProject = nil
        onOpenProjectFolder = nil
        onReconcileProject = nil
        onRenameProject = nil
        onArchiveProject = nil
        onOpenIDE = nil
        onOpenOverlay = nil
    }
}
