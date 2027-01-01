// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

private final class MockChessArenaClient: IChessArenaClient {
    var profileResult: Result<ChessPlayerArenaProfile, Error>?
    var leaderboardResult: Result<[ChessLeaderboardRow], Error> = .success([])
    var joinQueueResult: Result<ChessQueueState, Error>?
    var pollQueueResult: Result<ChessQueueState, Error>?
    var matchResult: Result<ChessOnlineMatch, Error>?
    var createChallengeResult: Result<ChessChallengeInvite, Error>?
    var acceptChallengeResult: Result<ChessOnlineMatch, Error>?

    var joinedPresets: [ChessTimeControlPreset] = []
    var submittedMoves: [(matchId: String, uci: String, expectedPly: Int?)] = []
    var resignedMatchIds: [String] = []
    var abortedMatchIds: [String] = []
    var drawResponses: [(matchId: String, accept: Bool)] = []
    var rematchMatchIds: [String] = []
    var createdChallenges: [ChessTimeControlPreset] = []
    var createdChallengeRatedFlags: [Bool] = []
    var acceptedChallengeCodes: [String] = []
    var cancelQueueCount: Int = 0
    var disposed: Bool = false

    func fetchLeaderboard(pool: ChessRatingPool, includeProvisional: Bool, limit: Int, completion: @escaping (Result<[ChessLeaderboardRow], Error>) -> Void) {
        completion(leaderboardResult)
    }

    func fetchMyProfile(completion: @escaping (Result<ChessPlayerArenaProfile, Error>) -> Void) {
        if let res = profileResult { completion(res) }
    }

    func joinQueue(preset: ChessTimeControlPreset, minRatingDelta: Int, maxRatingDelta: Int, completion: @escaping (Result<ChessQueueState, Error>) -> Void) {
        joinedPresets.append(preset)
        if let res = joinQueueResult { completion(res) }
    }

    func pollQueueStatus(completion: @escaping (Result<ChessQueueState, Error>) -> Void) {
        if let res = pollQueueResult { completion(res) }
    }

    func cancelQueue(completion: @escaping (Result<Bool, Error>) -> Void) {
        cancelQueueCount += 1
        completion(.success(true))
    }

    func fetchMatch(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        if let res = matchResult { completion(res) }
    }

    func submitMove(matchId: String, uci: String, claimDraw: Bool, expectedPly: Int?, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        submittedMoves.append((matchId, uci, expectedPly))
        if let res = matchResult { completion(res) }
    }

    func resign(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        resignedMatchIds.append(matchId)
        if let res = matchResult { completion(res) }
    }

    func abort(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        abortedMatchIds.append(matchId)
        if let res = matchResult { completion(res) }
    }

    func offerDraw(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        if let res = matchResult { completion(res) }
    }

    func respondDraw(matchId: String, accept: Bool, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        drawResponses.append((matchId, accept))
        if let res = matchResult { completion(res) }
    }

    func claimTimeout(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        if let res = matchResult { completion(res) }
    }

    func requestRematch(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        rematchMatchIds.append(matchId)
        if let res = matchResult { completion(res) }
    }

    func createChallenge(preset: ChessTimeControlPreset, rated: Bool, completion: @escaping (Result<ChessChallengeInvite, Error>) -> Void) {
        createdChallenges.append(preset)
        createdChallengeRatedFlags.append(rated)
        if let res = createChallengeResult { completion(res) }
    }

    func acceptChallenge(code: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        acceptedChallengeCodes.append(code)
        if let res = acceptChallengeResult { completion(res) }
    }

    func cancelChallenge(code: String, completion: @escaping (Result<Bool, Error>) -> Void) {
        completion(.success(true))
    }

    func openWebArena(pool: ChessRatingPool) {}

    func dispose() {
        disposed = true
    }
}

final class MeowChessArenaTests: XCTestCase {
    private func makeMatchDict(
        status: String = "active",
        turn: String = "white",
        moves: [[String: Any]] = [],
        drawOfferedBy: String? = nil,
        whiteDelta: Int? = nil,
        whiteRatingAfter: Int? = nil,
        termination: String? = nil
    ) -> [String: Any] {
        var d: [String: Any] = [
            "match_id": "cm_test_1",
            "pool": "blitz",
            "time_control_id": "blitz_3_2",
            "time_control_label": "3+2",
            "initial_ms": 180_000,
            "increment_ms": 2_000,
            "rated": true,
            "white_account_id": "acc_me",
            "black_account_id": "acc_opp",
            "white_name": "Kuroha",
            "black_name": "Sora",
            "white_rating_before": 1520,
            "black_rating_before": 1510,
            "white_provisional": false,
            "black_provisional": true,
            "white_stakes": ["win_delta": 16, "draw_delta": 0, "loss_delta": -16],
            "black_stakes": ["win_delta": 42, "draw_delta": 2, "loss_delta": -38],
            "status": status,
            "initial_fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "current_fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "turn": turn,
            "moves": moves,
            "effective_white_remaining_ms": 175_000,
            "effective_black_remaining_ms": 178_000,
            "can_abort": moves.count < 2 && status == "active",
            "can_claim_draw": false,
            "in_check": false
        ]
        if let drawOfferedBy { d["draw_offered_by"] = drawOfferedBy }
        if let whiteDelta { d["white_delta"] = whiteDelta }
        if let whiteRatingAfter { d["white_rating_after"] = whiteRatingAfter }
        if let termination { d["termination"] = termination }
        return d
    }

    func testClockFormattingLeagueTiersAndDeltaFormatting() {
        XCTAssertEqual(ChessArenaFormatting.formatClock(ms: 180_000), "3:00")
        XCTAssertEqual(ChessArenaFormatting.formatClock(ms: 61_200), "1:02")
        XCTAssertEqual(ChessArenaFormatting.formatClock(ms: 19_450), "0:19.4")
        XCTAssertEqual(ChessArenaFormatting.formatClock(ms: 850), "0:00.8")
        XCTAssertEqual(ChessArenaFormatting.formatClock(ms: -500), "0:00.0")

        XCTAssertEqual(ChessLeagueTier.from(rating: 950), .bronze)
        XCTAssertEqual(ChessLeagueTier.from(rating: 1550), .platinum)
        XCTAssertEqual(ChessLeagueTier.from(rating: 2350), .sovereign)

        XCTAssertEqual(ChessArenaFormatting.signedDelta(24), "+24")
        XCTAssertEqual(ChessArenaFormatting.signedDelta(-17), "-17")
        XCTAssertEqual(ChessArenaFormatting.signedDelta(0), "0")
    }

    func testOnlineMatchmakingFairPlayLockPremoveResignSafetyAndPostGameReview() {
        let store = MeowChessPersistenceStore(persist: false)
        let mock = MockChessArenaClient()
        let profile = ChessPlayerArenaProfile([
            "account_id": "acc_me",
            "display_name": "Kuroha",
            "overall_rating": 1520,
            "overall_league": "platinum",
            "total_games": 14,
            "total_wins": 9,
            "total_draws": 1,
            "total_losses": 4,
            "pools": [[
                "pool": "blitz",
                "rating": 1520,
                "rd": 68,
                "provisional": false,
                "league": "platinum",
                "peak_rating": 1560,
                "games": 14,
                "wins": 9,
                "draws": 1,
                "losses": 4,
                "streak": 3,
                "rank": 1
            ]]
        ])!
        mock.profileResult = .success(profile)
        mock.leaderboardResult = .success([
            ChessLeaderboardRow([
                "rank": 1, "account_id": "acc_me", "display_name": "Kuroha",
                "pool": "blitz", "rating": 1520, "provisional": false,
                "league": "platinum", "games": 14, "wins": 9, "draws": 1, "losses": 4, "streak": 3
            ])!
        ])
        mock.joinQueueResult = .success(ChessQueueState([
            "state": "queued",
            "wait_ms": 1500,
            "current_rating_window": 100,
            "pool_queued_players": 2
        ]))

        let view = MeowChessView(
            frame: NSRect(x: 0, y: 0, width: 1020, height: 700),
            store: store,
            arenaClient: mock,
            restoreSavedMatch: false
        )
        defer { view.dispose() }

        // 1. Switch to Online Ranked mode -> profile & leaderboard load cleanly
        view.switchMode(.onlineRanked)
        XCTAssertEqual(view.mode, .onlineRanked)
        XCTAssertFalse(view.onlineControls.isHidden)
        XCTAssertTrue(view.onlineLeaderboardText.string.contains("Kuroha"))

        // 2. Join matchmaking queue -> button flips to Cancel Search
        view.toggleOnlineMatchmaking()
        XCTAssertEqual(mock.joinedPresets, [.blitz3_2])
        XCTAssertEqual(view.findMatchButton.title, "Cancel Search")

        // 3. Server pairs a live Blitz 3+2 match after 1. e4 (Black to move)
        let activeAfterWhiteMove = ChessOnlineMatch(makeMatchDict(
            status: "active",
            turn: "black",
            moves: [
                ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000]
            ],
            drawOfferedBy: "black"
        ))!
        view.applyServerMatchSnapshot(activeAfterWhiteMove, animateLatest: false)

        // Fair-play enforcement: Eval Bar hidden, Hint/Undo/Redo disabled during active online game!
        XCTAssertTrue(view.evalBar.isHidden)
        XCTAssertFalse(view.hintButton.isEnabled)
        XCTAssertFalse(view.undoButton.isEnabled)
        XCTAssertFalse(view.redoButton.isEnabled)
        XCTAssertFalse(view.drawOfferBar.isHidden)

        // 4. Queue a premove (g1 -> f3) while waiting on Black's reply
        let g1 = ChessSquare(algebraic: "g1")!
        let f3 = ChessSquare(algebraic: "f3")!
        view.boardCanvas.setQueuedPremove(from: g1, to: f3)
        XCTAssertEqual(view.boardCanvas.queuedPremove?.from, g1)
        XCTAssertEqual(view.boardCanvas.queuedPremove?.to, f3)

        // When Black plays 1...e5, White's queued premove (g1f3) fires automatically!
        let afterBlackReply = ChessOnlineMatch(makeMatchDict(
            status: "active",
            turn: "white",
            moves: [
                ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000],
                ["ply": 2, "uci": "e7e5", "san": "e5", "played_by": "black", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000]
            ]
        ))!
        view.applyServerMatchSnapshot(afterBlackReply, animateLatest: false)
        XCTAssertNil(view.boardCanvas.queuedPremove)
        XCTAssertEqual(mock.submittedMoves.count, 1)
        XCTAssertEqual(mock.submittedMoves.first?.uci, "g1f3")

        // 5. Two-tap resign confirmation safety (first tap arms Confirm?, second tap resigns)
        XCTAssertFalse(view.resignConfirmPending)
        view.handleResignButtonTapped()
        XCTAssertTrue(view.resignConfirmPending)
        XCTAssertEqual(view.resignButton.title, "Confirm?")
        XCTAssertTrue(mock.resignedMatchIds.isEmpty)

        view.handleResignButtonTapped()
        XCTAssertFalse(view.resignConfirmPending)
        XCTAssertEqual(mock.resignedMatchIds, ["cm_test_1"])

        // 6. Match finishes -> Eval Bar unlocks for post-game review & ELO delta displays cleanly
        let finishedMatch = ChessOnlineMatch(makeMatchDict(
            status: "finished",
            turn: "white",
            moves: [
                ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000],
                ["ply": 2, "uci": "e7e5", "san": "e5", "played_by": "black", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000]
            ],
            whiteDelta: 16,
            whiteRatingAfter: 1536,
            termination: "checkmate"
        ))!
        view.applyServerMatchSnapshot(finishedMatch, animateLatest: false)
        XCTAssertFalse(view.evalBar.isHidden)
        XCTAssertFalse(view.gameOverBar.isHidden)
        XCTAssertTrue(view.gameOverLabel.stringValue.contains("+16"))

        // 7. Rematch button invokes server rematch handshake
        view.requestOnlineRematch()
        XCTAssertEqual(mock.rematchMatchIds, ["cm_test_1"])

        // 8. Dispose tears down timers and client cleanly
        view.dispose()
        XCTAssertTrue(mock.disposed)
        XCTAssertNil(view.onlineSyncTimer)
        XCTAssertNil(view.onlineClockTimer)
    }

    func testAuthoritativeViewerColorAutoFlipsWithoutProfileAndRejectsStalePollRollback() {
        let store = MeowChessPersistenceStore(persist: false)
        let mock = MockChessArenaClient()
        let view = MeowChessView(
            frame: NSRect(x: 0, y: 0, width: 1020, height: 700),
            store: store,
            arenaClient: mock,
            restoreSavedMatch: false
        )
        defer { view.dispose() }
        view.switchMode(.onlineRanked)

        // Server explicitly stamps viewer_color = "black" even though onlineProfile hasn't loaded yet!
        var dict = makeMatchDict(
            status: "active",
            turn: "black",
            moves: [
                ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000],
                ["ply": 2, "uci": "c7c5", "san": "c5", "played_by": "black", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000]
            ]
        )
        dict["viewer_color"] = "black"
        let ply2Match = ChessOnlineMatch(dict)!
        view.applyServerMatchSnapshot(ply2Match, animateLatest: false)
        XCTAssertEqual(view.playerColor, .black)
        XCTAssertTrue(view.boardCanvas.boardFlipped)
        XCTAssertEqual(view.game.history.count, 2)

        // A stale in-flight poll response with only 1 ply MUST be ignored (no rollback!)
        var staleDict = makeMatchDict(
            status: "active",
            turn: "black",
            moves: [
                ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000]
            ]
        )
        staleDict["viewer_color"] = "black"
        view.applyServerMatchSnapshot(ChessOnlineMatch(staleDict)!, animateLatest: false)
        XCTAssertEqual(view.game.history.count, 2)
    }

    func testQuickPairingGridFriendChallengesExpectedPlyAndBoardArrows() {
        let store = MeowChessPersistenceStore(persist: false)
        let mock = MockChessArenaClient()
        mock.createChallengeResult = .success(ChessChallengeInvite([
            "code": "K7M9P2",
            "creator_name": "Kuroha",
            "pool": "bullet",
            "time_control_id": "bullet_1_0",
            "time_control_label": "1+0",
            "rated": true,
            "expires_at_ms": 9_999_999_999
        ])!)
        mock.acceptChallengeResult = .success(ChessOnlineMatch(makeMatchDict(status: "active", turn: "white"))!)

        let view = MeowChessView(
            frame: NSRect(x: 0, y: 0, width: 1020, height: 700),
            store: store,
            arenaClient: mock,
            restoreSavedMatch: false
        )
        defer { view.dispose() }
        view.switchMode(.onlineRanked)

        // 1. Lichess-style Quick-Pairing tile syncs pool, preset, and CTA button
        view.selectQuickPairingPreset(.bullet1_0)
        XCTAssertEqual(view.selectedOnlinePool, .bullet)
        XCTAssertEqual(view.selectedOnlinePreset, .bullet1_0)
        XCTAssertTrue(view.findMatchButton.title.contains("1+0"))

        // 2. Friend challenge invite creation & join
        view.createFriendChallenge()
        XCTAssertEqual(mock.createdChallenges, [.bullet1_0])
        XCTAssertEqual(view.challengeCodeField.stringValue, "K7M9P2")
        XCTAssertEqual(view.createChallengeButton.title, "Cancel")

        view.challengeCodeField.stringValue = "k7m9p2"
        view.joinFriendChallenge()
        XCTAssertEqual(mock.acceptedChallengeCodes, ["K7M9P2"])
        XCTAssertEqual(view.activeOnlineMatch?.matchId, "cm_test_1")

        // 3. Submitting a move passes expectedPly == current move count
        view.submitOnlineMove(ChessMove(from: ChessSquare(algebraic: "e2")!, to: ChessSquare(algebraic: "e4")!))
        XCTAssertEqual(mock.submittedMoves.count, 1)
        XCTAssertEqual(mock.submittedMoves.first?.expectedPly, 0)

        // 4. Right-click tactical arrows toggle and clear cleanly
        let e2 = ChessSquare(algebraic: "e2")!
        let e4 = ChessSquare(algebraic: "e4")!
        view.boardCanvas.toggleAnnotatedArrow(from: e2, to: e4)
        XCTAssertEqual(view.boardCanvas.annotatedArrows.count, 1)
        view.boardCanvas.toggleAnnotatedArrow(from: e2, to: e4)
        XCTAssertTrue(view.boardCanvas.annotatedArrows.isEmpty)
        view.boardCanvas.toggleAnnotatedArrow(from: e2, to: e4)
        view.boardCanvas.clearBoardAnnotations()
        XCTAssertTrue(view.boardCanvas.annotatedArrows.isEmpty)
    }

    func testClickableMoveHistoryPlyJumpingAndActiveChallengeProfileRecovery() {
        let store = MeowChessPersistenceStore(persist: false)
        let mock = MockChessArenaClient()
        mock.profileResult = .success(ChessPlayerArenaProfile([
            "account_id": "acc_me",
            "display_name": "Kuroha",
            "overall_rating": 1520,
            "overall_league": "platinum",
            "total_games": 5,
            "total_wins": 3,
            "total_draws": 1,
            "total_losses": 1,
            "pools": [],
            "active_challenge": [
                "code": "Z9X8C7",
                "creator_name": "Kuroha",
                "pool": "blitz",
                "time_control_id": "blitz_3_2",
                "time_control_label": "3+2",
                "rated": true,
                "expires_at_ms": 9_999_999_999
            ]
        ])!)

        let view = MeowChessView(
            frame: NSRect(x: 0, y: 0, width: 1020, height: 700),
            store: store,
            arenaClient: mock,
            restoreSavedMatch: false
        )
        defer { view.dispose() }

        // 1. Active challenge recovers cleanly on switching to Online mode
        view.switchMode(.onlineRanked)
        XCTAssertEqual(view.activeChallengeInvite?.code, "Z9X8C7")
        XCTAssertEqual(view.challengeCodeField.stringValue, "Z9X8C7")
        XCTAssertEqual(view.createChallengeButton.title, "Cancel")

        // 2. Clickable SAN move history jumps to ply 1 and returns to live on final ply
        view.switchMode(.localTwoPlayer)
        XCTAssertTrue(view.game.makeUCIMove("e2e4"))
        XCTAssertTrue(view.game.makeUCIMove("e7e5"))
        view.refreshBoardUI(commentary: nil)

        XCTAssertTrue(view.handleMoveHistoryLink("meowchess://ply/1"))
        XCTAssertEqual(view.reviewPlyIndex, 1)
        XCTAssertTrue(view.handleMoveHistoryLink("meowchess://ply/2"))
        XCTAssertNil(view.reviewPlyIndex)

        // 3. Outgoing draw offer disables Draw button ("Draw Sent") and online PGN includes ELO/TimeControl headers
        view.switchMode(.onlineRanked)
        var sentDrawDict = makeMatchDict(
            status: "active",
            turn: "black",
            moves: [
                ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000]
            ],
            drawOfferedBy: "white"
        )
        sentDrawDict["viewer_color"] = "white"
        view.applyServerMatchSnapshot(ChessOnlineMatch(sentDrawDict)!, animateLatest: false)
        XCTAssertEqual(view.drawButton.title, "Draw Sent")
        XCTAssertFalse(view.drawButton.isEnabled)

        let pgn = view.exportPGN()
        XCTAssertTrue(pgn.contains("[WhiteElo \"1520\"]"))
        XCTAssertTrue(pgn.contains("[BlackElo \"1510\"]"))
        XCTAssertTrue(pgn.contains("[TimeControl \"180+2\"]"))
    }

    func testAdaptiveSyncCadencePromotionAutoDismissHalfRttAndRecentFormStrip() {
        let store = MeowChessPersistenceStore(persist: false)
        let mock = MockChessArenaClient()
        mock.profileResult = .success(ChessPlayerArenaProfile([
            "account_id": "acc_me",
            "display_name": "Kuroha",
            "overall_rating": 1545,
            "overall_league": "platinum",
            "total_games": 4,
            "total_wins": 2,
            "total_draws": 1,
            "total_losses": 1,
            "pools": [[
                "pool": "blitz",
                "rating": 1545,
                "rd": 110,
                "provisional": false,
                "league": "platinum",
                "peak_rating": 1560,
                "games": 4,
                "wins": 2,
                "draws": 1,
                "losses": 1,
                "streak": 2,
                "rank": 2
            ]],
            "recent_history": [
                ["history_id": "h1", "pool": "blitz", "opponent_name": "Sora", "rating_before": 1525, "rating_after": 1545, "delta": 20, "outcome": "white_win"],
                ["history_id": "h2", "pool": "blitz", "opponent_name": "Mikan", "rating_before": 1510, "rating_after": 1525, "delta": 15, "outcome": "black_win"],
                ["history_id": "h3", "pool": "blitz", "opponent_name": "Haku", "rating_before": 1510, "rating_after": 1510, "delta": 0, "outcome": "draw"],
                ["history_id": "h4", "pool": "blitz", "opponent_name": "Yoru", "rating_before": 1523, "rating_after": 1510, "delta": -13, "outcome": "black_win"]
            ]
        ])!)

        let view = MeowChessView(
            frame: NSRect(x: 0, y: 0, width: 1020, height: 700),
            store: store,
            arenaClient: mock,
            restoreSavedMatch: false
        )
        defer { view.dispose() }

        // 1. Recent Form Strip renders W·W·D·L (+22) in Blitz rating summary
        view.switchMode(.onlineRanked)
        XCTAssertTrue(view.onlineRatingSummaryLabel.stringValue.contains("Form W·W·D·L (+22)"))

        // 2. Adaptive sync cadence: 0.35s in Blitz while waiting on opponent's move, 1.0s on our own turn
        let playedMoves: [[String: Any]] = [
            ["ply": 1, "uci": "e2e4", "san": "e4", "played_by": "white", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000],
            ["ply": 2, "uci": "e7e5", "san": "e5", "played_by": "black", "white_remaining_ms": 180_000, "black_remaining_ms": 180_000],
            ["ply": 3, "uci": "g1f3", "san": "Nf3", "played_by": "white", "white_remaining_ms": 179_000, "black_remaining_ms": 180_000]
        ]
        var oppTurnDict = makeMatchDict(
            status: "active",
            turn: "black",
            moves: playedMoves
        )
        oppTurnDict["viewer_color"] = "white"
        let oppTurnMatch = ChessOnlineMatch(oppTurnDict)!
        view.applyServerMatchSnapshot(oppTurnMatch, animateLatest: false, halfRttSeconds: 0.2)
        XCTAssertEqual(view.desiredOnlineSyncInterval(), 0.35, accuracy: 0.001)
        // Half-RTT compensation shifted clock baseline back by ~200ms
        let remBlack = view.liveOnlineRemainingMs(for: .black, match: oppTurnMatch)
        XCTAssertLessThanOrEqual(remBlack, 177_900)

        // 3. Promotion picker auto-dismisses when a server snapshot finishes the match
        view.pendingPromotion = (from: ChessSquare(algebraic: "e7")!, to: ChessSquare(algebraic: "e8")!)
        view.promotionBar.isHidden = false
        var finishedDict = makeMatchDict(status: "finished", turn: "black", moves: playedMoves, termination: "resignation")
        finishedDict["viewer_color"] = "white"
        view.applyServerMatchSnapshot(ChessOnlineMatch(finishedDict)!, animateLatest: false)
        XCTAssertNil(view.pendingPromotion)
        XCTAssertTrue(view.promotionBar.isHidden)
        XCTAssertEqual(view.desiredOnlineSyncInterval(), 0, accuracy: 0.001)
    }

    func testCasualVsRatedFriendChallengeToggleAndClientMutualExclusionCleanup() {
        let store = MeowChessPersistenceStore(persist: false)
        let mock = MockChessArenaClient()
        mock.createChallengeResult = .success(ChessChallengeInvite([
            "code": "CAS123",
            "creator_name": "Kuroha",
            "pool": "blitz",
            "time_control_id": "blitz_3_2",
            "time_control_label": "3+2",
            "rated": false,
            "expires_at_ms": 9_999_999_999
        ])!)
        mock.joinQueueResult = .success(ChessQueueState([
            "state": "queued",
            "wait_ms": 0,
            "current_rating_window": 100,
            "pool_queued_players": 1
        ]))

        let view = MeowChessView(
            frame: NSRect(x: 0, y: 0, width: 1020, height: 700),
            store: store,
            arenaClient: mock,
            restoreSavedMatch: false
        )
        defer { view.dispose() }
        view.switchMode(.onlineRanked)

        // 1. Toggle Rated OFF -> creates a Casual friend challenge and starts sync timer
        view.challengeRatedToggle.state = .off
        view.createFriendChallenge()
        XCTAssertEqual(mock.createdChallengeRatedFlags, [false])
        XCTAssertEqual(view.activeChallengeInvite?.code, "CAS123")
        XCTAssertEqual(view.createChallengeButton.title, "Cancel")
        XCTAssertTrue(view.onlineStatusLabel.stringValue.contains("Casual invite CAS123"))
        XCTAssertNotNil(view.onlineSyncTimer)

        // 2. Joining public queue mirrors server I2: clears active challenge and resets button to "Invite"
        view.toggleOnlineMatchmaking()
        XCTAssertNil(view.activeChallengeInvite)
        XCTAssertEqual(view.createChallengeButton.title, "Invite")
        XCTAssertEqual(view.onlineQueueState?.state, "queued")

        // 3. Creating a new challenge while queued clears local queue state, and cancelling stops idle timers
        view.createFriendChallenge()
        XCTAssertNil(view.onlineQueueState)
        XCTAssertEqual(view.activeChallengeInvite?.code, "CAS123")

        view.createFriendChallenge() // cancel
        XCTAssertNil(view.activeChallengeInvite)
        XCTAssertEqual(view.createChallengeButton.title, "Invite")
        XCTAssertNil(view.onlineSyncTimer)
    }

    func testSwiftEngineFideArticle922PhantomEnPassantRepetitionParity() {
        // 1. Offline mode: phantom EP target e3 after 1. e4 does NOT prevent 3-fold detection
        var offline = MeowChessState()
        XCTAssertTrue(offline.makeUCIMove("e2e4"))
        for _ in 0..<2 {
            XCTAssertTrue(offline.makeUCIMove("g8f6"))
            XCTAssertTrue(offline.makeUCIMove("g1f3"))
            XCTAssertTrue(offline.makeUCIMove("f6g8"))
            XCTAssertTrue(offline.makeUCIMove("f3g1"))
        }
        XCTAssertEqual(offline.repetitionCount, 3)
        XCTAssertEqual(offline.status, .drawThreefoldRepetition)

        // 2. Online mode: 3-fold is claimable (canClaimDraw == true) and game continues seamlessly if unclaimed!
        var online = MeowChessState()
        online.autoTerminateClaimableDraws = false
        XCTAssertTrue(online.makeUCIMove("e2e4"))
        for _ in 0..<2 {
            XCTAssertTrue(online.makeUCIMove("g8f6"))
            XCTAssertTrue(online.makeUCIMove("g1f3"))
            XCTAssertTrue(online.makeUCIMove("f6g8"))
            XCTAssertTrue(online.makeUCIMove("f3g1"))
        }
        XCTAssertEqual(online.repetitionCount, 3)
        XCTAssertTrue(online.canClaimDraw)
        XCTAssertFalse(online.status.isGameOver)
        XCTAssertTrue(online.makeUCIMove("e7e5"), "unclaimed 3-fold repetition must not freeze an online match")
    }
}
