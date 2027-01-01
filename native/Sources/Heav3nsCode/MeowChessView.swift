// [LAYER: UI]
import AppKit
import Foundation

/// First-class Meow/ACC Chess application view.
/// Stands independently as a complete chess experience (Play vs 6 calibrated Nekomimi companions,
/// Verified Tactical & Endgame Puzzles, Local 2-Player Pass & Play, deterministic Eval Bar, Hints,
/// ECO Opening recognition, Move-History Scrubbing, FEN/PGN Studio, Post-Game Review, Achievements,
/// and durable game recovery) while expanding to full center-stage beside the live IDE right sidebar.
final class MeowChessView: NSView {
    var onCloseToChat: (() -> Void)?
    var onReviewApproval: (() -> Void)?

    let backdropView = MeowNocturneBackdropView()
    let boardCanvas = MeowChessBoardCanvas()
    let evalBar = MeowChessEvalBar()
    let companionStage = MeowChessCompanionStageView()
    let topPlayerBar = MeowChessPlayerBarView()
    let bottomPlayerBar = MeowChessPlayerBarView()
    let store: MeowChessPersistenceStore
    let arenaClient: IChessArenaClient

    var game = MeowChessState()
    var mode: MeowChessMode = .vsCompanion
    var playerColor: ChessColor = .white
    var opponentCompanionID: CompanionID = .kuroha
    var isAIThinking: Bool = false
    var pendingPromotion: (from: ChessSquare, to: ChessSquare)?
    /// Non-nil when scrubbing through past moves (`0...game.history.count - 1`); nil means live board.
    var reviewPlyIndex: Int? = nil
    var autoFlipLocal2P: Bool = false
    var agentWasRunningDuringMatch: Bool = false

    // Puzzle state
    let puzzles: [MeowChessPuzzle] = MeowChessPuzzleCatalog.verified
    var currentPuzzleIndex: Int = 0
    var puzzleStepIndex: Int = 0
    var puzzleSolvedCurrent: Bool = false

    // Engine & Coach analysis state
    let aiQueue = DispatchQueue(label: "io.meowacc.chess.ai", qos: .userInitiated)
    var aiGeneration: Int = 0
    let aiGenLock = NSLock()
    var lastAnalysis: ChessEngineAnalysis? = nil
    var moveAssessments: [ChessMoveAssessment] = []
    var gameReviewSummary: ChessGameReviewSummary? = nil

    // Online Ranked ELO & Matchmaking state
    var selectedOnlinePreset: ChessTimeControlPreset = .blitz3_2
    var selectedOnlineMaxDelta: Int = 600
    var onlineProfile: ChessPlayerArenaProfile? = nil
    var onlineLeaderboard: [ChessLeaderboardRow] = []
    var onlineQueueState: ChessQueueState? = nil
    var activeOnlineMatch: ChessOnlineMatch? = nil
    var onlineMatchSyncedAt: Date = Date()
    var isSubmittingOnlineMove: Bool = false
    var onlineSyncTimer: Timer? = nil
    var onlineSyncCadenceSeconds: TimeInterval = 0
    var onlineClockTimer: Timer? = nil
    var onlineTimeoutClaimInFlight: Bool = false
    var isOnlinePollInFlight: Bool = false
    var onlineConsecutiveErrors: Int = 0
    var onlineNextPollNotBefore: Date = .distantPast
    var lowTimeAlertFiredForMatchId: String? = nil
    var activeChallengeInvite: ChessChallengeInvite? = nil
    var resignConfirmPending: Bool = false
    var resignConfirmWorkItem: DispatchWorkItem? = nil

    // Top unified product bar
    lazy var backToChatButton = JourneyButton("← Chat") { [weak self] in self?.onCloseToChat?() }
    let opponentAvatar = NSImageView()
    let modeControl = NSSegmentedControl(labels: MeowChessMode.allCases.map(\.label), trackingMode: .selectOne, target: nil, action: nil)
    let turnStatusPill = NSTextField(labelWithString: "Your Move · White")
    lazy var compactHintButton = JourneyButton("Hint") { [weak self] in self?.requestHint() }
    lazy var compactUndoButton = JourneyButton("Undo") { [weak self] in self?.undoTurn() }
    lazy var compactNewButton = JourneyButton("New") { [weak self] in self?.startNewGame() }
    let liveAgentPill = NSTextField(labelWithString: "")
    lazy var liveActionButton = JourneyButton("Review…") { [weak self] in self?.handleLiveAgentAction() }
    var liveAgentNeedsApproval: Bool = false

    // Inline contextual bars (zero modal sheets!)
    let historyBanner = NSStackView()
    let historyBannerLabel = JourneyStyle.label("", size: 11.5, weight: .medium)
    lazy var returnLiveButton = JourneyButton("Return to Live") { [weak self] in self?.jumpToHistoryPly(nil) }

    let promotionBar = NSStackView()
    var promotionButtons: [(ChessPieceKind, JourneyButton)] = []

    let fenPgnBar = NSStackView()
    let fenPgnField = NSTextField()
    lazy var loadFenPgnButton = JourneyButton("Load") { [weak self] in self?.loadCustomFENOrPGN() }
    lazy var copyFenButton = JourneyButton("Copy FEN") { [weak self] in self?.copyFEN() }
    lazy var closeFenPgnButton = JourneyButton("Done") { [weak self] in self?.fenPgnBar.isHidden = true }

    let gameOverBar = NSStackView()
    let gameOverLabel = JourneyStyle.label("", size: 12, weight: .semibold)
    lazy var jumpMistakeButton = JourneyButton("Key Moment") { [weak self] in self?.jumpToKeyMistake() }
    lazy var rematchButton = JourneyButton("Rematch") { [weak self] in
        guard let self else { return }
        if self.mode == .onlineRanked { self.requestOnlineRematch() }
        else { self.startNewGame() }
    }
    lazy var gameOverBackButton = JourneyButton("← Chat") { [weak self] in self?.onCloseToChat?() }

    let drawOfferBar = NSStackView()
    let drawOfferLabel = JourneyStyle.label("", size: 11.5, weight: .semibold)
    lazy var acceptDrawButton = JourneyButton("Accept Draw") { [weak self] in self?.handleOnlineDrawResponse(accept: true) }
    lazy var declineDrawButton = JourneyButton("Decline") { [weak self] in self?.handleOnlineDrawResponse(accept: false) }

    // Compact right-hand chess panel (auto-hides on narrow center columns)
    let sideRail = NSStackView()
    let openingPillLabel = JourneyStyle.label("Opening: Standard", size: 10.5, secondary: true)
    let commentaryLabel = JourneyStyle.label("", size: 11.5, secondary: true)

    // Mode-specific control rows
    let vsCompanionControls = NSStackView()
    let opponentPicker = NSPopUpButton()
    let sideControl = NSSegmentedControl(labels: ["White", "Black"], trackingMode: .selectOne, target: nil, action: nil)

    let puzzleControls = NSStackView()
    let puzzlePicker = NSPopUpButton()
    let puzzleProgressLabel = JourneyStyle.label("", size: 10.5, secondary: true)
    lazy var nextPuzzleButton = JourneyButton("Next Puzzle →") { [weak self] in self?.advanceToNextPuzzle() }

    let local2PControls = NSStackView()
    let autoFlipToggle = NSButton(checkboxWithTitle: "Auto-flip board on turn", target: nil, action: nil)

    // Online Ranked ELO & Automated Matchmaking controls (Quick-Pairing Grid + Friend Challenges)
    let onlineControls = NSStackView()
    let onlinePoolControl = NSSegmentedControl(labels: ChessRatingPool.allCases.map(\.label), trackingMode: .selectOne, target: nil, action: nil)
    var quickPresetButtons: [(ChessTimeControlPreset, JourneyButton)] = []
    let onlinePresetPicker = NSPopUpButton()
    let onlineRangePicker = NSPopUpButton()
    lazy var findMatchButton = JourneyButton("Find Ranked Match (3+2)") { [weak self] in self?.toggleOnlineMatchmaking() }
    let challengeCodeField = NSTextField()
    let challengeRatedToggle = NSButton(checkboxWithTitle: "Rated", target: nil, action: nil)
    lazy var createChallengeButton = JourneyButton("Invite") { [weak self] in self?.createFriendChallenge() }
    lazy var joinChallengeButton = JourneyButton("Join") { [weak self] in self?.joinFriendChallenge() }
    let onlineStatusLabel = JourneyStyle.label("", size: 10.5, secondary: true)
    let onlineRatingSummaryLabel = JourneyStyle.label("", size: 10.5, secondary: true)
    let onlineLeaderboardText = NSTextView()
    let onlineLeaderboardScroll = NSScrollView()
    lazy var refreshLeaderboardButton = JourneyButton("Sync") { [weak self] in self?.refreshOnlineArenaData() }
    lazy var openWebArenaButton = JourneyButton("Arena ↗") { [weak self] in
        guard let self else { return }
        self.arenaClient.openWebArena(pool: self.selectedOnlinePool)
    }

    let blackCapturedLabel = JourneyStyle.label("", size: 11.5, secondary: true)
    let whiteCapturedLabel = JourneyStyle.label("", size: 11.5, secondary: true)
    let moveHistoryText = NSTextView()
    let moveHistoryScroll = NSScrollView()
    lazy var copyPgnButton = JourneyButton("PGN") { [weak self] in self?.copyPGN() }
    lazy var fenStudioButton = JourneyButton("FEN/PGN") { [weak self] in self?.toggleFenPgnBar() }

    // History scrubbing buttons (|<< < > >>|)
    lazy var histStartBtn = JourneyButton("|◀") { [weak self] in self?.stepHistoryStart() }
    lazy var histPrevBtn = JourneyButton("◀") { [weak self] in self?.stepHistoryBack() }
    lazy var histNextBtn = JourneyButton("▶") { [weak self] in self?.stepHistoryForward() }
    lazy var histEndBtn = JourneyButton("▶|") { [weak self] in self?.jumpToHistoryPly(nil) }

    // Main controls
    lazy var hintButton = JourneyButton("Hint", symbol: "lightbulb") { [weak self] in self?.requestHint() }
    lazy var undoButton = JourneyButton("Undo", symbol: "arrow.uturn.backward") { [weak self] in self?.undoTurn() }
    lazy var redoButton = JourneyButton("Redo", symbol: "arrow.uturn.forward") { [weak self] in self?.redoTurn() }
    lazy var newGameButton = JourneyButton("New", symbol: "plus") { [weak self] in self?.startNewGame() }
    lazy var flipButton = JourneyButton("Flip", symbol: "arrow.up.arrow.down") { [weak self] in self?.flipBoard() }
    lazy var drawButton = JourneyButton("Draw", symbol: "equal.circle") { [weak self] in
        guard let self else { return }
        if self.mode == .onlineRanked { self.handleOnlineOfferOrClaimDraw() }
        else { self.claimOrOfferDraw() }
    }
    lazy var resignButton = JourneyButton("Resign", symbol: "flag") { [weak self] in self?.handleResignButtonTapped() }

    // Settings & Profile
    let evalBarToggle = NSButton(checkboxWithTitle: "Eval", target: nil, action: nil)
    let coordsToggle = NSButton(checkboxWithTitle: "Coords", target: nil, action: nil)
    let soundToggle = NSButton(checkboxWithTitle: "Sound", target: nil, action: nil)
    let motionToggle = NSButton(checkboxWithTitle: "Motion", target: nil, action: nil)
    let themePicker = NSPopUpButton()
    let profileStatsLabel = JourneyStyle.label("", size: 10.5, secondary: true)

    var isStandalone: Bool = false {
        didSet {
            backToChatButton.isHidden = isStandalone
            gameOverBackButton.isHidden = isStandalone
        }
    }

    init(
        frame frameRect: NSRect = .zero,
        store: MeowChessPersistenceStore = .shared,
        arenaClient: IChessArenaClient = MeowChessArenaClient(),
        restoreSavedMatch: Bool = true
    ) {
        self.store = store
        self.arenaClient = arenaClient
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        appearance = NSAppearance(named: .darkAqua)
        applyStoredPreferences()
        buildUI()
        if restoreSavedMatch, let restored = store.restoreActiveMatch() {
            restoreFromSaved(restored.match, state: restored.state)
        } else {
            companionStage.update(companionID: opponentCompanionID, mood: .welcome)
            refreshBoardUI(commentary: activePersona.openingQuip)
            scheduleBackgroundAnalysis(for: game)
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        cancelPendingAI()
        stopOnlineTimers()
        arenaClient.dispose()
        backdropView.dispose()
        boardCanvas.dispose()
        evalBar.dispose()
        companionStage.dispose()
        topPlayerBar.dispose()
        bottomPlayerBar.dispose()
        onCloseToChat = nil
        onReviewApproval = nil
    }

    var activeCompanion: CompanionProfile { CompanionCatalog.profile(for: opponentCompanionID) }
    var activePersona: MeowChessPersona { MeowChessPersona.forCompanion(opponentCompanionID) }

    func updateCompanionAndTelemetry(profile: CompanionProfile, snapshot: ExecutionTelemetrySnapshot) {
        // Only auto-sync opponent companion before a game starts (don't swap opponent mid-match!)
        if mode == .vsCompanion && game.history.isEmpty && !isAIThinking {
            opponentCompanionID = profile.id
            if let idx = CompanionID.allCases.firstIndex(of: profile.id) {
                opponentPicker.selectItem(at: idx)
            }
            refreshPersonaHeader()
        }

        if snapshot.lifecyclePhase.isLiveWork {
            agentWasRunningDuringMatch = true
        }

        let timing = snapshot.timing.totalElapsedMs.flatMap { $0 >= 1000 ? " · \(ExecutionTimingBreakdown.formatDuration($0))" : nil } ?? ""
        if snapshot.requiresUserAttention && snapshot.lifecyclePhase == .awaitingInput {
            liveAgentNeedsApproval = true
            liveAgentPill.stringValue = "Approval needed"
            liveAgentPill.textColor = .systemOrange
            liveAgentPill.isHidden = false
            liveActionButton.title = "Review…"
            liveActionButton.bezelColor = .systemOrange
            liveActionButton.isHidden = false
        } else if snapshot.lifecyclePhase == .completed {
            liveAgentNeedsApproval = false
            liveAgentPill.stringValue = "Agent completed\(timing)"
            liveAgentPill.textColor = .systemGreen
            liveAgentPill.isHidden = false
            liveActionButton.title = "View Results →"
            liveActionButton.bezelColor = .systemGreen
            liveActionButton.isHidden = isStandalone
        } else if snapshot.lifecyclePhase.isLiveWork {
            liveAgentNeedsApproval = false
            liveAgentPill.stringValue = "\(snapshot.lifecyclePhase.displayLabel)\(timing)"
            liveAgentPill.textColor = .secondaryLabelColor
            liveAgentPill.isHidden = false
            liveActionButton.isHidden = true
        } else {
            liveAgentNeedsApproval = false
            liveAgentPill.isHidden = true
            liveActionButton.isHidden = true
        }
    }

    private func handleLiveAgentAction() {
        if liveAgentNeedsApproval {
            onReviewApproval?()
        } else {
            onCloseToChat?()
        }
    }

    private func applyStoredPreferences() {
        let p = store.profile
        boardCanvas.theme = ChessBoardTheme(rawValue: p.boardThemeRaw) ?? .nocturneViolet
        boardCanvas.showCoordinates = p.showCoordinates
        boardCanvas.animationsEnabled = p.ambientMotionEnabled
        companionStage.ambientMotionEnabled = p.ambientMotionEnabled
        evalBar.isHidden = !p.showEvalBar
        MeowChessAudioEngine.shared.isEnabled = p.soundEnabled
    }

    private func buildUI() {
        // 1. Slim unified product top bar
        backToChatButton.controlSize = .small
        backToChatButton.toolTip = "Return to Conversation (Esc) — your chess match is saved automatically"

        opponentAvatar.translatesAutoresizingMaskIntoConstraints = false
        opponentAvatar.wantsLayer = true
        opponentAvatar.layer?.cornerRadius = 6
        opponentAvatar.layer?.masksToBounds = true
        opponentAvatar.imageScaling = .scaleProportionallyUpOrDown
        opponentAvatar.widthAnchor.constraint(equalToConstant: 24).isActive = true
        opponentAvatar.heightAnchor.constraint(equalToConstant: 24).isActive = true

        modeControl.selectedSegment = 0
        modeControl.controlSize = .small
        modeControl.target = self
        modeControl.action = #selector(modeChanged)
        modeControl.setAccessibilityLabel("Chess game mode: Play, Puzzles, or 2-Player")

        turnStatusPill.font = .monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
        turnStatusPill.textColor = .controlAccentColor
        liveAgentPill.font = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
        liveAgentPill.isHidden = true
        liveActionButton.controlSize = .small
        liveActionButton.isHidden = true

        for b in [compactHintButton, compactUndoButton, compactNewButton] {
            b.controlSize = .small
            b.isHidden = true
        }

        let topBar = JourneyStyle.stack([
            backToChatButton, opponentAvatar, modeControl, turnStatusPill, NSView(),
            compactHintButton, compactUndoButton, compactNewButton, liveAgentPill, liveActionButton
        ], vertical: false, spacing: 8)

        // 2. Inline contextual bars (zero modals!)
        configureBanner(historyBanner, tint: NSColor.systemIndigo.withAlphaComponent(0.14))
        returnLiveButton.controlSize = .small
        [historyBannerLabel, NSView(), returnLiveButton].forEach(historyBanner.addArrangedSubview)
        historyBanner.isHidden = true

        configureBanner(promotionBar, tint: NSColor.controlAccentColor.withAlphaComponent(0.14))
        promotionBar.addArrangedSubview(JourneyStyle.label("Promote pawn:", size: 12, weight: .semibold))
        promotionButtons = []
        for kind in [ChessPieceKind.queen, .rook, .bishop, .knight] {
            let btn = JourneyButton("\(kind.glyph(for: playerColor)) \(kind.accessibleName)") { [weak self] in
                self?.completePromotion(with: kind)
            }
            btn.controlSize = .small
            promotionButtons.append((kind, btn))
            promotionBar.addArrangedSubview(btn)
        }
        let cancelPromo = JourneyButton("Cancel") { [weak self] in
            self?.pendingPromotion = nil
            self?.promotionBar.isHidden = true
        }
        cancelPromo.controlSize = .small
        promotionBar.addArrangedSubview(cancelPromo)
        promotionBar.isHidden = true

        configureBanner(fenPgnBar, tint: NSColor.controlBackgroundColor)
        fenPgnField.placeholderString = "Paste FEN or PGN to load & analyze…"
        fenPgnField.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        fenPgnField.controlSize = .small
        fenPgnField.setContentHuggingPriority(.init(1), for: .horizontal)
        for b in [loadFenPgnButton, copyFenButton, closeFenPgnButton] { b.controlSize = .small }
        [fenPgnField, loadFenPgnButton, copyFenButton, closeFenPgnButton].forEach(fenPgnBar.addArrangedSubview)
        fenPgnBar.isHidden = true

        configureBanner(gameOverBar, tint: NSColor.systemGreen.withAlphaComponent(0.12))
        jumpMistakeButton.controlSize = .small; jumpMistakeButton.isHidden = true
        rematchButton.controlSize = .small; rematchButton.bezelColor = .controlAccentColor
        gameOverBackButton.controlSize = .small
        [gameOverLabel, NSView(), jumpMistakeButton, rematchButton, gameOverBackButton].forEach(gameOverBar.addArrangedSubview)
        gameOverBar.isHidden = true

        configureBanner(drawOfferBar, tint: MeowNocturnePalette.violetPrimary.withAlphaComponent(0.18))
        acceptDrawButton.controlSize = .small; acceptDrawButton.bezelColor = MeowNocturnePalette.emeraldSuccess
        declineDrawButton.controlSize = .small
        [drawOfferLabel, NSView(), acceptDrawButton, declineDrawButton].forEach(drawOfferBar.addArrangedSubview)
        drawOfferBar.isHidden = true

        // 3. Eval Bar + Board Column (Top Player HUD + 8x8 Board Canvas + Bottom Player HUD)
        evalBar.widthAnchor.constraint(equalToConstant: 20).isActive = true
        boardCanvas.translatesAutoresizingMaskIntoConstraints = false
        boardCanvas.setContentHuggingPriority(.init(1), for: .horizontal)
        boardCanvas.setContentHuggingPriority(.init(1), for: .vertical)
        boardCanvas.setContentCompressionResistancePriority(.init(1), for: .horizontal)
        boardCanvas.setContentCompressionResistancePriority(.init(1), for: .vertical)
        boardCanvas.onMoveRequested = { [weak self] from, to in self?.handleUserMoveRequest(from: from, to: to) }
        boardCanvas.onEscapePressed = { [weak self] in
            guard let self else { return }
            if self.reviewPlyIndex != nil { self.jumpToHistoryPly(nil) }
            else { self.onCloseToChat?() }
        }
        boardCanvas.onBoardFrameChanged = { [weak self] frame in
            self?.evalBar.alignToBoardFrame(minY: frame.minY + 38, height: frame.height)
        }
        boardCanvas.onHistoryScrubRequested = { [weak self] dir in
            guard let self else { return }
            if dir < 0 { self.stepHistoryBack() } else { self.stepHistoryForward() }
        }
        boardCanvas.onFlipRequested = { [weak self] in self?.flipBoard() }
        boardCanvas.onPremoveChanged = { [weak self] _ in
            guard let self, self.mode == .onlineRanked else { return }
            self.refreshBoardUI(commentary: nil)
        }

        let boardColumn = JourneyStyle.stack([topPlayerBar, boardCanvas, bottomPlayerBar], vertical: true, spacing: 6)
        boardColumn.alignment = .leading
        boardColumn.setContentHuggingPriority(.init(1), for: .horizontal)
        boardColumn.setContentHuggingPriority(.init(1), for: .vertical)
        topPlayerBar.widthAnchor.constraint(equalTo: boardColumn.widthAnchor).isActive = true
        boardCanvas.widthAnchor.constraint(equalTo: boardColumn.widthAnchor).isActive = true
        bottomPlayerBar.widthAnchor.constraint(equalTo: boardColumn.widthAnchor).isActive = true

        // 4. Right Chess Rail (Coach, Mode controls, Actions, History Scrubbing, Settings & Profile)
        buildSideRail()

        let mainSplit = JourneyStyle.stack([evalBar, boardColumn, sideRail], vertical: false, spacing: 10)
        mainSplit.alignment = .top
        evalBar.heightAnchor.constraint(equalTo: mainSplit.heightAnchor).isActive = true
        boardColumn.heightAnchor.constraint(equalTo: mainSplit.heightAnchor).isActive = true
        sideRail.heightAnchor.constraint(equalTo: mainSplit.heightAnchor).isActive = true
        mainSplit.setContentHuggingPriority(.init(1), for: .vertical)

        let root = JourneyStyle.stack([
            topBar, JourneyStyle.rule(), historyBanner, promotionBar, drawOfferBar, fenPgnBar, gameOverBar, mainSplit
        ], vertical: true, spacing: 8)
        root.edgeInsets = NSEdgeInsets(top: 10, left: 12, bottom: 10, right: 12)
        for child in root.arrangedSubviews {
            child.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -24).isActive = true
        }
        addSubview(backdropView)
        JourneyStyle.pin(backdropView, to: self)
        addSubview(root)
        JourneyStyle.pin(root, to: self)
        refreshPersonaHeader()
        refreshProfileBadge()
    }

    private func configureBanner(_ stack: NSStackView, tint: NSColor) {
        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = 6
        stack.edgeInsets = NSEdgeInsets(top: 5, left: 10, bottom: 5, right: 10)
        stack.wantsLayer = true
        stack.layer?.cornerRadius = 7
        stack.layer?.backgroundColor = tint.cgColor
    }

    private func buildSideRail() {
        companionStage.heightAnchor.constraint(equalToConstant: 86).isActive = true
        companionStage.onTapped = { [weak self] in self?.handleCompanionStageTapped() }

        commentaryLabel.maximumNumberOfLines = 3
        commentaryLabel.textColor = MeowNocturnePalette.textSilver
        openingPillLabel.maximumNumberOfLines = 1
        openingPillLabel.lineBreakMode = .byTruncatingTail
        openingPillLabel.textColor = MeowNocturnePalette.lavenderHighlight

        // Play vs Companion controls (honest offline strength tiers — no uncalibrated FIDE Elo claim)
        for id in CompanionID.allCases {
            let p = MeowChessPersona.forCompanion(id)
            opponentPicker.addItem(withTitle: "\(id.profile.name) · \(p.honestTierLabel)")
        }
        if let idx = CompanionID.allCases.firstIndex(of: opponentCompanionID) { opponentPicker.selectItem(at: idx) }
        opponentPicker.controlSize = .small
        opponentPicker.target = self; opponentPicker.action = #selector(opponentChanged)
        opponentPicker.setAccessibilityLabel("Choose Meow/ACC chess opponent")

        sideControl.selectedSegment = 0
        sideControl.controlSize = .small
        sideControl.segmentDistribution = .fillEqually
        sideControl.target = self; sideControl.action = #selector(sideChanged)
        sideControl.setAccessibilityLabel("Play as White or Black")

        vsCompanionControls.orientation = .vertical; vsCompanionControls.alignment = .leading; vsCompanionControls.spacing = 5
        [opponentPicker, sideControl].forEach {
            vsCompanionControls.addArrangedSubview($0)
            $0.widthAnchor.constraint(equalTo: vsCompanionControls.widthAnchor).isActive = true
        }

        // Puzzles controls
        for (i, pz) in puzzles.enumerated() {
            puzzlePicker.addItem(withTitle: "#\(i + 1) \(pz.title) (\(pz.rating))")
        }
        puzzlePicker.controlSize = .small
        puzzlePicker.target = self; puzzlePicker.action = #selector(puzzlePicked)
        nextPuzzleButton.controlSize = .small
        let puzzleRow = JourneyStyle.stack([puzzleProgressLabel, NSView(), nextPuzzleButton], vertical: false, spacing: 6)
        puzzleControls.orientation = .vertical; puzzleControls.alignment = .leading; puzzleControls.spacing = 5
        [puzzlePicker, puzzleRow].forEach {
            puzzleControls.addArrangedSubview($0)
            $0.widthAnchor.constraint(equalTo: puzzleControls.widthAnchor).isActive = true
        }
        puzzleControls.isHidden = true

        // Local 2P controls
        autoFlipToggle.controlSize = .small
        autoFlipToggle.target = self; autoFlipToggle.action = #selector(autoFlipChanged)
        local2PControls.orientation = .vertical; local2PControls.alignment = .leading; local2PControls.spacing = 4
        local2PControls.addArrangedSubview(JourneyStyle.label("Local Pass & Play (FIDE 8×8)", size: 11, secondary: true))
        local2PControls.addArrangedSubview(autoFlipToggle)
        local2PControls.isHidden = true

        // Online Ranked ELO & Matchmaking controls
        buildOnlineControls()

        // Move History + Scrubbing
        blackCapturedLabel.maximumNumberOfLines = 1
        whiteCapturedLabel.maximumNumberOfLines = 1
        moveHistoryText.isEditable = false; moveHistoryText.isSelectable = true; moveHistoryText.isRichText = true
        moveHistoryText.delegate = self
        moveHistoryText.linkTextAttributes = [
            .foregroundColor: MeowNocturnePalette.textPearl,
            .cursor: NSCursor.pointingHand
        ]
        moveHistoryText.font = MeowNocturneTypography.notationMono
        moveHistoryText.textColor = MeowNocturnePalette.textPearl
        moveHistoryText.backgroundColor = MeowNocturnePalette.canvasBase
        moveHistoryText.textContainerInset = NSSize(width: 6, height: 5)
        moveHistoryText.autoresizingMask = [.width]; moveHistoryText.isVerticallyResizable = true
        moveHistoryText.textContainer?.widthTracksTextView = true
        moveHistoryScroll.documentView = moveHistoryText
        moveHistoryScroll.hasVerticalScroller = true
        moveHistoryScroll.borderType = .noBorder
        moveHistoryScroll.wantsLayer = true
        moveHistoryScroll.layer?.cornerRadius = 7
        moveHistoryScroll.layer?.borderWidth = 1.0
        moveHistoryScroll.layer?.borderColor = MeowNocturnePalette.borderSubtle.cgColor
        moveHistoryScroll.setContentHuggingPriority(.init(1), for: .vertical)
        moveHistoryScroll.setContentCompressionResistancePriority(.init(1), for: .vertical)

        copyPgnButton.controlSize = .mini
        fenStudioButton.controlSize = .mini
        let movesHeader = JourneyStyle.stack([
            JourneyStyle.label("Moves", size: 10.5, weight: .medium, secondary: true),
            NSView(), fenStudioButton, copyPgnButton
        ], vertical: false, spacing: 4)

        for b in [histStartBtn, histPrevBtn, histNextBtn, histEndBtn] { b.controlSize = .mini }
        let scrubRow = JourneyStyle.stack([histStartBtn, histPrevBtn, histNextBtn, histEndBtn], vertical: false, spacing: 4)
        scrubRow.distribution = .fillEqually

        // Actions
        for b in [hintButton, undoButton, redoButton, newGameButton, flipButton, drawButton, resignButton] { b.controlSize = .small }
        let rowA = JourneyStyle.stack([hintButton, undoButton, redoButton], vertical: false, spacing: 4); rowA.distribution = .fillEqually
        let rowB = JourneyStyle.stack([newGameButton, flipButton], vertical: false, spacing: 4); rowB.distribution = .fillEqually
        let rowC = JourneyStyle.stack([drawButton, resignButton], vertical: false, spacing: 4); rowC.distribution = .fillEqually

        // Settings & Profile
        evalBarToggle.controlSize = .mini; evalBarToggle.state = store.profile.showEvalBar ? .on : .off
        evalBarToggle.target = self; evalBarToggle.action = #selector(settingsToggled)
        coordsToggle.controlSize = .mini; coordsToggle.state = store.profile.showCoordinates ? .on : .off
        coordsToggle.target = self; coordsToggle.action = #selector(settingsToggled)
        soundToggle.controlSize = .mini; soundToggle.state = store.profile.soundEnabled ? .on : .off
        soundToggle.target = self; soundToggle.action = #selector(settingsToggled)
        motionToggle.controlSize = .mini; motionToggle.state = store.profile.ambientMotionEnabled ? .on : .off
        motionToggle.target = self; motionToggle.action = #selector(settingsToggled)
        let togglesRow = JourneyStyle.stack([evalBarToggle, coordsToggle, soundToggle, motionToggle], vertical: false, spacing: 4)

        themePicker.addItems(withTitles: ChessBoardTheme.allCases.map(\.label))
        themePicker.selectItem(at: boardCanvas.theme.rawValue)
        themePicker.controlSize = .small
        themePicker.target = self; themePicker.action = #selector(themeChanged)
        themePicker.setAccessibilityLabel("Chessboard theme")

        sideRail.orientation = .vertical
        sideRail.alignment = .leading
        sideRail.spacing = 6
        sideRail.edgeInsets = NSEdgeInsets(top: 8, left: 8, bottom: 8, right: 8)
        sideRail.wantsLayer = true
        sideRail.layer?.cornerRadius = 11
        sideRail.layer?.backgroundColor = MeowNocturnePalette.surfaceRail.cgColor
        sideRail.layer?.borderWidth = 1.0
        sideRail.layer?.borderColor = MeowNocturnePalette.borderSubtle.cgColor
        sideRail.translatesAutoresizingMaskIntoConstraints = false
        sideRail.widthAnchor.constraint(equalToConstant: 242).isActive = true
        [
            companionStage,
            openingPillLabel,
            commentaryLabel,
            JourneyStyle.rule(),
            vsCompanionControls,
            onlineControls,
            puzzleControls,
            local2PControls,
            JourneyStyle.rule(),
            blackCapturedLabel,
            whiteCapturedLabel,
            movesHeader,
            moveHistoryScroll,
            scrubRow,
            rowA,
            rowB,
            rowC,
            JourneyStyle.rule(),
            togglesRow,
            themePicker,
            profileStatsLabel
        ].forEach(sideRail.addArrangedSubview)
        for child in sideRail.arrangedSubviews {
            child.widthAnchor.constraint(equalTo: sideRail.widthAnchor, constant: -16).isActive = true
        }
    }

    override func layout() {
        super.layout()
        let hideRail = bounds.width < 640
        sideRail.isHidden = hideRail
        compactHintButton.isHidden = !hideRail
        compactUndoButton.isHidden = !hideRail
        compactNewButton.isHidden = !hideRail
    }

    // MARK: - Objective-C Control Handlers

    @objc private func modeChanged() {
        let selected = MeowChessMode.allCases.indices.contains(modeControl.selectedSegment)
            ? MeowChessMode.allCases[modeControl.selectedSegment] : .vsCompanion
        switchMode(selected)
    }

    @objc private func opponentChanged() {
        let idx = max(0, opponentPicker.indexOfSelectedItem)
        guard CompanionID.allCases.indices.contains(idx) else { return }
        opponentCompanionID = CompanionID.allCases[idx]
        refreshPersonaHeader()
        if mode == .vsCompanion && !game.status.isGameOver && game.turn != playerColor {
            scheduleAIMove()
        } else {
            refreshBoardUI(commentary: activePersona.openingQuip)
        }
    }

    @objc private func sideChanged() {
        let chosen: ChessColor = sideControl.selectedSegment == 1 ? .black : .white
        guard chosen != playerColor else { return }
        startNewGame(asSide: chosen)
    }

    @objc private func puzzlePicked() {
        loadPuzzle(at: max(0, puzzlePicker.indexOfSelectedItem))
    }

    @objc private func autoFlipChanged() {
        autoFlipLocal2P = autoFlipToggle.state == .on
    }

    @objc private func settingsToggled() {
        let showEval = evalBarToggle.state == .on
        let showCoords = coordsToggle.state == .on
        let soundOn = soundToggle.state == .on
        let motionOn = motionToggle.state == .on
        evalBar.isHidden = isOnlineMatchActive || !showEval
        boardCanvas.showCoordinates = showCoords
        boardCanvas.animationsEnabled = motionOn
        companionStage.ambientMotionEnabled = motionOn
        MeowChessAudioEngine.shared.isEnabled = soundOn
        store.update {
            $0.showEvalBar = showEval
            $0.showCoordinates = showCoords
            $0.soundEnabled = soundOn
            $0.ambientMotionEnabled = motionOn
        }
    }

    @objc private func themeChanged() {
        let chosen = ChessBoardTheme(rawValue: themePicker.indexOfSelectedItem) ?? .nocturneViolet
        boardCanvas.theme = chosen
        store.update { $0.boardThemeRaw = chosen.rawValue }
    }
}
