// [LAYER: UI]
import AppKit

/// Full-screen 4-column Shared-Computer Kanban Board (`Queued`, `In Progress`, `Review`, `Done`)
/// backed directly by `BroccoliJobQueue` (`GLXB` v3 WAL) and live fenced resource locks.
final class HomeKanbanBoardView: NSView {
    var onMoveCard: ((String, StudioKanbanColumn) -> Void)?
    var onRefresh: (() -> Void)?
    var onTakeOverOrResume: (() -> Void)?
    var onQueueDocsSync: (() -> Void)?
    var onVerifyPhaseGate: ((Bool) -> Void)?

    private let locksSummaryLabel = StudioTheme.label("Active locks: none", size: 12, color: StudioTheme.secondaryText)
    private let blackboardSummaryLabel = StudioTheme.label("Project Blackboard: 0 contracts · Docs synced", size: 12, color: StudioTheme.secondaryText)
    private let ledgerSummaryLabel = StudioTheme.label("PM Project Ledger: 0 active scopes · 0 scope violations · Wiki/ADR grounded", size: 12, color: StudioTheme.secondaryText)
    private let phaseSummaryLabel = StudioTheme.label("Auto-Rolling Phases: standby · 4-phase Sovereign Roadmap armed", size: 12, color: StudioTheme.mintStatus)
    private let arbiterSummaryLabel = StudioTheme.label("⚖️ Arbiter Triangulation (arbiter.md): Opening Scaffolding & Closing Pressure-Cooker / Dogfood-QA / MEOW-JOY armed", size: 12, color: StudioTheme.secondaryText)
    let phaseStepperView = HomePhaseStepperView()
    private let columnsStack = NSStackView()
    private var cardButtons = [StudioActionButton]()
    private var headerButtons = [StudioActionButton]()

    override init(frame: NSRect) {
        super.init(frame: frame)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.canvasBackground.cgColor
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    private func buildLayout() {
        let title = StudioTheme.label("Shared-Computer Kanban & Queue", size: 24, weight: .semibold, color: StudioTheme.primaryText)
        let sub = StudioTheme.label("Live task board backed by the local queue & active workspace locks.", size: 12.5, color: StudioTheme.secondaryText)
        let refreshBtn = StudioTheme.pillButton("Refresh", symbol: "arrow.clockwise") { [weak self] in self?.onRefresh?() }
        let docsSyncBtn = StudioTheme.pillButton("Sync Docs → Ops", symbol: "doc.text.magnifyingglass") { [weak self] in self?.onQueueDocsSync?() }
        let takeOverBtn = StudioTheme.warmCTAButton("Take Over / Resume GUI", symbol: "hand.raised") { [weak self] in self?.onTakeOverOrResume?() }
        headerButtons = [refreshBtn, docsSyncBtn, takeOverBtn]

        let headerRow = JourneyStyle.stack([
            JourneyStyle.stack([title, sub], spacing: 2),
            NSView(),
            refreshBtn,
            docsSyncBtn,
            takeOverBtn
        ], vertical: false, spacing: 10)

        let lockBar = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 10)
        let lockInner = JourneyStyle.stack([
            StudioTheme.label("FENCED RESOURCE LOCKS, BLACKBOARD, PM LEDGER & AUTO-ROLL PHASES", size: 10.5, weight: .semibold, color: StudioTheme.warmAccent),
            locksSummaryLabel,
            blackboardSummaryLabel,
            ledgerSummaryLabel,
            phaseSummaryLabel,
            arbiterSummaryLabel
        ], spacing: 4)
        lockBar.addSubview(lockInner)
        JourneyStyle.pin(lockInner, to: lockBar, inset: 10)

        columnsStack.orientation = .horizontal
        columnsStack.alignment = .top
        columnsStack.distribution = .fillEqually
        columnsStack.spacing = 12
        columnsStack.translatesAutoresizingMaskIntoConstraints = false

        let scroll = NSScrollView()
        let doc = StudioFlippedView(); doc.translatesAutoresizingMaskIntoConstraints = false
        doc.addSubview(columnsStack)
        JourneyStyle.pin(columnsStack, to: doc, inset: 2)
        scroll.documentView = doc
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        doc.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor).isActive = true
        scroll.setContentHuggingPriority(.init(1), for: .vertical)

        phaseStepperView.onVerifyPhaseGate = { [weak self] passed in
            self?.onVerifyPhaseGate?(passed)
        }
        let root = JourneyStyle.stack([headerRow, phaseStepperView, lockBar, scroll], spacing: 12)
        addSubview(root)
        JourneyStyle.pin(root, to: self, inset: 22)
        for v in root.arrangedSubviews { v.widthAnchor.constraint(equalTo: root.widthAnchor).isActive = true }
    }

    func apply(
        kanban: StudioKanbanSnapshot,
        blackboard: StudioBlackboardSnapshot = .empty,
        autopilot: StudioAutopilotSnapshot = .empty
    ) {
        if kanban.locks.isEmpty {
            locksSummaryLabel.stringValue = kanban.humanOverrideActive
                ? "Human Override active — computer.gui lane paused; no bot holds computer:gui."
                : "No active resource locks — Shared Mac GUI, Cargo/Swift builds, and workspace files are free."
        } else {
            locksSummaryLabel.stringValue = kanban.locks.map { "\($0.resource) → \($0.owner)" }.joined(separator: "   ·   ")
        }
        let openContracts = blackboard.contracts.filter { !$0.resolved }
        let openBlockers = openContracts.filter { $0.category.lowercased() == "blocker" }
        let blockerTag = openBlockers.isEmpty ? "" : " · 🚨 \(openBlockers.count) open blocker(s)"
        let driftText = blackboard.codeMutationsSinceDocSync > 0
            ? "⚠️ Doc-drift: \(blackboard.codeMutationsSinceDocSync) code edits (\(blackboard.dirtyCodePaths.prefix(3).joined(separator: ", ")))"
            : "Docs synced"
        let latestContract = openContracts.last.map { " · Latest: [\($0.category)] \($0.title)" } ?? ""
        blackboardSummaryLabel.stringValue = "Blackboard epoch \(blackboard.epoch) · \(openContracts.count) open contracts\(blockerTag) · \(driftText)\(latestContract)"
        if let mission = autopilot.activeMission {
            let activeScopes = mission.handoffLedger.filter { $0.status == "active" }
            let scopePreview = activeScopes.prefix(2).map { "\($0.targetBotId)[\($0.ownedFiles.prefix(2).joined(separator: ","))]" }.joined(separator: " · ")
            let suffix = scopePreview.isEmpty ? "" : " · \(scopePreview)"
            let viol = mission.scopeViolationCount
            let violText = viol > 0 ? "⚠️ \(viol) scope violation(s)" : "0 scope violations"
            ledgerSummaryLabel.stringValue = "PM Project Ledger: \(activeScopes.count) active / \(mission.handoffLedger.count) total scopes · \(violText)\(suffix)"
            if let plan = mission.phasePlan, let phase = plan.activePhase {
                let rollTag = plan.autoRollEnabled ? "Auto-Roll ON" : "Manual Gate"
                phaseSummaryLabel.stringValue = "Phase \(phase.index)/\(plan.phases.count) (\(phase.title)) · Pass \(max(1, phase.passNumber))/\(phase.maxPasses) · Milestones \(phase.completedMilestones)/\(phase.milestones.count) · Context \(phase.allocatedContextTokens / 1000)k/\(phase.contextBudgetTokens / 1000)k tok · \(rollTag)"
            } else {
                phaseSummaryLabel.stringValue = "Auto-Rolling Phases: initializing sovereign 4-phase roadmap…"
            }
            if let arb = mission.arbiterState {
                let qaTag = arb.closingStatus == "approved"
                    ? " · L\(arb.closingVerificationLevel) · MEOW-JOY \(arb.closingMeowJoyClean ? "✓" : "✗") · QA \(arb.closingDogfoodQaPassed ? "✓" : "✗")"
                    : ""
                arbiterSummaryLabel.stringValue = "⚖️ Arbiter Triangulation: Opening=\(arb.openingStatus) · Closing=\(arb.closingStatus)\(qaTag) · Remediations \(arb.remediationCycles)/\(arb.maxRemediationCycles)"
                arbiterSummaryLabel.textColor = arb.closingStatus == "approved"
                    ? StudioTheme.mintStatus
                    : (arb.closingStatus == "blocked" ? StudioTheme.coralDanger : StudioTheme.secondaryText)
            } else {
                arbiterSummaryLabel.stringValue = "⚖️ Arbiter Triangulation: standby (Opening Scaffolding & Closing QA/MEOW-JOY)"
                arbiterSummaryLabel.textColor = StudioTheme.secondaryText
            }
        } else {
            ledgerSummaryLabel.stringValue = "PM Project Ledger: idle · Strict Diátaxis /docs Wiki & ADR scope confinement armed"
            phaseSummaryLabel.stringValue = "Auto-Rolling Phases: standby · 4-phase Sovereign Roadmap armed"
            arbiterSummaryLabel.stringValue = "⚖️ Arbiter Triangulation (arbiter.md): Opening Scaffolding & Closing Pressure-Cooker / Dogfood-QA / MEOW-JOY armed"
            arbiterSummaryLabel.textColor = StudioTheme.secondaryText
        }

        phaseStepperView.apply(autopilot: autopilot)

        cardButtons.forEach { $0.dispose() }
        cardButtons.removeAll()
        columnsStack.arrangedSubviews.forEach { columnsStack.removeArrangedSubview($0); $0.removeFromSuperview() }

        for col in StudioKanbanColumn.allCases {
            let colCards = kanban.cards.filter { $0.column == col }
            let colBox = StudioTheme.card(fill: StudioTheme.cardBackground, border: StudioTheme.hairlineBorder, radius: 12)
            let heading = StudioTheme.label("\(col.title) · \(colCards.count)", size: 13, weight: .semibold, color: StudioTheme.primaryText)
            var views: [NSView] = [heading, StudioTheme.rule()]

            if colCards.isEmpty {
                views.append(StudioTheme.label("No jobs", size: 11.5, color: StudioTheme.secondaryText))
            } else {
                for card in colCards.prefix(24) {
                    let cardView = StudioTheme.card(fill: StudioTheme.elevatedSurface, border: StudioTheme.hairlineBorder, radius: 9)
                    let ownerPrefix = card.isArbiterGate
                        ? "⚖️ \(card.botName) · Arbiter Gate"
                        : (card.requiresGui ? "🔒 \(card.botName) · GUI" : card.botName)
                    let ownerSuffix = [
                        card.phaseId,
                        card.handedOffFromBotId.map { "from \($0)" },
                        card.ownedFiles.isEmpty ? nil : "\(card.ownedFiles.count) file(s)"
                    ].compactMap { $0 }.joined(separator: " · ")
                    let owner = StudioTheme.label(
                        ownerSuffix.isEmpty ? ownerPrefix : "\(ownerPrefix)  (\(ownerSuffix))",
                        size: 11,
                        weight: .semibold,
                        color: card.requiresGui ? StudioTheme.amberLock : StudioTheme.mintStatus
                    )
                    let title = StudioTheme.label(card.title, size: 12.5, weight: .medium, color: StudioTheme.primaryText)
                    let meta = StudioTheme.label(card.lastError ?? card.summary ?? card.queueState, size: 11, color: StudioTheme.secondaryText)

                    var moveBtns: [NSView] = []
                    if col != .backlog {
                        let b = StudioActionButton(title: "Queue", fill: .clear, textColor: StudioTheme.secondaryText, borderColor: StudioTheme.hairlineBorder, height: 22) { [weak self] in
                            self?.onMoveCard?(card.id, .backlog)
                        }
                        cardButtons.append(b); moveBtns.append(b)
                    }
                    if col != .review && col != .done {
                        let b = StudioActionButton(title: "Review", fill: .clear, textColor: StudioTheme.amberLock, borderColor: StudioTheme.hairlineBorder, height: 22) { [weak self] in
                            self?.onMoveCard?(card.id, .review)
                        }
                        cardButtons.append(b); moveBtns.append(b)
                    }
                    if col != .done {
                        let b = StudioActionButton(title: "Done", fill: .clear, textColor: StudioTheme.warmAccent, borderColor: StudioTheme.hairlineBorder, height: 22) { [weak self] in
                            self?.onMoveCard?(card.id, .done)
                        }
                        cardButtons.append(b); moveBtns.append(b)
                    }
                    let btnRow = JourneyStyle.stack(moveBtns + [NSView()], vertical: false, spacing: 6)
                    let cardStack = JourneyStyle.stack([owner, title, meta, btnRow], spacing: 4)
                    cardView.addSubview(cardStack)
                    JourneyStyle.pin(cardStack, to: cardView, inset: 10)
                    for v in cardStack.arrangedSubviews { v.widthAnchor.constraint(equalTo: cardStack.widthAnchor).isActive = true }
                    views.append(cardView)
                }
            }
            let colStack = JourneyStyle.stack(views, spacing: 8)
            colBox.addSubview(colStack)
            JourneyStyle.pin(colStack, to: colBox, inset: 12)
            for v in colStack.arrangedSubviews { v.widthAnchor.constraint(equalTo: colStack.widthAnchor).isActive = true }
            columnsStack.addArrangedSubview(colBox)
        }
    }

    func dispose() {
        phaseStepperView.dispose()
        headerButtons.forEach { $0.dispose() }
        cardButtons.forEach { $0.dispose() }
        onMoveCard = nil
        onRefresh = nil
        onTakeOverOrResume = nil
        onQueueDocsSync = nil
        onVerifyPhaseGate = nil
    }
}
