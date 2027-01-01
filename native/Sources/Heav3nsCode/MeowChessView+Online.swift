// [LAYER: UI]
import AppKit
import Foundation

extension MeowChessView {
    // MARK: - Online Ranked Arena Controls & Lifecycle

    func buildOnlineControls() {
        onlinePoolControl.selectedSegment = 1 // Blitz default
        onlinePoolControl.controlSize = .small
        onlinePoolControl.segmentDistribution = .fillEqually
        onlinePoolControl.target = self
        onlinePoolControl.action = #selector(onlinePoolChanged)
        onlinePoolControl.setAccessibilityLabel("Select chess rating pool: Bullet, Blitz, or Rapid")

        rebuildOnlineTimeControlMenu()
        onlinePresetPicker.controlSize = .small
        onlinePresetPicker.target = self
        onlinePresetPicker.action = #selector(onlinePresetChanged)
        onlinePresetPicker.setAccessibilityLabel("Select online time control")

        onlineRangePicker.addItems(withTitles: ["±150 ELO", "±300 ELO", "±600 ELO", "Any ELO"])
        onlineRangePicker.selectItem(at: 2)
        onlineRangePicker.controlSize = .small
        onlineRangePicker.target = self
        onlineRangePicker.action = #selector(onlineRangeChanged)
        onlineRangePicker.setAccessibilityLabel("Maximum matchmaking rating spread")

        let tcRow = JourneyStyle.stack([onlinePresetPicker, onlineRangePicker], vertical: false, spacing: 4)
        tcRow.distribution = .fillEqually

        findMatchButton.controlSize = .small
        findMatchButton.bezelColor = MeowNocturnePalette.violetPrimary
        onlineStatusLabel.maximumNumberOfLines = 2
        onlineStatusLabel.textColor = MeowNocturnePalette.lavenderHighlight
        onlineRatingSummaryLabel.maximumNumberOfLines = 2
        onlineRatingSummaryLabel.textColor = MeowNocturnePalette.textSilver

        onlineLeaderboardText.isEditable = false
        onlineLeaderboardText.isSelectable = true
        onlineLeaderboardText.isRichText = false
        onlineLeaderboardText.font = MeowNocturneTypography.notationMono
        onlineLeaderboardText.textColor = MeowNocturnePalette.textPearl
        onlineLeaderboardText.backgroundColor = MeowNocturnePalette.canvasBase
        onlineLeaderboardText.textContainerInset = NSSize(width: 6, height: 4)
        onlineLeaderboardText.autoresizingMask = [.width]
        onlineLeaderboardText.isVerticallyResizable = true
        onlineLeaderboardText.textContainer?.widthTracksTextView = true

        onlineLeaderboardScroll.documentView = onlineLeaderboardText
        onlineLeaderboardScroll.hasVerticalScroller = true
        onlineLeaderboardScroll.borderType = .noBorder
        onlineLeaderboardScroll.wantsLayer = true
        onlineLeaderboardScroll.layer?.cornerRadius = 7
        onlineLeaderboardScroll.layer?.borderWidth = 1.0
        onlineLeaderboardScroll.layer?.borderColor = MeowNocturnePalette.borderSubtle.cgColor
        onlineLeaderboardScroll.heightAnchor.constraint(equalToConstant: 82).isActive = true

        refreshLeaderboardButton.controlSize = .mini
        openWebArenaButton.controlSize = .mini
        let lbHeader = JourneyStyle.stack([
            JourneyStyle.label("Pool Leaderboard", size: 10.5, weight: .semibold, secondary: true),
            NSView(), refreshLeaderboardButton, openWebArenaButton
        ], vertical: false, spacing: 4)

        onlineControls.orientation = .vertical
        onlineControls.alignment = .leading
        onlineControls.spacing = 5
        var onlineSubviews: [NSView] = [onlinePoolControl]
        onlineSubviews.append(contentsOf: buildQuickPairingGridAndChallenges())
        onlineSubviews.append(contentsOf: [
            tcRow,
            findMatchButton,
            onlineStatusLabel,
            onlineRatingSummaryLabel,
            lbHeader,
            onlineLeaderboardScroll
        ])
        onlineSubviews.forEach {
            onlineControls.addArrangedSubview($0)
            $0.widthAnchor.constraint(equalTo: onlineControls.widthAnchor).isActive = true
        }
        onlineControls.isHidden = true
    }

    func rebuildOnlineTimeControlMenu() {
        let pool = selectedOnlinePool
        let presets = ChessTimeControlPreset.allCases.filter { $0.pool == pool }
        onlinePresetPicker.removeAllItems()
        for preset in presets {
            onlinePresetPicker.addItem(withTitle: "\(preset.label) · \(pool.label)")
        }
        if !presets.contains(selectedOnlinePreset) {
            selectedOnlinePreset = pool.defaultPreset
        }
        if let idx = presets.firstIndex(of: selectedOnlinePreset) {
            onlinePresetPicker.selectItem(at: idx)
        }
    }

    var selectedOnlinePool: ChessRatingPool {
        let idx = onlinePoolControl.selectedSegment
        return ChessRatingPool.allCases.indices.contains(idx) ? ChessRatingPool.allCases[idx] : .blitz
    }

    var isOnlineMatchActive: Bool {
        mode == .onlineRanked && activeOnlineMatch?.isActive == true
    }

    func enterOnlineMode() {
        cancelPendingAI()
        resetResignConfirmation()
        boardCanvas.allowBothColors = false
        boardCanvas.clearPremove()
        onlineStatusLabel.stringValue = "Ready for rated matchmaking (\(selectedOnlinePreset.label) \(selectedOnlinePool.label))."
        refreshOnlineArenaData()
        refreshOnlineUIState()
    }

    func stopOnlineTimers() {
        onlineSyncTimer?.invalidate()
        onlineSyncTimer = nil
        onlineSyncCadenceSeconds = 0
        onlineClockTimer?.invalidate()
        onlineClockTimer = nil
        onlineTimeoutClaimInFlight = false
        isOnlinePollInFlight = false
        onlineConsecutiveErrors = 0
        onlineNextPollNotBefore = .distantPast
        resetResignConfirmation()
    }

    func refreshOnlineArenaData() {
        let pool = selectedOnlinePool
        arenaClient.fetchMyProfile { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let profile):
                self.onlineProfile = profile
                if let active = profile.activeMatch {
                    self.activeChallengeInvite = nil
                    self.createChallengeButton.title = "Invite"
                    self.applyServerMatchSnapshot(active, animateLatest: false)
                } else if let q = profile.queue, q.state == "queued" {
                    self.onlineQueueState = q
                    self.ensureOnlineSyncTimerRunning()
                } else if let ch = profile.activeChallenge {
                    self.activeChallengeInvite = ch
                    self.challengeCodeField.stringValue = ch.code
                    self.createChallengeButton.title = "Cancel"
                    self.onlineStatusLabel.stringValue = "Invite \(ch.code) active (\(ch.timeControlLabel)) — waiting for friend…"
                    self.ensureOnlineSyncTimerRunning()
                }
                self.renderOnlineRatingSummary()
                self.refreshOnlineUIState()
            case .failure(let err):
                self.onlineRatingSummaryLabel.stringValue = err.localizedDescription
            }
        }
        arenaClient.fetchLeaderboard(pool: pool, includeProvisional: true, limit: 25) { [weak self] result in
            guard let self, self.selectedOnlinePool == pool else { return }
            if case .success(let rows) = result {
                self.onlineLeaderboard = rows
                self.renderOnlineLeaderboard()
            }
        }
    }

    func toggleOnlineMatchmaking() {
        if onlineQueueState?.state == "queued" {
            cancelOnlineQueue()
            return
        }
        if let match = activeOnlineMatch, match.isActive {
            onlineStatusLabel.stringValue = "Finish or abort your live match before queueing again."
            return
        }
        let preset = selectedOnlinePreset
        let maxDelta = selectedOnlineMaxDelta
        findMatchButton.isEnabled = false
        onlineStatusLabel.stringValue = "Joining \(preset.pool.label) \(preset.label) pool…"

        arenaClient.joinQueue(preset: preset, minRatingDelta: min(100, maxDelta), maxRatingDelta: maxDelta) { [weak self] result in
            guard let self else { return }
            self.findMatchButton.isEnabled = true
            switch result {
            case .success(let qState):
                self.handleQueueStateUpdate(qState)
            case .failure(let err):
                self.onlineStatusLabel.stringValue = err.localizedDescription
                self.commentaryLabel.stringValue = err.localizedDescription
                self.refreshOnlineUIState()
            }
        }
    }

    func cancelOnlineQueue() {
        findMatchButton.isEnabled = false
        arenaClient.cancelQueue { [weak self] _ in
            guard let self else { return }
            self.findMatchButton.isEnabled = true
            self.onlineQueueState = nil
            if self.activeOnlineMatch?.isActive != true {
                self.stopOnlineTimers()
            }
            self.onlineStatusLabel.stringValue = "Matchmaking cancelled."
            self.refreshOnlineUIState()
        }
    }

    func handleQueueStateUpdate(_ qState: ChessQueueState) {
        if let matched = qState.activeMatch {
            onlineQueueState = nil
            activeChallengeInvite = nil
            createChallengeButton.title = "Invite"
            applyServerMatchSnapshot(matched, animateLatest: false)
            MeowChessAudioEngine.shared.play(.companionReact)
            return
        }
        if qState.state == "queued" {
            // Mirror server I2 mutual exclusion: entering public queue cancels any open challenge.
            activeChallengeInvite = nil
            createChallengeButton.title = "Invite"
            onlineQueueState = qState
            let waitSecs = max(0, Int(qState.waitMs / 1000))
            let winStr = qState.currentRatingWindow.map { "±\($0)" } ?? "±100"
            onlineStatusLabel.stringValue = "Searching \(selectedOnlinePreset.label) · \(waitSecs)s · Window \(winStr) · \(qState.poolQueuedPlayers) in pool"
            ensureOnlineSyncTimerRunning()
        } else {
            onlineQueueState = nil
            if activeOnlineMatch?.isActive != true {
                stopOnlineTimers()
            }
            onlineStatusLabel.stringValue = "Ready for rated matchmaking."
        }
        refreshOnlineUIState()
    }

    func applyServerMatchSnapshot(
        _ match: ChessOnlineMatch,
        animateLatest: Bool,
        halfRttSeconds: TimeInterval = 0
    ) {
        if let existing = activeOnlineMatch, existing.matchId == match.matchId {
            // Monotonic revision guard: never roll back a newer move or finished game on a stale poll!
            if existing.isFinished && !match.isFinished { return }
            if match.moves.count < existing.moves.count { return }
        }

        let previousMatchId = activeOnlineMatch?.matchId
        let previousPlyCount = activeOnlineMatch?.moves.count ?? 0
        let wasFinished = activeOnlineMatch?.isFinished ?? false

        activeOnlineMatch = match
        // Shift baseline backward by bounded half-RTT so Bullet/Blitz clocks track server truth tightly.
        onlineMatchSyncedAt = Date().addingTimeInterval(-max(0, min(0.25, halfRttSeconds)))
        isSubmittingOnlineMove = false

        let myId = onlineProfile?.accountId
        if let authoritativeColor = match.viewerColor ?? match.playerColor(forAccountId: myId) {
            playerColor = authoritativeColor
        } else if previousMatchId != match.matchId {
            playerColor = .white
        }
        boardCanvas.playerColor = playerColor

        // Dismiss any stale pawn promotion picker whenever match changes, ends, or turn leaves player.
        if !match.isActive || match.turn != playerColor || previousMatchId != match.matchId {
            pendingPromotion = nil
            promotionBar.isHidden = true
        }

        let expectedFlip = (playerColor == .black)
        if previousMatchId != match.matchId {
            boardCanvas.boardFlipped = expectedFlip
            evalBar.boardFlipped = boardCanvas.boardFlipped
            reviewPlyIndex = nil
            moveAssessments.removeAll()
            gameReviewSummary = nil
            boardCanvas.clearPremove()
        }

        // Replay authoritative server move list into local FIDE state (3-fold/50-move remain claimable online!)
        var replayed = MeowChessState(fen: match.initialFEN) ?? MeowChessState()
        replayed.autoTerminateClaimableDraws = false
        for entry in match.moves {
            _ = replayed.makeUCIMove(entry.uci)
        }
        game = replayed

        let newMoveArrived = previousMatchId == match.matchId && match.moves.count > previousPlyCount
        let latestMove = newMoveArrived ? game.history.last?.move : nil
        if let latestMove, animateLatest {
            playMoveFeedbackSound(for: latestMove, status: game.status)
        }

        // Fair-play enforcement: disable live Eval Bar during active online matches, unlock on completion!
        evalBar.isHidden = match.isActive || !store.profile.showEvalBar
        boardCanvas.allowPremove = match.isActive

        if match.isActive {
            ensureOnlineSyncTimerRunning()
            ensureOnlineClockTimerRunning()
        } else {
            onlineClockTimer?.invalidate()
            onlineClockTimer = nil
            ensureOnlineSyncTimerRunning()
            boardCanvas.clearPremove()
            if !wasFinished {
                refreshOnlineArenaData()
                scheduleBackgroundAnalysis(for: game)
            }
        }

        let stakesLine: String
        if match.isActive {
            let myStakes = playerColor == .white ? match.whiteStakes : match.blackStakes
            let stakesHint = myStakes.map { " · \($0.compactLabel)" } ?? ""
            let turnText = match.turn == playerColor ? "Your move" : "Opponent's move"
            stakesLine = "\(match.pool.label) \(match.timeControlLabel) · \(turnText)\(stakesHint)"
        } else {
            let myDelta = playerColor == .white ? match.whiteDelta : match.blackDelta
            let myNewRating = playerColor == .white ? match.whiteRatingAfter : match.blackRatingAfter
            let deltaStr = myDelta.map { " · ELO \(ChessArenaFormatting.signedDelta($0))" } ?? ""
            let newStr = myNewRating.map { " (\($0))" } ?? ""
            stakesLine = "\(match.formattedTermination())\(deltaStr)\(newStr)"
        }

        refreshOnlineUIState()
        refreshBoardUI(commentary: stakesLine, animatedMove: animateLatest ? latestMove : nil)

        // Automatically fire queued premove when opponent's move lands and it's our turn!
        if match.isActive && match.turn == playerColor, let pre = boardCanvas.queuedPremove {
            boardCanvas.clearPremove()
            let matching = game.legalMoves(from: pre.from).filter { $0.to == pre.to }
            if let chosen = matching.first(where: { $0.promotion == .queen }) ?? matching.first {
                submitOnlineMove(chosen)
            }
        }
    }

    func submitOnlineMove(_ move: ChessMove) {
        guard let match = activeOnlineMatch, match.isActive, !isSubmittingOnlineMove else { return }
        guard match.turn == playerColor else { return }

        isSubmittingOnlineMove = true
        boardCanvas.interactionEnabled = false
        boardCanvas.clearPremove()
        pendingPromotion = nil
        promotionBar.isHidden = true

        // Optimistic slide feedback, reconciled immediately by authoritative server response
        var optimistic = game
        if optimistic.makeMove(move) {
            playMoveFeedbackSound(for: move, status: optimistic.status)
            boardCanvas.animateTransition(move: move, into: optimistic)
        }

        let startedAt = Date()
        let expectedPly = match.moves.count
        arenaClient.submitMove(
            matchId: match.matchId,
            uci: move.uciString,
            claimDraw: false,
            expectedPly: expectedPly
        ) { [weak self] result in
            guard let self else { return }
            self.isSubmittingOnlineMove = false
            let halfRtt = self.computeHalfRttOffset(since: startedAt)
            switch result {
            case .success(let updated):
                self.recordOnlineSyncSuccess()
                self.applyServerMatchSnapshot(updated, animateLatest: false, halfRttSeconds: halfRtt)
            case .failure(let err):
                self.commentaryLabel.stringValue = err.localizedDescription
                self.refreshBoardUI(commentary: err.localizedDescription)
                // Self-heal immediately if a stale-ply or turn conflict occurred
                let syncStart = Date()
                self.arenaClient.fetchMatch(matchId: match.matchId) { [weak self] syncRes in
                    guard let self, !self.isSubmittingOnlineMove else { return }
                    if case .success(let fresh) = syncRes {
                        let syncHalfRtt = self.computeHalfRttOffset(since: syncStart)
                        self.applyServerMatchSnapshot(fresh, animateLatest: false, halfRttSeconds: syncHalfRtt)
                    }
                }
            }
        }
    }

    func handleOnlineResignOrAbort() {
        guard let match = activeOnlineMatch, match.isActive else { return }
        if match.canAbort {
            arenaClient.abort(matchId: match.matchId) { [weak self] result in
                if case .success(let updated) = result {
                    self?.applyServerMatchSnapshot(updated, animateLatest: false)
                }
            }
        } else {
            arenaClient.resign(matchId: match.matchId) { [weak self] result in
                if case .success(let updated) = result {
                    self?.applyServerMatchSnapshot(updated, animateLatest: false)
                }
            }
        }
    }

    func handleOnlineOfferOrClaimDraw() {
        guard let match = activeOnlineMatch, match.isActive else { return }
        arenaClient.offerDraw(matchId: match.matchId) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let updated):
                self.applyServerMatchSnapshot(updated, animateLatest: false)
            case .failure(let err):
                self.commentaryLabel.stringValue = err.localizedDescription
            }
        }
    }

    func handleOnlineDrawResponse(accept: Bool) {
        guard let match = activeOnlineMatch, match.isActive else { return }
        arenaClient.respondDraw(matchId: match.matchId, accept: accept) { [weak self] result in
            guard let self else { return }
            if case .success(let updated) = result {
                self.applyServerMatchSnapshot(updated, animateLatest: false)
            }
        }
    }

    func requestOnlineRematch() {
        guard let match = activeOnlineMatch, match.isFinished else { return }
        arenaClient.requestRematch(matchId: match.matchId) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let updated):
                self.applyServerMatchSnapshot(updated, animateLatest: false)
                if updated.isFinished {
                    self.onlineStatusLabel.stringValue = "Rematch offered — waiting for opponent…"
                    self.ensureOnlineSyncTimerRunning()
                }
            case .failure(let err):
                self.onlineStatusLabel.stringValue = err.localizedDescription
            }
        }
    }

    // MARK: - Two-Tap Resign Confirmation Safety (All Modes)

    func handleResignButtonTapped() {
        guard mode != .puzzles else { return }
        if mode == .onlineRanked {
            guard let match = activeOnlineMatch, match.isActive else { return }
            if match.canAbort {
                resetResignConfirmation()
                handleOnlineResignOrAbort()
                return
            }
        } else {
            guard !game.status.isGameOver else { return }
        }

        if resignConfirmPending {
            resetResignConfirmation()
            if mode == .onlineRanked {
                handleOnlineResignOrAbort()
            } else {
                resignGame()
            }
            return
        }

        resignConfirmPending = true
        resignButton.title = "Confirm?"
        resignButton.bezelColor = MeowNocturnePalette.crimsonCheck
        let item = DispatchWorkItem { [weak self] in
            self?.resetResignConfirmation()
        }
        resignConfirmWorkItem?.cancel()
        resignConfirmWorkItem = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 3.0, execute: item)
    }

    func resetResignConfirmation() {
        resignConfirmWorkItem?.cancel()
        resignConfirmWorkItem = nil
        resignConfirmPending = false
        let abortMode = mode == .onlineRanked && activeOnlineMatch?.canAbort == true
        resignButton.title = abortMode ? "Abort" : "Resign"
        resignButton.bezelColor = nil
    }

    // MARK: - Online Objective-C Selectors

    @objc func onlinePoolChanged() {
        let pool = selectedOnlinePool
        rebuildOnlineTimeControlMenu()
        refreshQuickPairingSelection()
        renderOnlineRatingSummary()
        refreshOnlineUIState()
        arenaClient.fetchLeaderboard(pool: pool, includeProvisional: true, limit: 25) { [weak self] res in
            guard let self, self.selectedOnlinePool == pool else { return }
            if case .success(let rows) = res {
                self.onlineLeaderboard = rows
                self.renderOnlineLeaderboard()
            }
        }
    }

    @objc func onlinePresetChanged() {
        let presets = ChessTimeControlPreset.allCases.filter { $0.pool == selectedOnlinePool }
        let idx = max(0, onlinePresetPicker.indexOfSelectedItem)
        if presets.indices.contains(idx) {
            selectedOnlinePreset = presets[idx]
        }
        refreshQuickPairingSelection()
        refreshOnlineUIState()
    }

    @objc func onlineRangeChanged() {
        let ranges = [150, 300, 600, 1200]
        let idx = max(0, onlineRangePicker.indexOfSelectedItem)
        selectedOnlineMaxDelta = ranges.indices.contains(idx) ? ranges[idx] : 600
    }
}
