// [LAYER: UI]
import AppKit

/// Collapsible, icon-first dark-studio left navigation rail:
/// - Top: Brand header + primary destinations (`MAJO` standard chat, `IDE`, `Overlay`).
/// - Middle: Discord-server-style **PROJECTS** rail (rounded squircle server icons + `+` New Project;
///   no channels — clicking any project server icon opens its singular contained chat window).
/// - Bottom: Compact utility icon dock + Mac status dot.
final class HomeNavigationRailView: NSView {
    static let collapsedWidth: CGFloat = 60
    static let expandedWidth: CGFloat = 184
    private static let collapseDefaultsKey = "studioNavRailCollapsed"

    var onSelectDestination: ((HomeDestination) -> Void)?
    var onSelectProject: ((String) -> Void)?
    var onCreateProject: (() -> Void)?
    var onOpenProjectFolder: ((String) -> Void)?
    var onRenameProject: ((String) -> Void)?
    var onArchiveProject: ((String) -> Void)?
    var onOpenOps: (() -> Void)?
    var onOpenBilling: (() -> Void)?
    var onOpenSwarmRadar: (() -> Void)?
    var onOpenChess: (() -> Void)?
    var onOpenShortcuts: (() -> Void)?
    var onOpenSettings: (() -> Void)?

    private var showSwarmRadar: Bool
    private(set) var isCollapsed: Bool
    private var widthConstraint: NSLayoutConstraint?

    private let brandBadge = StudioTheme.card(fill: StudioTheme.warmAccent, border: StudioTheme.warmAccent, radius: 9)
    private let brandTextStack = NSStackView()
    private let brandContainer = NSStackView()
    private let brandSpacer = NSView()
    private var collapseToggleButton: StudioActionButton!

    private var navButtons = [HomeDestination: StudioActionButton]()
    private let projectsHeaderLabel = StudioTheme.label("PROJECTS", size: 10.5, weight: .semibold, color: StudioTheme.secondaryText)
    private let projectsHeaderSpacer = NSView()
    private var addProjectBtn: StudioActionButton!
    private var addProjectFixedWidth: NSLayoutConstraint?
    private let projectListStack = NSStackView()
    private var projectServerButtons = [ProjectServerIconButton]()

    private var opsBtn: StudioActionButton!
    private var billingBtn: StudioActionButton!
    private var radarBtn: StudioActionButton?
    private var chessBtn: StudioActionButton!
    private var shortcutsBtn: StudioActionButton!
    private var settingsBtn: StudioActionButton!
    private let utilityDockStack = NSStackView()
    private var utilityButtons = [StudioActionButton]()

    private let workspaceDot = StudioTheme.statusDot(color: StudioTheme.mintStatus)
    private let workspaceStatusLabel = StudioTheme.label("Shared Mac · Free", size: 11, color: StudioTheme.secondaryText)
    private let statusLeadingSpacer = NSView()
    private let statusTrailingSpacer = NSView()
    private var statusSpacerEqualWidth: NSLayoutConstraint?
    private let statusRow = NSStackView()
    private let subtitleLabel = StudioTheme.label("Sovereign Studio", size: 11, color: StudioTheme.secondaryText)
    private let rootStack = NSStackView()
    private var rootLeading: NSLayoutConstraint?
    private var rootTrailing: NSLayoutConstraint?

    private struct ProjectRailItemFingerprint: Equatable {
        let id: String
        let title: String
        let phase: StudioProjectStage
        let workspacePath: String
    }

    private struct ProjectsRailFingerprint: Equatable {
        let destination: HomeDestination
        let isCollapsed: Bool
        let activeProjectId: String?
        let isProjectDraftActive: Bool
        let items: [ProjectRailItemFingerprint]
    }

    private var selectedDestination: HomeDestination = .bots
    private var lastProjects: [StudioProjectRecord] = []
    private var activeProjectId: String?
    private var isProjectDraftActive = false
    private var lastKanban: StudioKanbanSnapshot = .empty
    private var lastOrgSubtitle: String = "Sovereign Studio"
    private var lastProjectsRailFingerprint: ProjectsRailFingerprint?
    private(set) var projectServerRebuildCount = 0

    init(showSwarmRadar: Bool = true, initialCollapsed: Bool? = nil) {
        self.showSwarmRadar = showSwarmRadar
        if let initialCollapsed {
            self.isCollapsed = initialCollapsed
        } else if UserDefaults.standard.object(forKey: Self.collapseDefaultsKey) != nil {
            self.isCollapsed = UserDefaults.standard.bool(forKey: Self.collapseDefaultsKey)
        } else {
            self.isCollapsed = true
        }
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.railBackground.cgColor
        buildLayout()
        applyCollapsedLayout(persist: false)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    func toggleCollapsed() {
        setCollapsed(!isCollapsed)
    }

    func setCollapsed(_ collapsed: Bool) {
        guard isCollapsed != collapsed else { return }
        isCollapsed = collapsed
        applyCollapsedLayout(persist: true)
        rebuildProjectServers()
        refreshSelection()
    }

    func setSwarmRadarVisible(_ visible: Bool) {
        guard showSwarmRadar != visible else { return }
        showSwarmRadar = visible
        if visible && radarBtn == nil {
            let rBtn = StudioActionButton(
                title: "Swarm Radar",
                symbol: "dot.radiowaves.left.and.right",
                fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
                textColor: StudioTheme.warmAccent,
                borderColor: .clear,
                height: 24,
                iconOnly: true
            ) { [weak self] in self?.onOpenSwarmRadar?() }
            rBtn.toolTip = "Sovereign Swarm Radar (⌥⌘R)"
            radarBtn = rBtn
            utilityButtons.append(rBtn)
        }
        rebuildUtilityDock()
    }

    private func buildLayout() {
        brandBadge.widthAnchor.constraint(equalToConstant: 32).isActive = true
        brandBadge.heightAnchor.constraint(equalToConstant: 32).isActive = true
        let iconView = NSImageView()
        iconView.image = BrandAssets.appIcon ?? NSImage(systemSymbolName: "sparkles", accessibilityDescription: "MEOWACC")
        iconView.imageScaling = .scaleProportionallyUpOrDown
        brandBadge.addSubview(iconView)
        JourneyStyle.pin(iconView, to: brandBadge, inset: 3)

        brandTextStack.orientation = .vertical
        brandTextStack.alignment = .leading
        brandTextStack.spacing = 1
        brandTextStack.translatesAutoresizingMaskIntoConstraints = false
        subtitleLabel.maximumNumberOfLines = 1
        subtitleLabel.lineBreakMode = .byTruncatingTail
        brandTextStack.addArrangedSubview(StudioTheme.label("MEOWACC", size: 13, weight: .semibold, color: StudioTheme.primaryText))
        brandTextStack.addArrangedSubview(subtitleLabel)

        collapseToggleButton = StudioActionButton(
            title: "Toggle Sidebar",
            symbol: "sidebar.left",
            fill: .clear,
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 22,
            iconOnly: true
        ) { [weak self] in self?.toggleCollapsed() }
        collapseToggleButton.widthAnchor.constraint(equalToConstant: 28).isActive = true

        brandSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        brandContainer.translatesAutoresizingMaskIntoConstraints = false
        brandContainer.spacing = 6
        [brandBadge, brandTextStack, brandSpacer, collapseToggleButton].forEach { brandContainer.addArrangedSubview($0) }

        var primaryNavViews: [NSView] = []
        for dest in HomeDestination.visibleCases {
            let btn = StudioActionButton(
                title: "  \(dest.title)",
                symbol: dest.symbol,
                fill: .clear,
                textColor: StudioTheme.primaryText,
                borderColor: .clear,
                height: 30,
                alignment: .left,
                iconOnly: isCollapsed,
                shortcutHint: dest.shortcutHint,
                showsActiveBar: true
            ) { [weak self] in
                self?.onSelectDestination?(dest)
            }
            btn.toolTip = "\(dest.title) (\(dest.shortcutHint))"
            navButtons[dest] = btn
            primaryNavViews.append(btn)
        }
        let primaryStack = JourneyStyle.stack(primaryNavViews, spacing: 3)
        for v in primaryStack.arrangedSubviews { v.widthAnchor.constraint(equalTo: primaryStack.widthAnchor).isActive = true }

        // Discord-Server-Style Projects Rail
        addProjectBtn = StudioActionButton(
            title: "New Project",
            symbol: "plus",
            fill: StudioTheme.elevatedSurface,
            textColor: StudioTheme.warmAccent,
            borderColor: StudioTheme.hairlineBorder,
            height: 24,
            iconOnly: true
        ) { [weak self] in self?.onCreateProject?() }
        addProjectBtn.toolTip = "New Project — open Team Builder"
        let addProjW = addProjectBtn.widthAnchor.constraint(equalToConstant: 24)
        addProjectFixedWidth = addProjW

        projectsHeaderSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let projectsHeader = JourneyStyle.stack([projectsHeaderLabel, projectsHeaderSpacer, addProjectBtn], vertical: false, spacing: 4)
        projectsHeader.distribution = .fill

        projectListStack.orientation = .vertical
        projectListStack.alignment = .leading
        projectListStack.spacing = 6
        projectListStack.translatesAutoresizingMaskIntoConstraints = false

        let projectScroll = NSScrollView()
        let projectDoc = StudioFlippedView(); projectDoc.translatesAutoresizingMaskIntoConstraints = false
        projectDoc.addSubview(projectListStack)
        JourneyStyle.pin(projectListStack, to: projectDoc, inset: 0)
        projectScroll.documentView = projectDoc
        projectScroll.hasVerticalScroller = true
        projectScroll.autohidesScrollers = true
        projectScroll.drawsBackground = false
        projectScroll.translatesAutoresizingMaskIntoConstraints = false
        projectDoc.widthAnchor.constraint(equalTo: projectScroll.contentView.widthAnchor).isActive = true
        projectScroll.setContentHuggingPriority(.init(1), for: .vertical)

        opsBtn = StudioActionButton(
            title: "Intelligence Ops",
            symbol: "chart.bar.doc.horizontal",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 24,
            iconOnly: true
        ) { [weak self] in self?.onOpenOps?() }
        opsBtn.toolTip = "Intelligence Ops — Open MEOW/ACC Ops dashboard"

        billingBtn = StudioActionButton(
            title: "Plan & Billing",
            symbol: "creditcard",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
            textColor: StudioTheme.warmAccent,
            borderColor: .clear,
            height: 24,
            iconOnly: true
        ) { [weak self] in self?.onOpenBilling?() }
        billingBtn.identifier = .init("nav.billing")
        billingBtn.toolTip = "Plan & Billing — Upgrade or manage your MEOW/ACC plan"

        chessBtn = StudioActionButton(
            title: "Meow/ACC Chess",
            symbol: "checkerboard.rectangle",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 24,
            iconOnly: true
        ) { [weak self] in self?.onOpenChess?() }
        chessBtn.toolTip = "Meow/ACC Chess (⇧⌘J)"

        shortcutsBtn = StudioActionButton(
            title: "Shortcuts",
            symbol: "keyboard",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 24,
            iconOnly: true
        ) { [weak self] in self?.onOpenShortcuts?() }
        shortcutsBtn.toolTip = "Keyboard Shortcuts"

        settingsBtn = StudioActionButton(
            title: "Settings & Accounts",
            symbol: "gearshape",
            fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 24,
            iconOnly: true
        ) { [weak self] in self?.onOpenSettings?() }
        settingsBtn.toolTip = "Settings & Accounts"

        utilityButtons = [collapseToggleButton, addProjectBtn, opsBtn, billingBtn, chessBtn, shortcutsBtn, settingsBtn]
        if showSwarmRadar {
            let rBtn = StudioActionButton(
                title: "Swarm Radar",
                symbol: "dot.radiowaves.left.and.right",
                fill: StudioTheme.elevatedSurface.withAlphaComponent(0.6),
                textColor: StudioTheme.warmAccent,
                borderColor: .clear,
                height: 24,
                iconOnly: true
            ) { [weak self] in self?.onOpenSwarmRadar?() }
            rBtn.toolTip = "Sovereign Swarm Radar (⌥⌘R)"
            radarBtn = rBtn
            utilityButtons.append(rBtn)
        }

        utilityDockStack.orientation = .vertical
        utilityDockStack.alignment = .centerX
        utilityDockStack.spacing = 3
        utilityDockStack.translatesAutoresizingMaskIntoConstraints = false

        statusLeadingSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        statusTrailingSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        statusRow.orientation = .horizontal
        statusRow.alignment = .centerY
        statusRow.spacing = 6
        statusRow.translatesAutoresizingMaskIntoConstraints = false
        statusRow.addArrangedSubview(statusLeadingSpacer)
        statusRow.addArrangedSubview(workspaceDot)
        statusRow.addArrangedSubview(workspaceStatusLabel)
        statusRow.addArrangedSubview(statusTrailingSpacer)
        statusRow.heightAnchor.constraint(equalToConstant: 16).isActive = true
        statusSpacerEqualWidth = statusLeadingSpacer.widthAnchor.constraint(equalTo: statusTrailingSpacer.widthAnchor)

        rootStack.orientation = .vertical
        rootStack.alignment = .leading
        rootStack.spacing = 6
        rootStack.translatesAutoresizingMaskIntoConstraints = false
        let arranged: [NSView] = [
            brandContainer,
            StudioTheme.rule(),
            primaryStack,
            StudioTheme.rule(),
            projectsHeader,
            projectScroll,
            StudioTheme.rule(),
            utilityDockStack,
            statusRow
        ]
        for v in arranged { rootStack.addArrangedSubview(v) }
        addSubview(rootStack)
        let lead = rootStack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6)
        let trail = rootStack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6)
        rootLeading = lead
        rootTrailing = trail
        let rightBorder = NSBox()
        rightBorder.boxType = .custom
        rightBorder.titlePosition = .noTitle
        rightBorder.fillColor = StudioTheme.hairlineBorder
        rightBorder.borderWidth = 0
        rightBorder.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rightBorder)
        NSLayoutConstraint.activate([
            lead,
            trail,
            rootStack.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            rootStack.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -8),
            rightBorder.topAnchor.constraint(equalTo: topAnchor),
            rightBorder.bottomAnchor.constraint(equalTo: bottomAnchor),
            rightBorder.trailingAnchor.constraint(equalTo: trailingAnchor),
            rightBorder.widthAnchor.constraint(equalToConstant: 1)
        ])
        for v in arranged {
            v.widthAnchor.constraint(equalTo: rootStack.widthAnchor).isActive = true
        }
        let wc = widthAnchor.constraint(equalToConstant: isCollapsed ? Self.collapsedWidth : Self.expandedWidth)
        wc.isActive = true
        widthConstraint = wc
        refreshSelection()
    }

    private func applyCollapsedLayout(persist: Bool) {
        if persist && ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil {
            UserDefaults.standard.set(isCollapsed, forKey: Self.collapseDefaultsKey)
        }
        widthConstraint?.constant = isCollapsed ? Self.collapsedWidth : Self.expandedWidth
        let hInset: CGFloat = isCollapsed ? 6 : 10
        rootLeading?.constant = hInset
        rootTrailing?.constant = -(hInset + 1)

        brandTextStack.isHidden = isCollapsed
        brandSpacer.isHidden = isCollapsed
        brandContainer.orientation = isCollapsed ? .vertical : .horizontal
        brandContainer.alignment = isCollapsed ? .centerX : .centerY
        brandContainer.spacing = isCollapsed ? 4 : 7
        brandBadge.toolTip = "MEOWACC — \(lastOrgSubtitle)"
        collapseToggleButton.toolTip = isCollapsed ? "Expand navigation rail (⌘B)" : "Collapse navigation rail (⌘B)"

        for dest in HomeDestination.visibleCases {
            navButtons[dest]?.setIconOnly(isCollapsed, symbolPointSize: 14.5)
        }

        projectsHeaderLabel.isHidden = isCollapsed
        projectsHeaderSpacer.isHidden = isCollapsed
        addProjectFixedWidth?.isActive = !isCollapsed

        workspaceStatusLabel.isHidden = isCollapsed
        statusLeadingSpacer.isHidden = !isCollapsed
        statusTrailingSpacer.isHidden = !isCollapsed
        statusSpacerEqualWidth?.isActive = isCollapsed
        rebuildUtilityDock()
    }

    private func rebuildUtilityDock() {
        for sub in utilityDockStack.arrangedSubviews {
            utilityDockStack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }
        var allTools: [StudioActionButton] = [opsBtn, billingBtn, chessBtn, shortcutsBtn, settingsBtn]
        if showSwarmRadar, let radarBtn { allTools.insert(radarBtn, at: 2) }

        if isCollapsed {
            var idx = 0
            while idx < allTools.count {
                let row = NSStackView()
                row.orientation = .horizontal
                row.alignment = .centerY
                row.distribution = .fillEqually
                row.spacing = 4
                row.translatesAutoresizingMaskIntoConstraints = false
                row.addArrangedSubview(allTools[idx])
                if idx + 1 < allTools.count {
                    row.addArrangedSubview(allTools[idx + 1])
                }
                utilityDockStack.addArrangedSubview(row)
                row.widthAnchor.constraint(equalTo: utilityDockStack.widthAnchor).isActive = true
                idx += 2
            }
        } else {
            let row = NSStackView(views: allTools)
            row.orientation = .horizontal
            row.alignment = .centerY
            row.distribution = .fillEqually
            row.spacing = 5
            row.translatesAutoresizingMaskIntoConstraints = false
            utilityDockStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: utilityDockStack.widthAnchor).isActive = true
        }
    }

    func apply(
        destination: HomeDestination,
        projects: [StudioProjectRecord],
        activeProjectId: String?,
        isProjectDraftActive: Bool,
        kanban: StudioKanbanSnapshot,
        orgSubtitle: String
    ) {
        self.selectedDestination = destination
        self.lastProjects = projects
        self.activeProjectId = activeProjectId
        self.isProjectDraftActive = isProjectDraftActive
        self.lastKanban = kanban
        self.lastOrgSubtitle = orgSubtitle

        subtitleLabel.stringValue = orgSubtitle
            .replacingOccurrences(of: " Workspace", with: "")
            .replacingOccurrences(of: " Inc", with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        brandBadge.toolTip = "MEOWACC — \(orgSubtitle)"
        let meowStatus = MeowAccSession.shared.status
        billingBtn.toolTip = meowStatus.authenticated
            ? "\(meowStatus.membershipBadgeText) — Manage MEOW/ACC Account"
            : "Manage MEOW/ACC Account"
        projectsHeaderLabel.stringValue = projects.isEmpty ? "PROJECTS" : "PROJECTS · \(projects.count)"
        navButtons[.bots]?.toolTip = "MAJO (⌘1)"
        navButtons[.overlay]?.toolTip = "Overlay (⌘4)"
        addProjectBtn.toolTip = "New Project — open Team Builder"
        addProjectBtn.image = NSImage(systemSymbolName: "plus", accessibilityDescription: "New Project")
        addProjectBtn.contentTintColor = StudioTheme.warmAccent
        refreshSelection()
        rebuildProjectServers()

        let statusText: String
        let compactStatus: String
        if kanban.humanOverrideActive {
            workspaceDot.layer?.backgroundColor = StudioTheme.coralDanger.cgColor
            statusText = "Human Override · GUI Paused"
            compactStatus = "GUI Paused"
        } else if let holder = kanban.guiLockHolder {
            workspaceDot.layer?.backgroundColor = StudioTheme.amberLock.cgColor
            statusText = "Mac GUI · \(holder.owner)"
            compactStatus = "GUI · \(holder.owner)"
        } else {
            workspaceDot.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
            let count = kanban.locks.count
            statusText = count == 0 ? "Shared Mac · Free" : "Shared Mac · \(count) lock\(count == 1 ? "" : "s")"
            compactStatus = count == 0 ? "Mac Free" : "\(count) lock\(count == 1 ? "" : "s")"
        }
        workspaceStatusLabel.stringValue = compactStatus
        workspaceDot.toolTip = statusText
        statusRow.toolTip = statusText
    }

    private func rebuildProjectServers() {
        let fp = ProjectsRailFingerprint(
            destination: selectedDestination,
            isCollapsed: isCollapsed,
            activeProjectId: activeProjectId,
            isProjectDraftActive: isProjectDraftActive,
            items: lastProjects.map {
                ProjectRailItemFingerprint(
                    id: $0.id,
                    title: $0.title,
                    phase: $0.phase,
                    workspacePath: $0.workspacePath
                )
            }
        )
        guard fp != lastProjectsRailFingerprint else { return }
        lastProjectsRailFingerprint = fp
        projectServerRebuildCount += 1

        projectServerButtons.forEach { $0.dispose() }
        projectServerButtons.removeAll()
        projectListStack.arrangedSubviews.forEach { projectListStack.removeArrangedSubview($0); $0.removeFromSuperview() }

        if isProjectDraftActive && activeProjectId == nil {
            let draftRow = ProjectServerIconButton(
                projectId: "__draft__",
                title: "New Project",
                monogram: "+",
                stageText: "Team Builder",
                accentHex: "#D97757",
                stageColor: StudioTheme.warmAccent,
                isSelected: selectedDestination == .bots,
                isCollapsed: isCollapsed
            ) { [weak self] in
                self?.onCreateProject?()
            }
            projectServerButtons.append(draftRow)
            projectListStack.addArrangedSubview(draftRow)
            draftRow.widthAnchor.constraint(equalTo: projectListStack.widthAnchor).isActive = true
        }

        for proj in lastProjects {
            let isSelected = (selectedDestination == .bots && activeProjectId == proj.id)
            let stageColor: NSColor?
            switch proj.phase {
            case .executing: stageColor = StudioTheme.mintStatus
            case .proposed: stageColor = StudioTheme.warmAccent
            case .deliberating: stageColor = StudioTheme.amberLock
            case .completed, .archived: stageColor = nil
            }
            let pid = proj.id
            let hasFolder = !proj.workspacePath.isEmpty
            let row = ProjectServerIconButton(
                projectId: pid,
                title: proj.title,
                monogram: proj.serverMonogram,
                stageText: proj.phase.displayLabel,
                accentHex: proj.serverAccentHex,
                stageColor: stageColor,
                isSelected: isSelected,
                isCollapsed: isCollapsed,
                onTap: { [weak self] in
                    self?.onSelectProject?(pid)
                },
                onOpenFolder: hasFolder ? { [weak self] in
                    self?.onOpenProjectFolder?(pid)
                } : nil,
                onRename: { [weak self] in
                    self?.onRenameProject?(pid)
                },
                onArchive: { [weak self] in
                    self?.onArchiveProject?(pid)
                }
            )
            projectServerButtons.append(row)
            projectListStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: projectListStack.widthAnchor).isActive = true
        }

        if projectServerButtons.isEmpty && !isCollapsed {
            let emptyHint = StudioTheme.label("Click + to start a project", size: 11, color: StudioTheme.secondaryText)
            emptyHint.maximumNumberOfLines = 2
            projectListStack.addArrangedSubview(emptyHint)
            emptyHint.widthAnchor.constraint(equalTo: projectListStack.widthAnchor).isActive = true
        }
    }

    private func refreshSelection() {
        let viewingProject = selectedDestination == .bots && (activeProjectId != nil || isProjectDraftActive)
        for (dest, btn) in navButtons {
            let active = dest == selectedDestination && !(dest == .bots && viewingProject)
            let isLocked = (dest == .bots && !MeowAccSession.shared.canAccessBots)
                || (dest == .overlay && !MeowAccSession.shared.canAccessOverlay)
            btn.setSelectedAppearance(active)
            let color: NSColor = active
                ? StudioTheme.warmAccent
                : (isLocked ? StudioTheme.secondaryText.withAlphaComponent(0.6) : StudioTheme.secondaryText)
            btn.setStyledTitle(btn.title, textColor: color)
        }
    }

    func dispose() {
        navButtons.values.forEach { $0.dispose() }
        projectServerButtons.forEach { $0.dispose() }
        utilityButtons.forEach { $0.dispose() }
        onSelectDestination = nil
        onSelectProject = nil
        onCreateProject = nil
        onOpenProjectFolder = nil
        onRenameProject = nil
        onArchiveProject = nil
        onOpenOps = nil
        onOpenBilling = nil
        onOpenSwarmRadar = nil
        onOpenChess = nil
        onOpenShortcuts = nil
        onOpenSettings = nil
    }
}
