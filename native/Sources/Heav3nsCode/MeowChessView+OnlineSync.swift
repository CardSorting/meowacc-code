// [LAYER: UI]
import AppKit
import Foundation

extension MeowChessView {
    // MARK: - Adaptive Online Sync, RTT Clock Compensation & HUD Rendering

    /// Computes the optimal server poll interval based on current match pace & turn ownership.
    /// - Bullet/Blitz awaiting opponent move: `0.35s` (snappy real-time cadence)
    /// - Rematch handshake pending: `0.60s`
    /// - Queue / Friend Invite / Rapid / Own turn: `1.00s`
    /// - Idle / Finished without rematch: `0` (timer stopped cleanly)
    func desiredOnlineSyncInterval() -> TimeInterval {
        guard mode == .onlineRanked else { return 0 }
        if onlineQueueState?.state == "queued" || activeChallengeInvite != nil {
            return 1.0
        }
        guard let match = activeOnlineMatch else { return 0 }
        if match.isActive {
            if match.turn != playerColor && (match.pool == .bullet || match.pool == .blitz) {
                return 0.35
            }
            return 1.0
        }
        if match.rematchOfferedBy != nil {
            return 0.6
        }
        return 0
    }

    func ensureOnlineSyncTimerRunning() {
        let desired = desiredOnlineSyncInterval()
        guard desired > 0 else {
            onlineSyncTimer?.invalidate()
            onlineSyncTimer = nil
            onlineSyncCadenceSeconds = 0
            return
        }
        if onlineSyncTimer != nil && abs(onlineSyncCadenceSeconds - desired) < 0.01 {
            return
        }
        onlineSyncTimer?.invalidate()
        onlineSyncCadenceSeconds = desired
        onlineSyncTimer = Timer.scheduledTimer(withTimeInterval: desired, repeats: true) { [weak self] _ in
            self?.tickOnlineServerSync()
        }
    }

    func ensureOnlineClockTimerRunning() {
        guard onlineClockTimer == nil else { return }
        onlineClockTimer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            self?.tickOnlineClocks()
        }
    }

    func recordOnlineSyncError(_ err: Error) {
        onlineConsecutiveErrors = min(onlineConsecutiveErrors + 1, 6)
        let backoffSecs = min(8.0, pow(2.0, Double(onlineConsecutiveErrors - 1)))
        onlineNextPollNotBefore = Date().addingTimeInterval(backoffSecs)
        onlineStatusLabel.stringValue = "Reconnecting… (\(err.localizedDescription))"
    }

    func recordOnlineSyncSuccess() {
        onlineConsecutiveErrors = 0
        onlineNextPollNotBefore = .distantPast
    }

    /// Computes bounded half-RTT compensation (`0...250ms`) so displayed Bullet clocks align closely
    /// with server truth despite network latency.
    func computeHalfRttOffset(since requestStartedAt: Date) -> TimeInterval {
        let rtt = max(0, Date().timeIntervalSince(requestStartedAt))
        return min(0.25, rtt * 0.5)
    }

    func tickOnlineServerSync() {
        guard mode == .onlineRanked else {
            stopOnlineTimers()
            return
        }
        guard !isOnlinePollInFlight, !isSubmittingOnlineMove else { return }
        guard Date() >= onlineNextPollNotBefore else { return }

        if let inv = activeChallengeInvite,
           inv.expiresAtMs > 0,
           Int64(Date().timeIntervalSince1970 * 1000.0) >= inv.expiresAtMs {
            activeChallengeInvite = nil
            createChallengeButton.title = "Invite"
            onlineStatusLabel.stringValue = "Friend challenge invite expired."
            if onlineQueueState?.state != "queued" && activeOnlineMatch?.isActive != true {
                stopOnlineTimers()
                return
            }
        }

        if onlineQueueState?.state == "queued" || activeChallengeInvite != nil {
            isOnlinePollInFlight = true
            arenaClient.pollQueueStatus { [weak self] result in
                guard let self else { return }
                self.isOnlinePollInFlight = false
                switch result {
                case .success(let q):
                    self.recordOnlineSyncSuccess()
                    if q.activeMatch != nil {
                        self.activeChallengeInvite = nil
                        self.createChallengeButton.title = "Invite"
                    }
                    self.handleQueueStateUpdate(q)
                case .failure(let err):
                    self.recordOnlineSyncError(err)
                }
            }
            return
        }

        guard let match = activeOnlineMatch else {
            stopOnlineTimers()
            return
        }
        guard match.isActive || match.rematchOfferedBy != nil else {
            ensureOnlineSyncTimerRunning()
            return
        }

        let startedAt = Date()
        isOnlinePollInFlight = true
        arenaClient.fetchMatch(matchId: match.matchId) { [weak self] result in
            guard let self else { return }
            self.isOnlinePollInFlight = false
            // Never let a background poll overwrite an in-flight optimistic move submission!
            guard !self.isSubmittingOnlineMove else { return }
            let halfRtt = self.computeHalfRttOffset(since: startedAt)
            switch result {
            case .success(let updated):
                self.recordOnlineSyncSuccess()
                if let nextId = updated.rematchMatchId, nextId != match.matchId {
                    let rmStart = Date()
                    self.arenaClient.fetchMatch(matchId: nextId) { [weak self] rmRes in
                        guard let self, !self.isSubmittingOnlineMove else { return }
                        if case .success(let nextMatch) = rmRes {
                            let rmHalfRtt = self.computeHalfRttOffset(since: rmStart)
                            self.applyServerMatchSnapshot(nextMatch, animateLatest: false, halfRttSeconds: rmHalfRtt)
                        }
                    }
                    return
                }
                self.applyServerMatchSnapshot(updated, animateLatest: true, halfRttSeconds: halfRtt)
            case .failure(let err):
                self.recordOnlineSyncError(err)
            }
        }
    }

    func liveOnlineRemainingMs(for color: ChessColor, match: ChessOnlineMatch) -> Int64 {
        let base = color == .white ? match.effectiveWhiteRemainingMs : match.effectiveBlackRemainingMs
        guard match.isActive, match.moves.count >= 2, match.turn == color else {
            return max(0, base)
        }
        let elapsedMs = Int64(Date().timeIntervalSince(onlineMatchSyncedAt) * 1000.0)
        return max(0, base - max(0, elapsedMs))
    }

    func tickOnlineClocks() {
        guard mode == .onlineRanked, let match = activeOnlineMatch, match.isActive else {
            onlineClockTimer?.invalidate()
            onlineClockTimer = nil
            return
        }
        refreshPlayerBars()
        // Subtle one-shot low-time warning chime when your own clock crosses under 10 seconds
        if match.moves.count >= 2 && match.turn == playerColor {
            let myMs = liveOnlineRemainingMs(for: playerColor, match: match)
            if myMs > 0 && myMs <= 10_000 && lowTimeAlertFiredForMatchId != match.matchId {
                lowTimeAlertFiredForMatchId = match.matchId
                MeowChessAudioEngine.shared.play(.lowTime)
            }
        }
        let activeMs = liveOnlineRemainingMs(for: match.turn, match: match)
        if match.moves.count >= 2 && activeMs == 0 && !onlineTimeoutClaimInFlight {
            onlineTimeoutClaimInFlight = true
            arenaClient.claimTimeout(matchId: match.matchId) { [weak self] result in
                guard let self else { return }
                self.onlineTimeoutClaimInFlight = false
                if case .success(let settled) = result {
                    self.applyServerMatchSnapshot(settled, animateLatest: false)
                }
            }
        }
    }

    // MARK: - HUD Refresh Helpers

    func refreshOnlineUIState() {
        let queued = onlineQueueState?.state == "queued"
        let liveMatch = activeOnlineMatch?.isActive == true
        if queued {
            findMatchButton.title = "Cancel Search"
            findMatchButton.bezelColor = MeowNocturnePalette.crimsonCheck
        } else if liveMatch {
            findMatchButton.title = "Match In Progress"
            findMatchButton.bezelColor = MeowNocturnePalette.surfaceElevated
        } else {
            findMatchButton.title = "Find Ranked Match (\(selectedOnlinePreset.label))"
            findMatchButton.bezelColor = MeowNocturnePalette.violetPrimary
        }
        findMatchButton.isEnabled = !liveMatch

        if mode == .onlineRanked, let match = activeOnlineMatch, match.isActive {
            if let offeredBy = match.drawOfferedBy, offeredBy != playerColor {
                let oppName = offeredBy == .white ? match.whiteName : match.blackName
                drawOfferLabel.stringValue = "\(oppName) offered a draw."
                drawOfferBar.isHidden = false
                drawButton.title = "Accept Draw"
                drawButton.isEnabled = true
            } else if match.drawOfferedBy == playerColor {
                drawOfferBar.isHidden = true
                drawButton.title = "Draw Sent"
                drawButton.isEnabled = false
            } else {
                drawOfferBar.isHidden = true
                drawButton.title = match.canClaimDraw ? "Claim Draw" : "Draw"
                drawButton.isEnabled = true
            }
        } else {
            drawOfferBar.isHidden = true
            drawButton.title = "Draw"
        }

        if !resignConfirmPending {
            resignButton.title = (mode == .onlineRanked && activeOnlineMatch?.canAbort == true) ? "Abort" : "Resign"
        }
    }

    func renderOnlineRatingSummary() {
        guard let profile = onlineProfile else {
            onlineRatingSummaryLabel.stringValue = "Sign in to MEOW/ACC to track Bullet · Blitz · Rapid ELO."
            return
        }
        let pool = selectedOnlinePool
        let line1: String
        if let pr = profile.rating(for: pool) {
            let prov = pr.provisional ? "?" : ""
            let rankStr = pr.rank.map { " · #\($0)" } ?? ""
            line1 = "\(pool.label) \(pr.rating)\(prov) · \(pr.league.label)\(rankStr) · W\(pr.wins)-D\(pr.draws)-L\(pr.losses)"
        } else {
            line1 = "\(profile.displayName) · Overall \(profile.overallRating) · \(profile.overallLeague.label)"
        }
        if let form = profile.recentFormSummary(for: pool) {
            onlineRatingSummaryLabel.stringValue = "\(line1)\n\(form)"
        } else {
            onlineRatingSummaryLabel.stringValue = line1
        }
    }

    func renderOnlineLeaderboard() {
        if onlineLeaderboard.isEmpty {
            onlineLeaderboardText.string = "No ranked \(selectedOnlinePool.label) games yet.\nJoin queue to claim #1!"
            return
        }
        let lines = onlineLeaderboard.prefix(15).map { row -> String in
            let prov = row.provisional ? "?" : " "
            let name = String(row.displayName.prefix(11))
            return String(format: "%2d. %-11@ %4d%@ %d-%d-%d", row.rank, name as NSString, row.rating, prov as NSString, row.wins, row.draws, row.losses)
        }
        onlineLeaderboardText.string = lines.joined(separator: "\n")
    }

    func refreshPlayerBars() {
        let shown = displayedState()
        let topColor: ChessColor = boardCanvas.boardFlipped ? .white : .black
        let bottomColor: ChessColor = topColor.opposite
        let adv = shown.whiteMaterialAdvantage

        func glyphs(for side: ChessColor) -> String {
            let caps = side == .white ? shown.capturedByWhite : shown.capturedByBlack
            return caps.sorted { $0.kind.displayPoints > $1.kind.displayPoints }.map(\.glyph).joined()
        }

        func matAdv(for side: ChessColor) -> Int {
            side == .white ? max(0, adv) : max(0, -adv)
        }

        if mode == .onlineRanked, let match = activeOnlineMatch {
            func configureSide(_ bar: MeowChessPlayerBarView, color: ChessColor) {
                let name = color == .white ? match.whiteName : match.blackName
                let beforeRating = color == .white ? match.whiteRatingBefore : match.blackRatingBefore
                let afterRating = color == .white ? match.whiteRatingAfter : match.blackRatingAfter
                let displayRating = match.isFinished ? (afterRating ?? beforeRating) : beforeRating
                let prov = color == .white ? match.whiteProvisional : match.blackProvisional
                let league = ChessLeagueTier.from(rating: displayRating)
                let delta = match.isFinished ? (color == .white ? match.whiteDelta : match.blackDelta) : nil
                let clock = liveOnlineRemainingMs(for: color, match: match)
                bar.configure(
                    color: color,
                    name: name,
                    ratingText: "\(displayRating)\(prov ? "?" : "") · \(league.label)",
                    leagueColor: league.accentColor,
                    delta: delta,
                    capturedGlyphs: glyphs(for: color),
                    materialAdvantage: matAdv(for: color),
                    clockMs: clock,
                    isActiveTurn: match.isActive && match.turn == color
                )
            }
            configureSide(topPlayerBar, color: topColor)
            configureSide(bottomPlayerBar, color: bottomColor)
            return
        }

        func labelForOffline(_ color: ChessColor) -> (String, String?) {
            if mode == .localTwoPlayer {
                return (color == .white ? "White" : "Black", "Pass & Play")
            }
            if mode == .puzzles {
                return (color == playerColor ? "You (Solver)" : "Puzzle Line", nil)
            }
            if color == playerColor {
                let rating = onlineProfile?.rating(for: selectedOnlinePool).map { "ELO \($0.rating)\($0.provisional ? "?" : "")" }
                return ("You", rating)
            }
            return (activeCompanion.name, activePersona.honestTierLabel)
        }

        let topInfo = labelForOffline(topColor)
        let botInfo = labelForOffline(bottomColor)
        topPlayerBar.configure(
            color: topColor,
            name: topInfo.0,
            ratingText: topInfo.1,
            capturedGlyphs: glyphs(for: topColor),
            materialAdvantage: matAdv(for: topColor),
            clockMs: nil,
            isActiveTurn: !shown.status.isGameOver && shown.turn == topColor
        )
        bottomPlayerBar.configure(
            color: bottomColor,
            name: botInfo.0,
            ratingText: botInfo.1,
            capturedGlyphs: glyphs(for: bottomColor),
            materialAdvantage: matAdv(for: bottomColor),
            clockMs: nil,
            isActiveTurn: !shown.status.isGameOver && shown.turn == bottomColor
        )
    }
}
