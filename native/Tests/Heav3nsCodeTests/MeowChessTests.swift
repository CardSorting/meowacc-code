// [LAYER: PLUMBING]
import Foundation
import XCTest
@testable import Heav3nsCode

final class MeowChessTests: XCTestCase {
    private func sq(_ alg: String) -> ChessSquare {
        guard let parsed = ChessSquare(algebraic: alg) else {
            fatalError("Invalid test square \(alg)")
        }
        return parsed
    }

    private func emptyBoard() -> [ChessPiece?] {
        Array(repeating: nil, count: 64)
    }

    func testInitialPositionHasExactTwentyLegalMovesAndSAN() {
        var game = MeowChessState()
        XCTAssertEqual(game.turn, .white)
        XCTAssertEqual(game.status, .playing)
        XCTAssertEqual(game.allLegalMoves().count, 20)

        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e2"), to: sq("e4"))))
        XCTAssertEqual(game.history.last?.san, "e4")
        XCTAssertEqual(game.enPassantTarget, sq("e3"))
        XCTAssertEqual(game.turn, .black)

        XCTAssertTrue(game.makeMove(ChessMove(from: sq("g8"), to: sq("f6"))))
        XCTAssertEqual(game.history.last?.san, "Nf6")
        XCTAssertNil(game.enPassantTarget)
    }

    func testFoolsMateAndScholarsMateCheckmateDetection() {
        // Fool's Mate: 1. f3 e5 2. g4 Qh4#
        var fools = MeowChessState()
        XCTAssertTrue(fools.makeMove(ChessMove(from: sq("f2"), to: sq("f3"))))
        XCTAssertTrue(fools.makeMove(ChessMove(from: sq("e7"), to: sq("e5"))))
        XCTAssertTrue(fools.makeMove(ChessMove(from: sq("g2"), to: sq("g4"))))
        XCTAssertTrue(fools.makeMove(ChessMove(from: sq("d8"), to: sq("h4"))))
        XCTAssertEqual(fools.status, .checkmate(winner: .black))
        XCTAssertEqual(fools.history.last?.san, "Qh4#")
        XCTAssertTrue(fools.allLegalMoves().isEmpty)

        // Scholar's Mate: 1. e4 e5 2. Bc4 Nc6 3. Qh5 Nf6 4. Qxf7#
        var scholars = MeowChessState()
        let moves = [("e2","e4"),("e7","e5"),("f1","c4"),("b8","c6"),("d1","h5"),("g8","f6"),("h5","f7")]
        for (a, b) in moves {
            XCTAssertTrue(scholars.makeMove(ChessMove(from: sq(a), to: sq(b))))
        }
        XCTAssertEqual(scholars.status, .checkmate(winner: .white))
        XCTAssertEqual(scholars.history.last?.san, "Qxf7#")
    }

    func testStalemateDetection() {
        var b = emptyBoard()
        b[sq("h8").index] = ChessPiece(color: .black, kind: .king)
        b[sq("f7").index] = ChessPiece(color: .white, kind: .king)
        b[sq("g6").index] = ChessPiece(color: .white, kind: .queen)
        let state = MeowChessState(customBoard: b, turn: .black)
        XCTAssertEqual(state.status, .stalemate)
        XCTAssertTrue(state.status.isGameOver)
    }

    func testPinnedPieceCannotExposeOwnKing() {
        var b = emptyBoard()
        b[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        b[sq("e2").index] = ChessPiece(color: .white, kind: .rook)
        b[sq("e8").index] = ChessPiece(color: .black, kind: .rook)
        b[sq("a8").index] = ChessPiece(color: .black, kind: .king)
        let state = MeowChessState(customBoard: b, turn: .white)
        let rookMoves = state.legalMoves(from: sq("e2"))
        // Pinned along the e-file: can only move vertically along file e, never sideways
        XCTAssertTrue(rookMoves.allSatisfy { $0.to.col == sq("e2").col })
        XCTAssertTrue(rookMoves.contains { $0.to == sq("e8") })
        XCTAssertFalse(rookMoves.contains { $0.to == sq("d2") })
    }

    func testCastlingKingsideQueensideAndAttackRestrictions() {
        var b = emptyBoard()
        b[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        b[sq("h1").index] = ChessPiece(color: .white, kind: .rook)
        b[sq("a1").index] = ChessPiece(color: .white, kind: .rook)
        b[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        let rights = ChessCastlingRights(whiteKingside: true, whiteQueenside: true, blackKingside: false, blackQueenside: false)

        // Both castling sides legal when clear and safe
        var clear = MeowChessState(customBoard: b, turn: .white, castling: rights)
        let kingMoves = clear.legalMoves(from: sq("e1"))
        XCTAssertTrue(kingMoves.contains { $0.to == sq("g1") && $0.isCastleKingside })
        XCTAssertTrue(kingMoves.contains { $0.to == sq("c1") && $0.isCastleQueenside })

        // Execute kingside castle and verify rook moved to f1 + SAN O-O
        XCTAssertTrue(clear.makeMove(ChessMove(from: sq("e1"), to: sq("g1"))))
        XCTAssertEqual(clear[sq("g1")], ChessPiece(color: .white, kind: .king))
        XCTAssertEqual(clear[sq("f1")], ChessPiece(color: .white, kind: .rook))
        XCTAssertNil(clear[sq("h1")])
        XCTAssertEqual(clear.history.last?.san, "O-O")

        // Attack on transit square f1 blocks kingside castling while queenside stays legal
        var blocked = b
        blocked[sq("f8").index] = ChessPiece(color: .black, kind: .rook)
        let stateBlocked = MeowChessState(customBoard: blocked, turn: .white, castling: rights)
        let blockedMoves = stateBlocked.legalMoves(from: sq("e1"))
        XCTAssertFalse(blockedMoves.contains { $0.isCastleKingside })
        XCTAssertTrue(blockedMoves.contains { $0.isCastleQueenside })
    }

    func testEnPassantCaptureAndHorizontalPinEdgeCase() {
        // Legal en passant: 1. e4 a6 2. e5 d5 3. exd6
        var game = MeowChessState()
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e2"), to: sq("e4"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("a7"), to: sq("a6"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e4"), to: sq("e5"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("d7"), to: sq("d5"))))
        XCTAssertEqual(game.enPassantTarget, sq("d6"))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e5"), to: sq("d6"))))
        XCTAssertEqual(game[sq("d6")], ChessPiece(color: .white, kind: .pawn))
        XCTAssertNil(game[sq("d5")])
        XCTAssertEqual(game.history.last?.san, "exd6")

        // En passant horizontal pin: White King a5, White Pawn d5, Black Pawn e5, Black Rook h5 -> dxe6 is ILLEGAL!
        var pinBoard = emptyBoard()
        pinBoard[sq("a5").index] = ChessPiece(color: .white, kind: .king)
        pinBoard[sq("d5").index] = ChessPiece(color: .white, kind: .pawn)
        pinBoard[sq("e5").index] = ChessPiece(color: .black, kind: .pawn)
        pinBoard[sq("h5").index] = ChessPiece(color: .black, kind: .rook)
        pinBoard[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        let pinState = MeowChessState(customBoard: pinBoard, turn: .white, enPassantTarget: sq("e6"))
        XCTAssertFalse(pinState.legalMoves(from: sq("d5")).contains { $0.to == sq("e6") })
    }

    func testPawnPromotionAndUnderpromotionWithSAN() {
        var b = emptyBoard()
        b[sq("a7").index] = ChessPiece(color: .white, kind: .pawn)
        b[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        b[sq("h8").index] = ChessPiece(color: .black, kind: .king)
        var state = MeowChessState(customBoard: b, turn: .white)
        let promoMoves = state.legalMoves(from: sq("a7"))
        XCTAssertEqual(promoMoves.count, 4)

        XCTAssertTrue(state.makeMove(ChessMove(from: sq("a7"), to: sq("a8"), promotion: .queen)))
        XCTAssertEqual(state[sq("a8")], ChessPiece(color: .white, kind: .queen))
        XCTAssertEqual(state.history.last?.san, "a8=Q+")
    }

    func testDrawsInsufficientMaterialFiftyMoveAndThreefoldRepetition() {
        // Insufficient material: K + B vs K
        var insuff = emptyBoard()
        insuff[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        insuff[sq("c1").index] = ChessPiece(color: .white, kind: .bishop)
        insuff[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        XCTAssertEqual(MeowChessState(customBoard: insuff).status, .drawInsufficientMaterial)

        // 50-move rule (halfmoveClock >= 100)
        var fifty = emptyBoard()
        fifty[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        fifty[sq("a1").index] = ChessPiece(color: .white, kind: .rook)
        fifty[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        XCTAssertEqual(MeowChessState(customBoard: fifty, halfmoveClock: 100).status, .drawFiftyMoveRule)

        // Threefold repetition via knight shuffle
        var rep = MeowChessState()
        for _ in 0..<2 {
            XCTAssertTrue(rep.makeMove(ChessMove(from: sq("g1"), to: sq("f3"))))
            XCTAssertTrue(rep.makeMove(ChessMove(from: sq("g8"), to: sq("f6"))))
            XCTAssertTrue(rep.makeMove(ChessMove(from: sq("f3"), to: sq("g1"))))
            XCTAssertTrue(rep.makeMove(ChessMove(from: sq("f6"), to: sq("g8"))))
        }
        XCTAssertEqual(rep.status, .drawThreefoldRepetition)
    }

    func testUndoRestoresFullBoardCastlingEnPassantAndCaptures() {
        var game = MeowChessState()
        let initialBoard = game.board
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e2"), to: sq("e4"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("d7"), to: sq("d5"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e4"), to: sq("d5"))))
        XCTAssertEqual(game.capturedByWhite.count, 1)

        XCTAssertTrue(game.undoLastMove())
        XCTAssertTrue(game.capturedByWhite.isEmpty)
        XCTAssertEqual(game.enPassantTarget, sq("d6"))

        XCTAssertTrue(game.undoLastMove())
        XCTAssertTrue(game.undoLastMove())
        XCTAssertEqual(game.board, initialBoard)
        XCTAssertEqual(game.turn, .white)
        XCTAssertFalse(game.canUndo)
    }

    func testChessAIFindsMateInOneCapturesHangingQueenAndHonorsCancellation() {
        // Back-rank mate in 1 for Black: Ra1#
        var mateBoard = emptyBoard()
        mateBoard[sq("g1").index] = ChessPiece(color: .white, kind: .king)
        mateBoard[sq("f2").index] = ChessPiece(color: .white, kind: .pawn)
        mateBoard[sq("g2").index] = ChessPiece(color: .white, kind: .pawn)
        mateBoard[sq("h2").index] = ChessPiece(color: .white, kind: .pawn)
        mateBoard[sq("a8").index] = ChessPiece(color: .black, kind: .rook)
        mateBoard[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        let mateState = MeowChessState(customBoard: mateBoard, turn: .black)

        let mateMove = MeowChessAI.chooseMove(for: mateState, difficulty: .club)
        XCTAssertEqual(mateMove?.from, sq("a8"))
        XCTAssertEqual(mateMove?.to, sq("a1"))

        // Hanging White Queen on d5 capturable by Black Pawn on e6
        var capBoard = emptyBoard()
        capBoard[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        capBoard[sq("d5").index] = ChessPiece(color: .white, kind: .queen)
        capBoard[sq("e6").index] = ChessPiece(color: .black, kind: .pawn)
        capBoard[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        let capState = MeowChessState(customBoard: capBoard, turn: .black)

        let capMove = MeowChessAI.chooseMove(for: capState, difficulty: .master)
        XCTAssertEqual(capMove?.from, sq("e6"))
        XCTAssertEqual(capMove?.to, sq("d5"))

        // Cooperative cancellation immediately aborts search
        let cancelled = MeowChessAI.chooseMove(for: MeowChessState(), difficulty: .master) { true }
        XCTAssertNil(cancelled)
    }

    func testMeowChessViewSideSwitchPGNExportAndDispose() {
        let store = MeowChessPersistenceStore(persist: false)
        defer { store.dispose() }
        let view = MeowChessView(frame: NSRect(x: 0, y: 0, width: 880, height: 660), store: store, restoreSavedMatch: false)
        defer { view.dispose() }

        XCTAssertTrue(view.exportPGN().hasSuffix("*"))
        view.commitPlayerMove(ChessMove(from: sq("e2"), to: sq("e4")))
        XCTAssertTrue(view.exportPGN().contains("1. e4"))

        // Switching to Black flips board and resets match cleanly
        view.startNewGame(asSide: .black)
        XCTAssertEqual(view.playerColor, .black)
        XCTAssertTrue(view.boardCanvas.boardFlipped)

        // Resign ends game cleanly without crash
        view.resignGame()
        XCTAssertEqual(view.game.status, .resigned(winner: .white))
    }

    func testFIDEPerftStartposKiwipeteAndEnPassantPin() throws {
        // 1. Standard starting position: depth 1 = 20, depth 2 = 400, depth 3 = 8,902
        let start = MeowChessState()
        XCTAssertEqual(start.perft(depth: 1), 20)
        XCTAssertEqual(start.perft(depth: 2), 400)
        XCTAssertEqual(start.perft(depth: 3), 8_902)

        // 2. Kiwipete stress position (castling, captures, promotions, pins): depth 1 = 48, depth 2 = 2,039
        let kiwipete = try XCTUnwrap(MeowChessState(fen: "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1"))
        XCTAssertEqual(kiwipete.perft(depth: 1), 48)
        XCTAssertEqual(kiwipete.perft(depth: 2), 2_039)

        // 3. Position 3 (En Passant horizontal pin + endgame checks): depth 1 = 14, depth 2 = 191, depth 3 = 2,812
        let pos3 = try XCTUnwrap(MeowChessState(fen: "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1"))
        XCTAssertEqual(pos3.perft(depth: 1), 14)
        XCTAssertEqual(pos3.perft(depth: 2), 191)
        XCTAssertEqual(pos3.perft(depth: 3), 2_812)
    }

    func testFENAndPGNRoundTripAndInvalidRejection() throws {
        let fen = "rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2"
        let parsed = try XCTUnwrap(MeowChessState(fen: fen))
        XCTAssertEqual(parsed.toFEN(), fen)
        XCTAssertEqual(parsed.turn, .black)
        XCTAssertEqual(parsed.halfmoveClock, 1)
        XCTAssertEqual(parsed.fullmoveNumber, 2)

        // Reject malformed FENs (missing king, wrong rank count, invalid chars)
        XCTAssertNil(MeowChessState(fen: "8/8/8/8/8/8/8/8 w - - 0 1"))
        XCTAssertNil(MeowChessState(fen: "rnbqkbnr/pppppppp w KQkq - 0 1"))
        XCTAssertNil(MeowChessState(fen: "not a fen"))

        // PGN with headers, comments, NAGs, and variations
        let pgn = """
        [Event "Meow/ACC Test"]
        [White "Alice"]
        [Black "Kuroha"]

        1. e4 {King's pawn!} e5 (1... c5 2. Nf3) 2. Nf3 Nc6 3. Bb5 $1 a6 *
        """
        let fromPGN = try XCTUnwrap(MeowChessState.fromPGN(pgn))
        XCTAssertEqual(fromPGN.history.count, 6)
        XCTAssertEqual(fromPGN.history.last?.san, "a6")
        let exported = fromPGN.toPGN(white: "Alice", black: "Kuroha")
        let reparsed = try XCTUnwrap(MeowChessState.fromPGN(exported))
        XCTAssertEqual(reparsed.toFEN(), fromPGN.toFEN())
    }

    func testRedoHistoryReplaySeventyFiveMoveAndDrawClaim() {
        var game = MeowChessState()
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e2"), to: sq("e4"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e7"), to: sq("e5"))))
        let fenAfter2 = game.toFEN()

        XCTAssertTrue(game.undoLastMove())
        XCTAssertTrue(game.canRedo)
        XCTAssertTrue(game.redoLastMove())
        XCTAssertEqual(game.toFEN(), fenAfter2)
        XCTAssertFalse(game.canRedo)

        // Historical ply reconstruction matches exact intermediate board
        let atPly1 = game.state(atPly: 1)
        XCTAssertEqual(atPly1.history.count, 1)
        XCTAssertEqual(atPly1.turn, .black)

        // 75-move mandatory draw rule
        var seventyFive = emptyBoard()
        seventyFive[sq("e1").index] = ChessPiece(color: .white, kind: .king)
        seventyFive[sq("a1").index] = ChessPiece(color: .white, kind: .rook)
        seventyFive[sq("e8").index] = ChessPiece(color: .black, kind: .king)
        XCTAssertEqual(MeowChessState(customBoard: seventyFive, halfmoveClock: 150).status, .drawSeventyFiveMoveRule)

        // Explicit draw claim ends game cleanly
        XCTAssertTrue(game.claimDraw())
        XCTAssertEqual(game.status, .drawByAgreement)
    }

    func testOpeningBookDeterministicCoachAndAllPuzzlesVerified() throws {
        // 1. Opening book recognizes Ruy Lopez Morphy Defense
        let ruy = try XCTUnwrap(MeowChessState.fromPGN("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *"))
        let opening = try XCTUnwrap(MeowChessOpeningBook.recognize(history: ruy.history))
        XCTAssertEqual(opening.eco, "C70")
        XCTAssertTrue(opening.name.contains("Ruy Lopez"))

        // 2. All 6 calibrated Nekomimi personas have distinct ascending ratings
        let ratings = CompanionID.allCases.map { MeowChessPersona.forCompanion($0).estimatedRating }
        XCTAssertEqual(Set(ratings).count, 6)

        // 3. Deterministic coach detects a hanging-queen blunder accurately
        let before = try XCTUnwrap(MeowChessState(fen: "4k3/8/4p3/8/8/8/3Q4/4K3 w - - 0 1"))
        var after = before
        let blunderMove = ChessMove(from: sq("d2"), to: sq("d5")) // drops queen to e6xd5!
        XCTAssertTrue(after.makeMove(blunderMove))
        let beforeAnalysis = try XCTUnwrap(MeowChessAI.analyze(state: before, depth: 2))
        let afterAnalysis = try XCTUnwrap(MeowChessAI.analyze(state: after, depth: 2))
        let assessment = MeowChessCoach.assessMove(
            before: before, played: blunderMove, playedSAN: "Qd5", plyIndex: 0,
            beforeAnalysis: beforeAnalysis, afterAnalysis: afterAnalysis, companionName: "Kuroha"
        )
        XCTAssertEqual(assessment.quality, .blunder)
        XCTAssertGreaterThan(assessment.centipawnLoss, 500)

        let summary = MeowChessCoach.summarizeGame(assessments: [assessment], playerColor: .white)
        XCTAssertEqual(summary.blunderCount, 1)
        XCTAssertEqual(summary.keyMistakePly, 0)

        // 4. Every single puzzle in MeowChessPuzzleCatalog is strictly legal from start to finish
        XCTAssertGreaterThanOrEqual(MeowChessPuzzleCatalog.all.count, 10)
        XCTAssertEqual(MeowChessPuzzleCatalog.verified.count, MeowChessPuzzleCatalog.all.count)
    }

    func testDurablePersistenceMatchRecoveryCorruptFallbackAndAchievements() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-chess-persist-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appendingPathComponent("chess.json")

        let store = MeowChessPersistenceStore(storageURL: file, persist: true)
        defer { store.dispose() }
        var game = MeowChessState()
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("e2"), to: sq("e4"))))
        XCTAssertTrue(game.makeMove(ChessMove(from: sq("c7"), to: sq("c5"))))
        store.saveActiveMatch(mode: .vsCompanion, state: game, playerColor: .white, opponent: .haku)
        XCTAssertTrue(store.unlockAchievement(.castledFortress))

        // Reload in a brand-new store instance and recover exact match
        let reloaded = MeowChessPersistenceStore(storageURL: file, persist: true)
        defer { reloaded.dispose() }
        let restored = try XCTUnwrap(reloaded.restoreActiveMatch())
        XCTAssertEqual(restored.match.opponentCompanionID, .haku)
        XCTAssertEqual(restored.state.toFEN(), game.toFEN())
        XCTAssertTrue(reloaded.profile.unlockedAchievements.contains(ChessAchievementID.castledFortress.rawValue))

        // Corrupt JSON recovers gracefully without crashing
        try Data("{corrupted-chess!!!".utf8).write(to: file)
        let recovered = MeowChessPersistenceStore(storageURL: file, persist: true)
        defer { recovered.dispose() }
        XCTAssertNil(recovered.restoreActiveMatch())
        XCTAssertNotNil(recovered.lastPersistenceError)
    }

    func testProductModesPuzzlesLocal2PHistoryScrubbingEvalBarAndStandaloneWindow() throws {
        let store = MeowChessPersistenceStore(persist: false)
        defer { store.dispose() }
        let view = MeowChessView(frame: NSRect(x: 0, y: 0, width: 960, height: 680), store: store, restoreSavedMatch: false)
        defer { view.dispose() }

        // 1. Local 2-Player mode + History Scrubbing
        view.switchMode(.localTwoPlayer)
        XCTAssertTrue(view.boardCanvas.allowBothColors)
        view.commitPlayerMove(ChessMove(from: sq("e2"), to: sq("e4")))
        view.commitPlayerMove(ChessMove(from: sq("e7"), to: sq("e5")))
        XCTAssertEqual(view.game.history.count, 2)

        view.stepHistoryBack()
        XCTAssertEqual(view.reviewPlyIndex, 1)
        XCTAssertFalse(view.historyBanner.isHidden)
        view.jumpToHistoryPly(nil)
        XCTAssertNil(view.reviewPlyIndex)
        XCTAssertTrue(view.historyBanner.isHidden)

        // 2. Puzzles mode solves Back-Rank Pounce (puzzle #0: d1d8)
        view.switchMode(.puzzles)
        view.loadPuzzle(at: 0)
        XCTAssertFalse(view.puzzleSolvedCurrent)
        view.commitPlayerMove(ChessMove(from: sq("d1"), to: sq("d8")))
        XCTAssertTrue(view.puzzleSolvedCurrent)
        XCTAssertTrue(store.profile.solvedPuzzleIDs.contains("back-rank-pounce"))

        // 3. Eval bar reflects forced mate saturation cleanly
        view.evalBar.update(analysis: ChessEngineAnalysis(bestMove: nil, whiteCentipawns: 100_000, mateInPlies: 2, nodesSearched: 10))
        XCTAssertEqual(view.evalBar.whiteFillFraction, 1.0, accuracy: 0.001)

        // 4. Standalone Chess window initializes independently without any workspace
        let standalone = StandaloneChessWindow(store: store)
        defer { standalone.dispose() }
        XCTAssertTrue(standalone.chessView.isStandalone)
        XCTAssertTrue(standalone.chessView.backToChatButton.isHidden)
    }

    func testAllSevenMeowNocturneProductionAssetsDecodeAtExactDimensions() throws {
        let resolver = MeowChessAssetResolver()
        defer { resolver.dispose() }

        for id in CompanionID.allCases {
            let portrait = try XCTUnwrap(
                resolver.chessPortrait(for: id),
                "Missing Meow Nocturne chess portrait for \(id.rawValue)"
            )
            XCTAssertTrue(portrait.isValid)
            XCTAssertEqual(portrait.size, NSSize(width: 512, height: 512))
        }

        let backdrop = try XCTUnwrap(resolver.nocturneBackdrop(), "Missing ChessNocturneBackdrop.jpg")
        XCTAssertTrue(backdrop.isValid)
        XCTAssertEqual(backdrop.size, NSSize(width: 1280, height: 720))
    }

    func testBoardPieceAnimationReduceMotionAndInterruptionSafety() {
        let canvas = MeowChessBoardCanvas(frame: NSRect(x: 0, y: 0, width: 480, height: 480))
        defer { canvas.dispose() }

        var next = MeowChessState()
        let e2e4 = ChessMove(from: sq("e2"), to: sq("e4"))
        XCTAssertTrue(next.makeMove(e2e4))

        // With motion enabled and Reduce Motion off, slide starts immediately while authoritative state updates synchronously
        canvas.animationsEnabled = true
        canvas.reduceMotionOverride = false
        canvas.animateTransition(move: e2e4, into: next)
        XCTAssertEqual(canvas.state.toFEN(), next.toFEN())
        XCTAssertTrue(canvas.isAnimatingPiece)

        // Render animated frame cleanly without crashing
        if let rep = canvas.bitmapImageRepForCachingDisplay(in: canvas.bounds) {
            canvas.cacheDisplay(in: canvas.bounds, to: rep)
        }

        // Interruption via authoritative update settles cleanly to 0 FPS
        canvas.update(state: next)
        XCTAssertFalse(canvas.isAnimatingPiece)

        // Under Reduce Motion, transition never starts a timer
        canvas.reduceMotionOverride = true
        canvas.animateTransition(move: e2e4, into: next)
        XCTAssertFalse(canvas.isAnimatingPiece)
        XCTAssertEqual(MeowNocturneMotion.effectiveDuration(MeowNocturneMotion.pieceSlideDuration, reduceMotion: true), 0)
    }

    func testLivingChessCompanionStageMoodsReduceMotionAndAudioEngine() {
        let stage = MeowChessCompanionStageView(frame: NSRect(x: 0, y: 0, width: 226, height: 86))
        defer { stage.dispose() }

        stage.ambientMotionEnabled = true
        stage.reduceMotionOverride = false
        stage.update(companionID: .kuroha, mood: .thinking)
        XCTAssertTrue(stage.isAnimating)
        XCTAssertTrue((stage.accessibilityLabel() ?? "").contains("Kuroha"))

        // Render all 6 companions cleanly into bitmaps
        for id in CompanionID.allCases {
            stage.update(companionID: id, mood: .celebrating)
            if let rep = stage.bitmapImageRepForCachingDisplay(in: stage.bounds) {
                stage.cacheDisplay(in: stage.bounds, to: rep)
            }
        }

        // Reduce Motion and ambient toggle immediately halt animation
        stage.reduceMotionOverride = true
        XCTAssertFalse(stage.isAnimating)
        stage.reduceMotionOverride = false
        stage.ambientMotionEnabled = false
        XCTAssertFalse(stage.isAnimating)

        // Audio engine volume clamping & clean disposal
        let audio = MeowChessAudioEngine()
        audio.volume = 2.5
        XCTAssertEqual(audio.volume, 1.0, accuracy: 0.001)
        audio.volume = -0.5
        XCTAssertEqual(audio.volume, 0.0, accuracy: 0.001)
        audio.dispose()
    }

    func testAllTwelveCustomStauntonPieceSpritesDecodeAndFallbackGracefully() throws {
        let resolver = MeowChessAssetResolver()
        defer { resolver.dispose() }
        let renderer = MeowChessPieceRenderer(assetResolver: resolver)
        defer { renderer.dispose() }

        for color in [ChessColor.white, .black] {
            for kind in ChessPieceKind.allCases {
                let piece = ChessPiece(color: color, kind: kind)
                let img = try XCTUnwrap(
                    resolver.chessPieceSprite(for: piece),
                    "Missing custom Staunton sprite for \(piece.accessibleLabel)"
                )
                XCTAssertTrue(img.isValid)
                XCTAssertEqual(img.size, NSSize(width: 256, height: 256))
                XCTAssertTrue(renderer.usesCustomSprite(for: piece))
            }
        }

        // Render full 8x8 board in both orientations and small/large sizes without crashing
        for (size, flipped) in [(NSSize(width: 240, height: 240), false), (NSSize(width: 640, height: 640), true)] {
            let canvas = MeowChessBoardCanvas(frame: NSRect(origin: .zero, size: size))
            defer { canvas.dispose() }
            canvas.pieceRenderer = renderer
            canvas.boardFlipped = flipped
            if let rep = canvas.bitmapImageRepForCachingDisplay(in: canvas.bounds) {
                canvas.cacheDisplay(in: canvas.bounds, to: rep)
            }
        }
    }

    func testUnifiedMotionSchedulerCoalescesCadencesAndDropsToZeroIdleTimers() {
        let scheduler = MeowChessMotionScheduler()
        defer { scheduler.dispose() }

        XCTAssertFalse(scheduler.isRunning)
        XCTAssertEqual(scheduler.activeIntervalHz, 0)

        let stage = MeowChessCompanionStageView(frame: NSRect(x: 0, y: 0, width: 220, height: 86))
        stage.motionScheduler = scheduler
        stage.ambientMotionEnabled = true
        stage.reduceMotionOverride = false

        let board = MeowChessBoardCanvas(frame: NSRect(x: 0, y: 0, width: 420, height: 420))
        board.motionScheduler = scheduler
        board.animationsEnabled = true
        board.reduceMotionOverride = false

        // Companion thinking starts single 24Hz timer
        stage.update(companionID: .kuroha, mood: .thinking)
        XCTAssertTrue(scheduler.isRunning)
        XCTAssertEqual(scheduler.activeSubscriberCount, 1)
        XCTAssertEqual(scheduler.activeIntervalHz, 24)

        // Piece slide escalates the SAME scheduler to 60Hz (zero duplicate timers!)
        var next = MeowChessState()
        let move = ChessMove(from: sq("e2"), to: sq("e4"))
        XCTAssertTrue(next.makeMove(move))
        board.animateTransition(move: move, into: next)
        XCTAssertEqual(scheduler.activeSubscriberCount, 2)
        XCTAssertEqual(scheduler.activeIntervalHz, 60)

        // Board settles -> scheduler steps back down to 24Hz
        board.cancelAnimations()
        XCTAssertEqual(scheduler.activeSubscriberCount, 1)
        XCTAssertEqual(scheduler.activeIntervalHz, 24)

        // Stage disposes -> 0 timers, 0% idle CPU
        stage.dispose()
        board.dispose()
        XCTAssertEqual(scheduler.activeSubscriberCount, 0)
        XCTAssertEqual(scheduler.activeIntervalHz, 0)
        XCTAssertFalse(scheduler.isRunning)
    }

    func testSemanticSixtyFourSquareVoiceOverPlayAndInvalidMoveFeedback() {
        let board = MeowChessBoardCanvas(frame: NSRect(x: 0, y: 0, width: 480, height: 480))
        defer { board.dispose() }
        board.animationsEnabled = true
        board.reduceMotionOverride = false

        let children = board.accessibilityChildren() as? [MeowChessBoardCanvas.SquareAccessibilityElement]
        XCTAssertEqual(children?.count, 64)

        var requestedMove: (ChessSquare, ChessSquare)?
        board.onMoveRequested = { from, to in requestedMove = (from, to) }

        // Select e2 via VoiceOver press
        let e2LabelBefore = board.accessibilityDescription(for: sq("e2"))
        XCTAssertTrue(e2LabelBefore.contains("e2"))
        XCTAssertTrue(e2LabelBefore.contains("White Pawn"))
        XCTAssertTrue(board.activateSquareFromAccessibility(sq("e2")))
        XCTAssertTrue(board.accessibilityDescription(for: sq("e2")).contains("selected"))
        XCTAssertTrue(board.accessibilityDescription(for: sq("e4")).contains("legal destination"))

        // Attempting an illegal destination triggers tactile invalid-move feedback
        let beforeShake = board.invalidShakeCount
        XCTAssertTrue(board.activateSquareFromAccessibility(sq("e5")))
        XCTAssertEqual(board.invalidShakeCount, beforeShake + 1)

        // Re-select e2 and execute e2 -> e4 purely via VoiceOver semantic press
        XCTAssertTrue(board.activateSquareFromAccessibility(sq("e2")))
        XCTAssertTrue(board.activateSquareFromAccessibility(sq("e4")))
        XCTAssertEqual(requestedMove?.0, sq("e2"))
        XCTAssertEqual(requestedMove?.1, sq("e4"))
    }

    func testUnifiedAtmosphereTransitionsAndRepeatedWindowLifecycleHygiene() {
        let store = MeowChessPersistenceStore(persist: false)
        defer { store.dispose() }

        // Repeatedly open, play, switch modes, and dispose 5 standalone windows without leaking motion subscriptions
        let baselineSubs = MeowChessMotionScheduler.shared.activeSubscriberCount
        for _ in 0..<5 {
            let win = StandaloneChessWindow(store: store)
            XCTAssertEqual(win.chessView.backdropView.atmosphere, .calm)
            win.chessView.switchMode(.localTwoPlayer)
            win.chessView.commitPlayerMove(ChessMove(from: sq("f2"), to: sq("f3")))
            XCTAssertEqual(win.chessView.backdropView.atmosphere, .focused)
            win.chessView.commitPlayerMove(ChessMove(from: sq("e7"), to: sq("e5")))
            win.chessView.commitPlayerMove(ChessMove(from: sq("g2"), to: sq("g4")))
            win.chessView.commitPlayerMove(ChessMove(from: sq("d8"), to: sq("h4")))
            XCTAssertEqual(win.chessView.backdropView.atmosphere, .victory)
            win.dispose()
        }
        XCTAssertEqual(MeowChessMotionScheduler.shared.activeSubscriberCount, baselineSubs)
    }

    func testRenderVisualAuditSnapshotsIfRequested() throws {
        guard let dir = ProcessInfo.processInfo.environment["MEOWACC_CAPTURE_AUDIT_DIR"], !dir.isEmpty else {
            return
        }
        let outDir = URL(fileURLWithPath: dir, isDirectory: true)
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

        func snapshot(_ view: NSView, to filename: String) throws {
            view.layoutSubtreeIfNeeded()
            guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
            view.cacheDisplay(in: view.bounds, to: rep)
            if let png = rep.representation(using: .png, properties: [:]) {
                try png.write(to: outDir.appendingPathComponent(filename))
            }
        }

        // 1. Standalone 1040x720 Meow Nocturne Chess mid-game (Italian/Ruy Lopez with Hint Arrow + Eval Bar)
        let store = MeowChessPersistenceStore(persist: false)
        defer { store.dispose() }
        let standalone = StandaloneChessWindow(store: store)
        defer { standalone.dispose() }
        let chess = standalone.chessView
        chess.switchMode(.localTwoPlayer)
        for (a, b) in [("e2","e4"),("e7","e5"),("g1","f3"),("b8","c6"),("f1","b5"),("a7","a6")] {
            chess.commitPlayerMove(ChessMove(from: sq(a), to: sq(b)))
        }
        chess.boardCanvas.cancelAnimations()
        chess.boardCanvas.hintArrow = (sq("b5"), sq("a4"))
        chess.evalBar.update(analysis: ChessEngineAnalysis(bestMove: ChessMove(from: sq("b5"), to: sq("a4")), whiteCentipawns: 55, mateInPlies: nil, nodesSearched: 1200))
        chess.companionStage.update(companionID: .kuroha, mood: .hinting)
        if let content = standalone.window?.contentView {
            try snapshot(content, to: "audit_standalone_chess.png")
        }

        // 2. Full 1440x880 IDE WorkspaceWindow with Chess expanded in center beside uncovered right sidebar
        let tmpWS = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-audit-ws-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmpWS, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpWS) }
        let ws = WorkspaceWindow(
            folder: tmpWS,
            draftStore: WorkspaceDraftStore(folder: tmpWS, root: tmpWS),
            viewportStore: WorkspaceViewportStore(folder: tmpWS)
        )
        defer { ws.dispose() }
        ws.window?.setFrame(NSRect(x: 0, y: 0, width: 1440, height: 880), display: false)
        ws.openCenterChess()
        ws.centerChessView.switchMode(.localTwoPlayer)
        ws.centerChessView.commitPlayerMove(ChessMove(from: sq("e2"), to: sq("e4")))
        ws.centerChessView.commitPlayerMove(ChessMove(from: sq("c7"), to: sq("c5")))
        ws.centerChessView.boardCanvas.cancelAnimations()
        if let content = ws.window?.contentView {
            try snapshot(content, to: "audit_ide_workspace_chess.png")
        }
    }
}
