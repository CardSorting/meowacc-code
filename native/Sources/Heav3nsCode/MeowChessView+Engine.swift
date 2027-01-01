// [LAYER: UI]
import AppKit
import Foundation

extension MeowChessView {
    // MARK: - AI Lifecycle & Generation Safety

    func cancelPendingAI() {
        aiGenLock.lock()
        aiGeneration += 1
        aiGenLock.unlock()
        isAIThinking = false
    }

    func currentAIGeneration() -> Int {
        aiGenLock.lock()
        defer { aiGenLock.unlock() }
        return aiGeneration
    }

    // MARK: - Mode Switching & Restoration

    func switchMode(_ newMode: MeowChessMode) {
        guard newMode != mode else { return }
        cancelPendingAI()
        if mode == .onlineRanked && newMode != .onlineRanked {
            stopOnlineTimers()
            boardCanvas.allowPremove = false
            boardCanvas.clearPremove()
            evalBar.isHidden = !store.profile.showEvalBar
        }
        mode = newMode
        if let idx = MeowChessMode.allCases.firstIndex(of: newMode) {
            modeControl.selectedSegment = idx
        }
        reviewPlyIndex = nil
        pendingPromotion = nil
        promotionBar.isHidden = true
        drawOfferBar.isHidden = true
        boardCanvas.hintArrow = nil
        resetResignConfirmation()

        vsCompanionControls.isHidden = newMode != .vsCompanion
        onlineControls.isHidden = newMode != .onlineRanked
        puzzleControls.isHidden = newMode != .puzzles
        local2PControls.isHidden = newMode != .localTwoPlayer

        switch newMode {
        case .vsCompanion:
            boardCanvas.allowBothColors = false
            startNewGame(asSide: playerColor)
        case .onlineRanked:
            enterOnlineMode()
        case .puzzles:
            boardCanvas.allowBothColors = false
            loadPuzzle(at: currentPuzzleIndex)
        case .localTwoPlayer:
            boardCanvas.allowBothColors = true
            startNewGame(asSide: .white)
        }
    }

    func restoreFromSaved(_ saved: PersistedChessMatch, state: MeowChessState) {
        mode = (saved.mode == .puzzles || saved.mode == .onlineRanked) ? .vsCompanion : saved.mode
        if let idx = MeowChessMode.allCases.firstIndex(of: mode) {
            modeControl.selectedSegment = idx
        }
        playerColor = saved.playerColor
        opponentCompanionID = saved.opponentCompanionID
        if let idx = CompanionID.allCases.firstIndex(of: opponentCompanionID) {
            opponentPicker.selectItem(at: idx)
        }
        sideControl.selectedSegment = playerColor == .white ? 0 : 1
        vsCompanionControls.isHidden = mode != .vsCompanion
        onlineControls.isHidden = true
        puzzleControls.isHidden = true
        local2PControls.isHidden = mode != .localTwoPlayer

        game = state
        boardCanvas.allowBothColors = (mode == .localTwoPlayer)
        boardCanvas.playerColor = playerColor
        boardCanvas.boardFlipped = (mode == .vsCompanion && playerColor == .black)
        evalBar.boardFlipped = boardCanvas.boardFlipped
        boardCanvas.interactionEnabled = true
        refreshPersonaHeader()
        refreshBoardUI(commentary: "Welcome back — resumed your match vs \(activeCompanion.name) (Move \(state.fullmoveNumber)).")
        scheduleBackgroundAnalysis(for: game)
        if mode == .vsCompanion && game.turn != playerColor && !game.status.isGameOver {
            scheduleAIMove()
        }
    }

    // MARK: - Move Handling, Puzzles & Deterministic Coach

    func handleUserMoveRequest(from: ChessSquare, to: ChessSquare) {
        guard reviewPlyIndex == nil else {
            jumpToHistoryPly(nil)
            return
        }
        guard !isAIThinking, !game.status.isGameOver else { return }
        if mode != .localTwoPlayer && game.turn != playerColor { return }

        let matching = game.legalMoves(from: from).filter { $0.to == to }
        guard !matching.isEmpty else { return }

        if matching.contains(where: { $0.promotion != nil }) {
            pendingPromotion = (from, to)
            let moverColor = game.turn
            for (kind, btn) in promotionButtons {
                btn.title = "\(kind.glyph(for: moverColor)) \(kind.accessibleName)"
            }
            promotionBar.isHidden = false
            return
        }
        commitPlayerMove(matching[0])
    }

    func completePromotion(with pieceKind: ChessPieceKind) {
        guard let req = pendingPromotion else { return }
        pendingPromotion = nil
        promotionBar.isHidden = true
        commitPlayerMove(ChessMove(from: req.from, to: req.to, promotion: pieceKind))
    }

    func commitPlayerMove(_ move: ChessMove) {
        if mode == .onlineRanked {
            submitOnlineMove(move)
            return
        }
        if mode == .puzzles {
            handlePuzzleMove(move)
            return
        }

        let stateBefore = game
        let priorAnalysis = lastAnalysis
        guard game.makeMove(move) else { return }

        pendingPromotion = nil
        promotionBar.isHidden = true
        boardCanvas.hintArrow = nil
        reviewPlyIndex = nil
        playMoveFeedbackSound(for: move, status: game.status)
        checkMoveAchievements(move: move)

        if let opening = MeowChessOpeningBook.recognize(history: game.history) {
            store.recordOpening(opening)
        }

        // Persist active match durably on every move
        if !game.status.isGameOver {
            store.saveActiveMatch(mode: mode, state: game, playerColor: playerColor, opponent: opponentCompanionID)
        }

        let plyIdx = max(0, game.history.count - 1)
        let playedSAN = game.history.last?.san ?? move.uciString

        if mode == .localTwoPlayer {
            if autoFlipLocal2P {
                boardCanvas.boardFlipped = (game.turn == .black)
                evalBar.boardFlipped = boardCanvas.boardFlipped
            }
            if game.status.isGameOver {
                finalizeCompletedMatch()
            } else {
                refreshBoardUI(commentary: "\(game.turn.name) to move.", animatedMove: move)
                scheduleBackgroundAnalysis(for: game, evaluateMove: (stateBefore, move, playedSAN, plyIdx, priorAnalysis))
            }
            return
        }

        if game.status.isGameOver {
            boardCanvas.animateTransition(move: move, into: game)
            finalizeCompletedMatch()
            return
        }

        let reaction: String
        if case .check = game.status {
            reaction = "Sharp check! \(activeCompanion.name) is finding a defense…"
        } else if move.captured != nil {
            reaction = "Clean capture! \(activeCompanion.name) is calculating…"
        } else {
            reaction = "\(activeCompanion.name) is thinking…"
        }
        companionStage.update(companionID: opponentCompanionID, mood: .thinking)
        refreshBoardUI(commentary: reaction, animatedMove: move)
        scheduleAIMove(evaluatingPlayerMove: (stateBefore, move, playedSAN, plyIdx, priorAnalysis))
    }

    private func handlePuzzleMove(_ move: ChessMove) {
        guard puzzles.indices.contains(currentPuzzleIndex), !puzzleSolvedCurrent else { return }
        let puzzle = puzzles[currentPuzzleIndex]
        guard puzzleStepIndex < puzzle.solutionUCI.count else { return }

        let expectedUCI = puzzle.solutionUCI[puzzleStepIndex]
        if move.uciString == expectedUCI {
            guard game.makeMove(move) else { return }
            boardCanvas.hintArrow = nil
            playMoveFeedbackSound(for: move, status: game.status)
            puzzleStepIndex += 1

            if puzzleStepIndex >= puzzle.solutionUCI.count {
                puzzleSolvedCurrent = true
                MeowChessAudioEngine.shared.play(.puzzleSolved)
                let unlocked = store.recordPuzzleSolved(puzzle.id)
                let badge = unlocked.first.map { " · Unlocked \($0.title)!" } ?? ""
                companionStage.update(companionID: opponentCompanionID, mood: .celebrating)
                refreshProfileBadge()
                refreshBoardUI(commentary: "Solved “\(puzzle.title)”! ★ \(puzzle.theme)\(badge)", animatedMove: move)
            } else {
                // Auto-play the puzzle's forced opponent reply cleanly
                let replyUCI = puzzle.solutionUCI[puzzleStepIndex]
                puzzleStepIndex += 1
                let replyMove = ChessMove(uci: replyUCI)
                _ = game.makeUCIMove(replyUCI)
                companionStage.update(companionID: opponentCompanionID, mood: .encouraging)
                refreshBoardUI(commentary: "Great move! Find the follow-up to finish the tactic.", animatedMove: replyMove)
            }
        } else {
            companionStage.update(companionID: opponentCompanionID, mood: .encouraging)
            refreshBoardUI(commentary: "Not quite — try another tactic! Hint: \(puzzle.hint)")
        }
    }

    func loadPuzzle(at index: Int) {
        guard !puzzles.isEmpty else { return }
        cancelPendingAI()
        currentPuzzleIndex = index % puzzles.count
        puzzlePicker.selectItem(at: currentPuzzleIndex)
        let pz = puzzles[currentPuzzleIndex]
        game = MeowChessState(fen: pz.fen) ?? MeowChessState()
        playerColor = game.turn
        puzzleStepIndex = 0
        puzzleSolvedCurrent = false
        reviewPlyIndex = nil
        boardCanvas.hintArrow = nil
        boardCanvas.playerColor = playerColor
        boardCanvas.boardFlipped = (playerColor == .black)
        evalBar.boardFlipped = boardCanvas.boardFlipped
        boardCanvas.interactionEnabled = true
        refreshBoardUI(commentary: "\(pz.theme) (\(pz.rating)) — \(playerColor.name) to play and win.")
        scheduleBackgroundAnalysis(for: game)
    }

    func advanceToNextPuzzle() {
        loadPuzzle(at: currentPuzzleIndex + 1)
    }

    // MARK: - Asynchronous AI & Deterministic Coaching Engine

    typealias MoveEvalContext = (before: MeowChessState, move: ChessMove, san: String, ply: Int, prior: ChessEngineAnalysis?)

    func scheduleAIMove(evaluatingPlayerMove evalCtx: MoveEvalContext? = nil) {
        cancelPendingAI()
        let gen = currentAIGeneration()
        let snapshot = game
        let persona = activePersona
        let companionName = activeCompanion.name
        isAIThinking = true
        boardCanvas.interactionEnabled = false
        turnStatusPill.stringValue = "\(companionName) thinking…"

        aiQueue.async { [weak self] in
            guard let self else { return }
            let cancelCheck = { self.currentAIGeneration() != gen }

            // 1. Optional deterministic grading of the player's move
            var assessment: ChessMoveAssessment? = nil
            if let ctx = evalCtx {
                let beforeA = ctx.prior ?? MeowChessAI.analyze(state: ctx.before, depth: 2, maxNodes: 14_000, isCancelled: cancelCheck)
                let afterA = MeowChessAI.analyze(state: snapshot, depth: 2, maxNodes: 14_000, isCancelled: cancelCheck)
                if let beforeA, let afterA, !cancelCheck() {
                    assessment = MeowChessCoach.assessMove(
                        before: ctx.before, played: ctx.move, playedSAN: ctx.san,
                        plyIndex: ctx.ply, beforeAnalysis: beforeA, afterAnalysis: afterA,
                        companionName: companionName
                    )
                }
            }
            if cancelCheck() { return }

            // 2. Calibrated persona AI move
            let move = MeowChessAI.chooseMove(for: snapshot, difficulty: .club, persona: persona, isCancelled: cancelCheck)
            if cancelCheck() { return }

            // 3. Post-reply evaluation for live Eval Bar
            var postAnalysis: ChessEngineAnalysis? = nil
            if let move {
                var afterReply = snapshot
                afterReply.applyUnchecked(move)
                postAnalysis = MeowChessAI.analyze(state: afterReply, depth: 2, maxNodes: 14_000, isCancelled: cancelCheck)
            }

            DispatchQueue.main.async { [weak self] in
                guard let self, self.currentAIGeneration() == gen else { return }
                self.isAIThinking = false
                self.boardCanvas.interactionEnabled = true

                if let assessment {
                    self.moveAssessments.append(assessment)
                }
                if let postAnalysis {
                    self.lastAnalysis = postAnalysis
                    self.evalBar.update(analysis: postAnalysis)
                }

                guard let move, self.game.makeMove(move) else {
                    self.refreshBoardUI(commentary: nil)
                    return
                }
                self.playMoveFeedbackSound(for: move, status: self.game.status)
                if !self.game.status.isGameOver {
                    self.store.saveActiveMatch(mode: self.mode, state: self.game, playerColor: self.playerColor, opponent: self.opponentCompanionID)
                }

                let san = self.game.history.last?.san ?? move.to.algebraic
                if self.game.status.isGameOver {
                    self.boardCanvas.animateTransition(move: move, into: self.game)
                    self.boardCanvas.announceAccessibility("\(companionName) played \(san). \(self.game.status.headline).")
                    self.finalizeCompletedMatch()
                } else {
                    let mood: ChessCompanionMood = {
                        guard let q = assessment?.quality else { return .observing }
                        switch q {
                        case .best: return .celebrating
                        case .good: return .observing
                        case .inaccuracy: return .explaining
                        case .mistake, .blunder: return .encouraging
                        }
                    }()
                    self.companionStage.update(companionID: self.opponentCompanionID, mood: mood)
                    let coachNote = assessment.map { "\($0.explanation) · " } ?? ""
                    let inCheck = self.game.isKingInCheck(self.playerColor)
                    let replyLine = inCheck
                        ? "\(coachNote)\(companionName) played \(san) — Check!"
                        : "\(coachNote)\(companionName) played \(san)."
                    self.boardCanvas.announceAccessibility("\(companionName) played \(san)\(inCheck ? ", check" : ""). Your turn.")
                    self.refreshBoardUI(commentary: replyLine, animatedMove: move)
                }
            }
        }
    }

    func scheduleBackgroundAnalysis(for state: MeowChessState, evaluateMove evalCtx: MoveEvalContext? = nil) {
        let gen = currentAIGeneration()
        let companionName = activeCompanion.name
        aiQueue.async { [weak self] in
            guard let self else { return }
            let cancelCheck = { self.currentAIGeneration() != gen }
            let analysis = MeowChessAI.analyze(state: state, depth: 2, maxNodes: 14_000, isCancelled: cancelCheck)
            var assessment: ChessMoveAssessment? = nil
            if let ctx = evalCtx, let analysis,
               let beforeA = ctx.prior ?? MeowChessAI.analyze(state: ctx.before, depth: 2, maxNodes: 12_000, isCancelled: cancelCheck),
               !cancelCheck() {
                assessment = MeowChessCoach.assessMove(
                    before: ctx.before, played: ctx.move, playedSAN: ctx.san,
                    plyIndex: ctx.ply, beforeAnalysis: beforeA, afterAnalysis: analysis,
                    companionName: companionName
                )
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.currentAIGeneration() == gen else { return }
                if let analysis {
                    self.lastAnalysis = analysis
                    self.evalBar.update(analysis: analysis)
                }
                if let assessment {
                    self.moveAssessments.append(assessment)
                    self.commentaryLabel.stringValue = assessment.explanation
                }
            }
        }
    }

    func requestHint() {
        guard mode != .onlineRanked || activeOnlineMatch?.isFinished == true else { return }
        guard reviewPlyIndex == nil, !isAIThinking, !game.status.isGameOver else { return }
        if mode == .puzzles, puzzles.indices.contains(currentPuzzleIndex), puzzleStepIndex < puzzles[currentPuzzleIndex].solutionUCI.count {
            let pz = puzzles[currentPuzzleIndex]
            if let m = ChessMove(uci: pz.solutionUCI[puzzleStepIndex]) {
                boardCanvas.hintArrow = (m.from, m.to)
            }
            commentaryLabel.stringValue = "\(activeCompanion.name) hint: \(pz.hint)"
            return
        }

        let snapshot = game
        let companionName = activeCompanion.name
        let gen = currentAIGeneration()
        companionStage.update(companionID: opponentCompanionID, mood: .hinting)
        commentaryLabel.stringValue = "\(companionName) is analyzing the best candidate move…"
        aiQueue.async { [weak self] in
            guard let self else { return }
            let analysis = MeowChessAI.analyze(state: snapshot, depth: 2, maxNodes: 20_000) {
                self.currentAIGeneration() != gen
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.currentAIGeneration() == gen, let analysis else { return }
                self.lastAnalysis = analysis
                self.evalBar.update(analysis: analysis)
                if let best = analysis.bestMove {
                    self.boardCanvas.hintArrow = (best.from, best.to)
                }
                self.commentaryLabel.stringValue = MeowChessCoach.hintExplanation(
                    state: snapshot, analysis: analysis, companionName: companionName
                )
            }
        }
    }

    // MARK: - Game Controls, History Scrubbing & FEN/PGN

    func startNewGame(asSide side: ChessColor? = nil) {
        cancelPendingAI()
        resetResignConfirmation()
        if mode == .onlineRanked {
            toggleOnlineMatchmaking()
            return
        }
        if mode == .puzzles {
            loadPuzzle(at: currentPuzzleIndex)
            return
        }
        if let side {
            playerColor = side
            sideControl.selectedSegment = side == .white ? 0 : 1
        }
        reviewPlyIndex = nil
        pendingPromotion = nil
        promotionBar.isHidden = true
        boardCanvas.hintArrow = nil
        moveAssessments.removeAll()
        gameReviewSummary = nil
        lastAnalysis = nil
        evalBar.update(analysis: nil)
        store.clearActiveMatch()

        game = MeowChessState()
        boardCanvas.allowBothColors = (mode == .localTwoPlayer)
        boardCanvas.playerColor = playerColor
        boardCanvas.boardFlipped = (mode == .vsCompanion && playerColor == .black)
        evalBar.boardFlipped = boardCanvas.boardFlipped
        boardCanvas.interactionEnabled = (mode == .localTwoPlayer || playerColor == .white)

        if mode == .vsCompanion && playerColor == .black {
            refreshBoardUI(commentary: "Playing as Black — \(activeCompanion.name) opens as White…")
            scheduleAIMove()
        } else {
            refreshBoardUI(commentary: mode == .localTwoPlayer ? "Local 2-Player match ready — White to move." : activePersona.openingQuip)
        }
    }

    func undoTurn() {
        cancelPendingAI()
        reviewPlyIndex = nil
        pendingPromotion = nil
        promotionBar.isHidden = true
        boardCanvas.hintArrow = nil
        boardCanvas.interactionEnabled = true

        if mode == .vsCompanion && game.turn == playerColor && game.history.count >= 2 {
            game.undoLastMove()
            game.undoLastMove()
        } else {
            game.undoLastMove()
        }
        if !moveAssessments.isEmpty { moveAssessments.removeAll { $0.plyIndex >= game.history.count } }
        gameReviewSummary = nil
        if mode != .puzzles {
            store.saveActiveMatch(mode: mode, state: game, playerColor: playerColor, opponent: opponentCompanionID)
        }
        refreshBoardUI(commentary: "Move taken back — try another line!")
        scheduleBackgroundAnalysis(for: game)
    }

    func redoTurn() {
        guard game.canRedo, !isAIThinking else { return }
        reviewPlyIndex = nil
        boardCanvas.hintArrow = nil
        _ = game.redoLastMove()
        if mode == .vsCompanion && game.turn != playerColor && game.canRedo {
            _ = game.redoLastMove()
        }
        refreshBoardUI(commentary: "Move replayed.")
        scheduleBackgroundAnalysis(for: game)
    }

    func flipBoard() {
        boardCanvas.boardFlipped.toggle()
        evalBar.boardFlipped = boardCanvas.boardFlipped
        refreshPlayerBars()
    }

    func claimOrOfferDraw() {
        guard !game.status.isGameOver, mode != .puzzles else { return }
        cancelPendingAI()
        _ = game.claimDraw()
        boardCanvas.interactionEnabled = false
        finalizeCompletedMatch()
    }

    func resignGame() {
        guard !game.status.isGameOver, mode != .puzzles else { return }
        cancelPendingAI()
        game.resign(side: mode == .localTwoPlayer ? game.turn : playerColor)
        boardCanvas.interactionEnabled = false
        finalizeCompletedMatch()
    }

    // MARK: - Achievements, Audio & UI Refresh

    private func checkMoveAchievements(move: ChessMove) {
        var newly = [ChessAchievementID]()
        if (move.isCastleKingside || move.isCastleQueenside) && store.unlockAchievement(.castledFortress) {
            newly.append(.castledFortress)
        }
        if move.isEnPassant && store.unlockAchievement(.enPassantWhisker) {
            newly.append(.enPassantWhisker)
        }
        if move.promotion != nil && store.unlockAchievement(.promotionCrown) {
            newly.append(.promotionCrown)
        }
        if !newly.isEmpty { refreshProfileBadge() }
    }

    private func finalizeCompletedMatch() {
        let review = MeowChessCoach.summarizeGame(assessments: moveAssessments, playerColor: playerColor)
        gameReviewSummary = review

        var unlocked = [ChessAchievementID]()
        if mode == .vsCompanion {
            let won: Bool
            let draw: Bool
            switch game.status {
            case .checkmate(let w), .resigned(let w):
                won = (w == playerColor); draw = false
            default:
                won = false; draw = true
            }
            unlocked = store.recordCompletedGame(
                won: won, draw: draw, opponent: opponentCompanionID,
                accuracyPercent: moveAssessments.isEmpty ? nil : review.accuracyPercent,
                agentWasRunning: agentWasRunningDuringMatch
            )
            refreshProfileBadge()
        } else {
            store.clearActiveMatch()
        }

        let badge = unlocked.first.map { " · Achievement: \($0.title)!" } ?? ""
        let endMood: ChessCompanionMood
        switch game.status {
        case .checkmate(let winner), .resigned(let winner):
            endMood = (mode == .vsCompanion && winner == playerColor) ? .defeat : .victory
        default:
            endMood = .observing
        }
        companionStage.update(companionID: opponentCompanionID, mood: endMood)
        refreshBoardUI(commentary: review.headline + badge)
    }

    func handleCompanionStageTapped() {
        MeowChessAudioEngine.shared.play(.companionReact)
        if let opening = MeowChessOpeningBook.recognize(history: game.history) {
            commentaryLabel.stringValue = "\(activeCompanion.name): \(opening.tip)"
        } else {
            commentaryLabel.stringValue = "\(activeCompanion.name): \(activePersona.openingQuip)"
        }
    }

    func playMoveFeedbackSound(for move: ChessMove, status: ChessGameStatus) {
        MeowChessAudioEngine.shared.isEnabled = store.profile.soundEnabled
        MeowChessAudioEngine.shared.playForMove(move, resultingStatus: status)
    }

    func displayedState() -> MeowChessState {
        reviewPlyIndex.map { game.state(atPly: $0) } ?? game
    }

    func refreshPersonaHeader() {
        let profile = activeCompanion
        opponentAvatar.image = MeowChessAssetResolver.shared.chessPortrait(for: opponentCompanionID)
            ?? NSImage(systemSymbolName: "cat.fill", accessibilityDescription: profile.name)
        companionStage.update(companionID: opponentCompanionID, mood: isAIThinking ? .thinking : companionStage.mood)
    }

    func refreshProfileBadge() {
        let p = store.profile
        let totalAch = ChessAchievementID.allCases.count
        profileStatsLabel.stringValue = "🏆 \(p.unlockedAchievements.count)/\(totalAch) · W \(p.wins) D \(p.draws) L \(p.losses) · Puzzles \(p.solvedPuzzleIDs.count)/\(puzzles.count)"
        let lines = ChessAchievementID.allCases.map { id in
            let mark = p.unlockedAchievements.contains(id.rawValue) ? "★" : "○"
            return "\(mark) \(id.title): \(id.detail)"
        }
        profileStatsLabel.toolTip = lines.joined(separator: "\n")
    }

    func refreshBoardUI(commentary: String?, animatedMove: ChessMove? = nil) {
        let shown = displayedState()
        let isReviewing = reviewPlyIndex != nil
        if let animatedMove, !isReviewing {
            boardCanvas.animateTransition(move: animatedMove, into: shown)
        } else {
            boardCanvas.update(state: shown)
        }
        let canPlayOnline = mode != .onlineRanked || (activeOnlineMatch?.isActive == true && !isSubmittingOnlineMove)
        boardCanvas.interactionEnabled = !isReviewing && !isAIThinking && canPlayOnline && !game.status.isGameOver && (mode == .localTwoPlayer || game.turn == playerColor)
        refreshPlayerBars()

        if let commentary { commentaryLabel.stringValue = commentary }

        // Sync unified environment atmosphere across backdrop, board, and companion
        if mode == .puzzles && puzzleSolvedCurrent {
            backdropView.atmosphere = .puzzleSolved
        } else {
            switch shown.status {
            case .check: backdropView.atmosphere = .tacticalCheck
            case .checkmate: backdropView.atmosphere = .victory
            case .playing: backdropView.atmosphere = shown.history.isEmpty ? .calm : .focused
            default: backdropView.atmosphere = .calm
            }
        }

        // Opening recognition
        if mode == .puzzles, puzzles.indices.contains(currentPuzzleIndex) {
            let pz = puzzles[currentPuzzleIndex]
            openingPillLabel.stringValue = "\(pz.theme) · Rating \(pz.rating)"
            puzzleProgressLabel.stringValue = "\(store.profile.solvedPuzzleIDs.count)/\(puzzles.count) solved"
        } else if let opening = MeowChessOpeningBook.recognize(history: shown.history) {
            openingPillLabel.stringValue = "\(opening.eco) \(opening.name)"
            openingPillLabel.toolTip = opening.tip
        } else if mode == .onlineRanked {
            if let match = activeOnlineMatch {
                openingPillLabel.stringValue = "\(match.pool.label) \(match.timeControlLabel) · Rated"
            } else if onlineQueueState?.state == "queued" {
                openingPillLabel.stringValue = "Matchmaking · \(selectedOnlinePreset.label)"
            } else {
                openingPillLabel.stringValue = "Online Ranked Arena"
            }
        } else {
            openingPillLabel.stringValue = mode == .localTwoPlayer ? "Local 2-Player" : "Standard Opening"
        }

        // History banner
        historyBanner.isHidden = !isReviewing
        if let ply = reviewPlyIndex {
            historyBannerLabel.stringValue = "Viewing ply \(ply) of \(game.history.count)"
        }

        // Status pill
        let onlineOpponentName: String = {
            guard let match = activeOnlineMatch else { return "Opponent" }
            return playerColor == .white ? match.blackName : match.whiteName
        }()
        if isAIThinking {
            turnStatusPill.stringValue = "\(activeCompanion.name) thinking…"
            turnStatusPill.textColor = .secondaryLabelColor
        } else if isReviewing {
            turnStatusPill.stringValue = "Review Mode"
            turnStatusPill.textColor = .systemIndigo
        } else if mode == .onlineRanked && activeOnlineMatch == nil {
            turnStatusPill.stringValue = onlineQueueState?.state == "queued" ? "Searching \(selectedOnlinePreset.label)…" : "Online Lobby"
            turnStatusPill.textColor = MeowNocturnePalette.lavenderHighlight
        } else if mode == .onlineRanked, boardCanvas.queuedPremove != nil, activeOnlineMatch?.isActive == true {
            turnStatusPill.stringValue = "Premove Queued · Esc to cancel"
            turnStatusPill.textColor = MeowNocturnePalette.magentaSubtle
        } else {
            switch game.status {
            case .playing:
                if mode == .localTwoPlayer {
                    turnStatusPill.stringValue = "\(game.turn.name) to Move"
                } else if mode == .onlineRanked {
                    turnStatusPill.stringValue = game.turn == playerColor ? "Your Move · \(playerColor.name)" : "\(onlineOpponentName)'s Move"
                } else {
                    turnStatusPill.stringValue = game.turn == playerColor ? "Your Move · \(playerColor.name)" : "\(activeCompanion.name)'s Move"
                }
                turnStatusPill.textColor = .controlAccentColor
            case .check(let side):
                turnStatusPill.stringValue = "\(side.name) in Check!"
                turnStatusPill.textColor = .systemOrange
            case .checkmate(let winner):
                turnStatusPill.stringValue = "Checkmate · \(winner.name) Wins"
                turnStatusPill.textColor = (mode == .localTwoPlayer || winner == playerColor) ? .systemGreen : .systemOrange
            default:
                turnStatusPill.stringValue = game.status.headline
                turnStatusPill.textColor = .secondaryLabelColor
            }
        }

        // Inline game-over + review banner
        let showOnlineOver = mode == .onlineRanked && activeOnlineMatch?.isFinished == true
        gameOverBar.isHidden = (!game.status.isGameOver && !showOnlineOver) || mode == .puzzles
        if (game.status.isGameOver || showOnlineOver) && mode != .puzzles {
            if mode == .onlineRanked, let match = activeOnlineMatch {
                let myDelta = playerColor == .white ? match.whiteDelta : match.blackDelta
                let deltaTag = myDelta.map { " · ELO \(ChessArenaFormatting.signedDelta($0))" } ?? ""
                gameOverLabel.stringValue = "\(match.formattedTermination())\(deltaTag)"
                rematchButton.title = match.rematchOfferedBy != nil ? "Accept Rematch" : "Rematch"
                jumpMistakeButton.isHidden = true
            } else {
                let acc = gameReviewSummary.map { " · \($0.accuracyPercent)% accuracy" } ?? ""
                gameOverLabel.stringValue = "\(game.status.headline)\(acc)"
                rematchButton.title = "Rematch"
                jumpMistakeButton.isHidden = gameReviewSummary?.keyMistakePly == nil
            }
        }

        // Material & captures
        let adv = shown.whiteMaterialAdvantage
        let pAdv = (mode == .vsCompanion && playerColor == .black) ? -adv : adv
        let yourAdvStr = pAdv > 0 ? " +\(pAdv)" : ""
        let oppAdvStr = pAdv < 0 ? " +\(-pAdv)" : ""
        let yourCaps = (playerColor == .white ? shown.capturedByWhite : shown.capturedByBlack)
            .sorted { $0.kind.displayPoints > $1.kind.displayPoints }.map(\.glyph).joined()
        let oppCaps = (playerColor == .white ? shown.capturedByBlack : shown.capturedByWhite)
            .sorted { $0.kind.displayPoints > $1.kind.displayPoints }.map(\.glyph).joined()
        whiteCapturedLabel.stringValue = "\(mode == .localTwoPlayer ? "White" : "You")\(yourAdvStr): \(yourCaps.isEmpty ? "—" : yourCaps)"
        let opponentLabel = mode == .localTwoPlayer ? "Black" : (mode == .onlineRanked ? onlineOpponentName : activeCompanion.name)
        blackCapturedLabel.stringValue = "\(opponentLabel)\(oppAdvStr): \(oppCaps.isEmpty ? "—" : oppCaps)"

        // Clickable, ply-highlighted SAN move history with assessment symbols
        renderClickableMoveHistory(isReviewing: isReviewing)

        // Button states (Fair-play: Undo/Redo/Hint strictly disabled during live Online Ranked games)
        let fairPlayLocked = isOnlineMatchActive
        let canUndo = game.canUndo && !isAIThinking && mode != .puzzles && mode != .onlineRanked
        undoButton.isEnabled = canUndo
        compactUndoButton.isEnabled = canUndo
        redoButton.isEnabled = game.canRedo && !isAIThinking && mode != .puzzles && mode != .onlineRanked
        drawButton.isEnabled = mode == .onlineRanked
            ? (isOnlineMatchActive && activeOnlineMatch?.drawOfferedBy != playerColor)
            : (!game.status.isGameOver && mode != .puzzles)
        resignButton.isEnabled = mode == .onlineRanked ? isOnlineMatchActive : (!game.status.isGameOver && mode != .puzzles)
        copyPgnButton.isEnabled = !game.history.isEmpty
        hintButton.isEnabled = !fairPlayLocked && !isReviewing && !isAIThinking && !game.status.isGameOver
        compactHintButton.isEnabled = hintButton.isEnabled

        histStartBtn.isEnabled = !game.history.isEmpty && reviewPlyIndex != 0
        histPrevBtn.isEnabled = !game.history.isEmpty && reviewPlyIndex != 0
        histNextBtn.isEnabled = isReviewing
        histEndBtn.isEnabled = isReviewing
    }
}
