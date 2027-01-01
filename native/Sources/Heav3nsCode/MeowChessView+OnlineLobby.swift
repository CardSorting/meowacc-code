// [LAYER: UI]
import AppKit
import Foundation

extension MeowChessView {
    // MARK: - Lichess / Chess.com Quick-Pairing Grid & Direct Friend Challenge Controls

    func buildQuickPairingGridAndChallenges() -> [NSView] {
        quickPresetButtons = []
        let row1Presets: [ChessTimeControlPreset] = [.bullet1_0, .bullet2_1, .blitz3_0, .blitz3_2]
        let row2Presets: [ChessTimeControlPreset] = [.blitz5_0, .rapid10_0, .rapid15_10]

        func makeTile(_ preset: ChessTimeControlPreset) -> JourneyButton {
            let btn = JourneyButton(preset.label) { [weak self] in
                self?.selectQuickPairingPreset(preset)
            }
            btn.controlSize = .mini
            btn.toolTip = "\(preset.pool.label) \(preset.label) — Click to select this rating pool"
            quickPresetButtons.append((preset, btn))
            return btn
        }

        let r1 = JourneyStyle.stack(row1Presets.map(makeTile), vertical: false, spacing: 3)
        r1.distribution = .fillEqually
        let r2 = JourneyStyle.stack(row2Presets.map(makeTile), vertical: false, spacing: 3)
        r2.distribution = .fillEqually

        challengeCodeField.placeholderString = "Friend code…"
        challengeCodeField.font = MeowNocturneTypography.notationMono
        challengeCodeField.controlSize = .mini
        challengeCodeField.setContentHuggingPriority(.init(1), for: .horizontal)
        challengeRatedToggle.controlSize = .mini
        challengeRatedToggle.state = .on
        challengeRatedToggle.toolTip = "Toggle between Rated (Glicko-2 ELO) and Casual (unrated) friend invites"
        createChallengeButton.controlSize = .mini
        createChallengeButton.toolTip = "Create a 6-character invite code for a friend in the selected time control"
        joinChallengeButton.controlSize = .mini
        joinChallengeButton.toolTip = "Join a friend's invite code immediately"

        let challengeRow = JourneyStyle.stack([
            challengeCodeField, challengeRatedToggle, joinChallengeButton, createChallengeButton
        ], vertical: false, spacing: 4)

        refreshQuickPairingSelection()
        return [r1, r2, challengeRow]
    }

    func selectQuickPairingPreset(_ preset: ChessTimeControlPreset) {
        selectedOnlinePreset = preset
        if let poolIdx = ChessRatingPool.allCases.firstIndex(of: preset.pool) {
            onlinePoolControl.selectedSegment = poolIdx
        }
        rebuildOnlineTimeControlMenu()
        refreshQuickPairingSelection()
        renderOnlineRatingSummary()
        refreshOnlineUIState()
        let pool = preset.pool
        arenaClient.fetchLeaderboard(pool: pool, includeProvisional: true, limit: 25) { [weak self] res in
            guard let self, self.selectedOnlinePool == pool else { return }
            if case .success(let rows) = res {
                self.onlineLeaderboard = rows
                self.renderOnlineLeaderboard()
            }
        }
    }

    func refreshQuickPairingSelection() {
        for (preset, btn) in quickPresetButtons {
            btn.bezelColor = (preset == selectedOnlinePreset) ? MeowNocturnePalette.violetPrimary : nil
        }
    }

    func createFriendChallenge() {
        if let active = activeChallengeInvite {
            arenaClient.cancelChallenge(code: active.code) { [weak self] _ in
                guard let self else { return }
                self.activeChallengeInvite = nil
                self.createChallengeButton.title = "Invite"
                self.onlineStatusLabel.stringValue = "Friend challenge cancelled."
                if self.onlineQueueState?.state != "queued" && self.activeOnlineMatch?.isActive != true {
                    self.stopOnlineTimers()
                }
                self.refreshOnlineUIState()
            }
            return
        }
        let preset = selectedOnlinePreset
        let isRated = (challengeRatedToggle.state == .on)
        createChallengeButton.isEnabled = false
        arenaClient.createChallenge(preset: preset, rated: isRated) { [weak self] result in
            guard let self else { return }
            self.createChallengeButton.isEnabled = true
            switch result {
            case .success(let invite):
                // Mirror server I2 mutual exclusion: open challenge clears any queued ticket.
                self.onlineQueueState = nil
                self.activeChallengeInvite = invite
                self.challengeCodeField.stringValue = invite.code
                self.createChallengeButton.title = "Cancel"
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(invite.code, forType: .string)
                let modeTag = invite.rated ? "Rated" : "Casual"
                self.onlineStatusLabel.stringValue = "\(modeTag) invite \(invite.code) copied (\(invite.timeControlLabel)) — waiting for friend…"
                self.refreshOnlineUIState()
                self.ensureOnlineSyncTimerRunning()
            case .failure(let err):
                self.onlineStatusLabel.stringValue = err.localizedDescription
            }
        }
    }

    func joinFriendChallenge() {
        let code = challengeCodeField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        guard code.count >= 4 else {
            onlineStatusLabel.stringValue = "Enter a 6-character invite code to join a friend."
            return
        }
        joinChallengeButton.isEnabled = false
        arenaClient.acceptChallenge(code: code) { [weak self] result in
            guard let self else { return }
            self.joinChallengeButton.isEnabled = true
            switch result {
            case .success(let match):
                self.activeChallengeInvite = nil
                self.createChallengeButton.title = "Invite"
                self.challengeCodeField.stringValue = ""
                self.applyServerMatchSnapshot(match, animateLatest: false)
                MeowChessAudioEngine.shared.play(.companionReact)
            case .failure(let err):
                self.onlineStatusLabel.stringValue = err.localizedDescription
            }
        }
    }
}
