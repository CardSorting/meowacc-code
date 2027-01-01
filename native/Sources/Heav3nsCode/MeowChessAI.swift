// [LAYER: PLUMBING]
import Foundation

struct MeowChessPersona: Equatable {
    let companionID: CompanionID
    let styleTitle: String
    let estimatedRating: Int
    let searchDepth: Int
    let maxNodes: Int
    let useQuiescence: Bool
    let randomBandCp: Int
    let aggressionBonus: Int
    let positionalBonus: Int
    let openingQuip: String

    var tierNumber: Int {
        switch companionID {
        case .nori: return 1
        case .mikan: return 2
        case .yoru: return 3
        case .sora: return 4
        case .haku: return 5
        case .kuroha: return 6
        }
    }

    /// Honest offline search strength label (avoids claiming FIDE-calibrated Elo).
    var honestTierLabel: String { "Tier \(tierNumber) · \(styleTitle)" }
    var searchSpecSummary: String {
        "Offline search: depth \(searchDepth), \(maxNodes / 1000)k node cap\(useQuiescence ? ", quiescence" : "")"
    }

    static func forCompanion(_ id: CompanionID) -> MeowChessPersona {
        switch id {
        case .nori:
            return MeowChessPersona(
                companionID: .nori, styleTitle: "Friendly Creative", estimatedRating: 900,
                searchDepth: 1, maxNodes: 3_500, useQuiescence: false, randomBandCp: 65,
                aggressionBonus: 4, positionalBonus: 0,
                openingQuip: "Let's sketch something fun on the board — no pressure!"
            )
        case .mikan:
            return MeowChessPersona(
                companionID: .mikan, styleTitle: "Curious Gambiteer", estimatedRating: 1150,
                searchDepth: 2, maxNodes: 9_000, useQuiescence: false, randomBandCp: 40,
                aggressionBonus: 12, positionalBonus: 2,
                openingQuip: "Ooh, I'm trying sharp lines today — watch your center!"
            )
        case .yoru:
            return MeowChessPersona(
                companionID: .yoru, styleTitle: "Patient Night-Shift Teacher", estimatedRating: 1300,
                searchDepth: 2, maxNodes: 14_000, useQuiescence: true, randomBandCp: 22,
                aggressionBonus: 2, positionalBonus: 8,
                openingQuip: "Take your time. Tap Hint anytime if you want to compare ideas."
            )
        case .sora:
            return MeowChessPersona(
                companionID: .sora, styleTitle: "Positional Archivist", estimatedRating: 1480,
                searchDepth: 2, maxNodes: 22_000, useQuiescence: true, randomBandCp: 8,
                aggressionBonus: 0, positionalBonus: 14,
                openingQuip: "Clean structure and quiet squares win long endgames."
            )
        case .haku:
            return MeowChessPersona(
                companionID: .haku, styleTitle: "Tactical Inspector", estimatedRating: 1620,
                searchDepth: 3, maxNodes: 32_000, useQuiescence: true, randomBandCp: 4,
                aggressionBonus: 10, positionalBonus: 6,
                openingQuip: "Every undefended piece is a failing test case. Ready?"
            )
        case .kuroha:
            return MeowChessPersona(
                companionID: .kuroha, styleTitle: "Atelier Strategist", estimatedRating: 1800,
                searchDepth: 3, maxNodes: 48_000, useQuiescence: true, randomBandCp: 0,
                aggressionBonus: 6, positionalBonus: 10,
                openingQuip: "Full precision engaged. Show me your sharpest line."
            )
        }
    }
}

struct ChessEngineAnalysis: Equatable {
    let bestMove: ChessMove?
    /// Evaluation strictly from White's perspective in centipawns (+100 = White up 1 pawn).
    let whiteCentipawns: Int
    /// Non-nil if forced checkmate is detected within search horizon (positive = White mates, negative = Black mates).
    let mateInPlies: Int?
    let nodesSearched: Int

    var formattedScore: String {
        if let mate = mateInPlies {
            let moves = max(1, (abs(mate) + 1) / 2)
            return mate > 0 ? "+M\(moves)" : "-M\(moves)"
        }
        let pawns = Double(whiteCentipawns) / 100.0
        if abs(pawns) < 0.05 { return "0.0" }
        return String(format: "%+.1f", pawns)
    }
}

enum ChessDifficulty: Int, CaseIterable, Codable, Equatable {
    case casual = 0
    case club = 1
    case master = 2

    var label: String {
        switch self {
        case .casual: return "Casual"
        case .club: return "Club"
        case .master: return "Master"
        }
    }

    var searchDepth: Int {
        switch self {
        case .casual: return 1
        case .club: return 2
        case .master: return 3
        }
    }
}

/// Fast, pure Negamax + Alpha-Beta + MVV-LVA + Piece-Square Table + Quiescence chess AI.
/// Runs off the main thread and honors cooperative cancellation so UI and agent execution never stall.
enum MeowChessAI {
    private static let pawnPST: [Int] = [
         0,  0,  0,  0,  0,  0,  0,  0,
        50, 50, 50, 50, 50, 50, 50, 50,
        10, 10, 20, 30, 30, 20, 10, 10,
         5,  5, 10, 25, 25, 10,  5,  5,
         0,  0,  0, 22, 22,  0,  0,  0,
         5, -5,-10,  0,  0,-10, -5,  5,
         5, 10, 10,-20,-20, 10, 10,  5,
         0,  0,  0,  0,  0,  0,  0,  0
    ]

    private static let knightPST: [Int] = [
        -50,-40,-30,-30,-30,-30,-40,-50,
        -40,-20,  0,  0,  0,  0,-20,-40,
        -30,  0, 10, 15, 15, 10,  0,-30,
        -30,  5, 15, 20, 20, 15,  5,-30,
        -30,  0, 15, 20, 20, 15,  0,-30,
        -30,  5, 10, 15, 15, 10,  5,-30,
        -40,-20,  0,  5,  5,  0,-20,-40,
        -50,-40,-30,-30,-30,-30,-40,-50
    ]

    private static let bishopPST: [Int] = [
        -20,-10,-10,-10,-10,-10,-10,-20,
        -10,  0,  0,  0,  0,  0,  0,-10,
        -10,  0,  5, 10, 10,  5,  0,-10,
        -10,  5,  5, 10, 10,  5,  5,-10,
        -10,  0, 10, 10, 10, 10,  0,-10,
        -10, 10, 10, 10, 10, 10, 10,-10,
        -10,  5,  0,  0,  0,  0,  5,-10,
        -20,-10,-10,-10,-10,-10,-10,-20
    ]

    private static let rookPST: [Int] = [
         0,  0,  0,  0,  0,  0,  0,  0,
         5, 10, 10, 10, 10, 10, 10,  5,
        -5,  0,  0,  0,  0,  0,  0, -5,
        -5,  0,  0,  0,  0,  0,  0, -5,
        -5,  0,  0,  0,  0,  0,  0, -5,
        -5,  0,  0,  0,  0,  0,  0, -5,
        -5,  0,  0,  0,  0,  0,  0, -5,
         0,  0,  0,  5,  5,  0,  0,  0
    ]

    private static let queenPST: [Int] = [
        -20,-10,-10, -5, -5,-10,-10,-20,
        -10,  0,  0,  0,  0,  0,  0,-10,
        -10,  0,  5,  5,  5,  5,  0,-10,
         -5,  0,  5,  5,  5,  5,  0, -5,
          0,  0,  5,  5,  5,  5,  0, -5,
        -10,  5,  5,  5,  5,  5,  0,-10,
        -10,  0,  5,  0,  0,  0,  0,-10,
        -20,-10,-10, -5, -5,-10,-10,-20
    ]

    private static let kingMidPST: [Int] = [
        -30,-40,-40,-50,-50,-40,-40,-30,
        -30,-40,-40,-50,-50,-40,-40,-30,
        -30,-40,-40,-50,-50,-40,-40,-30,
        -30,-40,-40,-50,-50,-40,-40,-30,
        -20,-30,-30,-40,-40,-30,-30,-20,
        -10,-20,-20,-20,-20,-20,-20,-10,
         20, 20,  0,  0,  0,  0, 20, 20,
         20, 30, 10,  0,  0, 10, 30, 20
    ]

    private static let kingEndPST: [Int] = [
        -50,-40,-30,-20,-20,-30,-40,-50,
        -30,-20,-10,  0,  0,-10,-20,-30,
        -30,-10, 20, 30, 30, 20,-10,-30,
        -30,-10, 30, 40, 40, 30,-10,-30,
        -30,-10, 30, 40, 40, 30,-10,-30,
        -30,-10, 20, 30, 30, 20,-10,-30,
        -30,-30,  0,  0,  0,  0,-30,-30,
        -50,-30,-30,-30,-30,-30,-30,-50
    ]

    private struct SearchBudget {
        var nodes: Int = 0
        let maxNodes: Int
        let isCancelled: () -> Bool

        mutating func shouldStop() -> Bool {
            nodes += 1
            if nodes > maxNodes { return true }
            if (nodes & 255) == 0 && isCancelled() { return true }
            return false
        }
    }

    static func chooseMove(
        for state: MeowChessState,
        difficulty: ChessDifficulty,
        persona: MeowChessPersona? = nil,
        isCancelled: @escaping () -> Bool = { false }
    ) -> ChessMove? {
        let legal = orderMoves(state.allLegalMoves(), board: state.board)
        guard !legal.isEmpty else { return nil }
        if legal.count == 1 { return legal[0] }

        let depth = persona?.searchDepth ?? difficulty.searchDepth
        let maxNodes = persona?.maxNodes ?? (difficulty == .master ? 45_000 : (difficulty == .club ? 16_000 : 4_000))
        let useQ = persona?.useQuiescence ?? (difficulty != .casual)
        let randomBand = persona?.randomBandCp ?? (difficulty == .casual ? 35 : 0)
        let style = persona

        var budget = SearchBudget(maxNodes: maxNodes, isCancelled: isCancelled)
        var bestMove = legal[0]
        var bestScore = -1_000_000
        var alpha = -1_000_000
        let beta = 1_000_000
        var topCandidates: [(ChessMove, Int)] = []

        for move in legal {
            if isCancelled() { return nil }
            var next = state
            next.applyUnchecked(move)
            let score = -negamax(
                state: next,
                depth: depth - 1,
                alpha: -beta,
                beta: -alpha,
                ply: 1,
                useQuiescence: useQ,
                style: style,
                budget: &budget
            )
            if isCancelled() { return nil }
            if score > bestScore {
                bestScore = score
                bestMove = move
            }
            if score > alpha { alpha = score }
            if randomBand > 0 {
                topCandidates.append((move, score))
            }
        }

        // Never pick a blunder when a forced mate exists
        if randomBand > 0 && bestScore < 50_000 && !topCandidates.isEmpty {
            let close = topCandidates.filter { $0.1 >= bestScore - randomBand }
            if let pick = close.randomElement() {
                return pick.0
            }
        }
        return bestMove
    }

    /// Deterministic engine evaluation & best candidate move for Eval Bar, Hints, and Coach grading.
    static func analyze(
        state: MeowChessState,
        depth: Int = 2,
        maxNodes: Int = 22_000,
        isCancelled: @escaping () -> Bool = { false }
    ) -> ChessEngineAnalysis? {
        if state.status.isGameOver {
            switch state.status {
            case .checkmate(let winner):
                let score = winner == .white ? 100_000 : -100_000
                return ChessEngineAnalysis(bestMove: nil, whiteCentipawns: score, mateInPlies: winner == .white ? 1 : -1, nodesSearched: 1)
            default:
                return ChessEngineAnalysis(bestMove: nil, whiteCentipawns: 0, mateInPlies: nil, nodesSearched: 1)
            }
        }

        let legal = orderMoves(state.allLegalMoves(), board: state.board)
        guard !legal.isEmpty else {
            return ChessEngineAnalysis(bestMove: nil, whiteCentipawns: 0, mateInPlies: nil, nodesSearched: 1)
        }

        var budget = SearchBudget(maxNodes: maxNodes, isCancelled: isCancelled)
        var bestMove = legal[0]
        var bestScore = -1_000_000
        var alpha = -1_000_000
        let beta = 1_000_000

        for move in legal {
            if isCancelled() { return nil }
            var next = state
            next.applyUnchecked(move)
            let score = -negamax(
                state: next,
                depth: max(0, depth - 1),
                alpha: -beta,
                beta: -alpha,
                ply: 1,
                useQuiescence: true,
                style: nil,
                budget: &budget
            )
            if isCancelled() { return nil }
            if score > bestScore {
                bestScore = score
                bestMove = move
            }
            if score > alpha { alpha = score }
        }

        let whiteScore = state.turn == .white ? bestScore : -bestScore
        var mateInPlies: Int? = nil
        if abs(whiteScore) >= 90_000 {
            let plies = max(1, (100_000 - abs(whiteScore)) / 100)
            mateInPlies = whiteScore > 0 ? plies : -plies
        }
        return ChessEngineAnalysis(
            bestMove: bestMove,
            whiteCentipawns: whiteScore,
            mateInPlies: mateInPlies,
            nodesSearched: budget.nodes
        )
    }

    private static func negamax(
        state: MeowChessState,
        depth: Int,
        alpha: Int,
        beta: Int,
        ply: Int,
        useQuiescence: Bool,
        style: MeowChessPersona?,
        budget: inout SearchBudget
    ) -> Int {
        if budget.shouldStop() { return evaluate(state, style: style) }
        if state.halfmoveClock >= 100 { return 0 }
        let legal = state.allLegalMoves()
        if legal.isEmpty {
            if state.isKingInCheck(state.turn) {
                return -100_000 + ply * 100 // Prefer faster checkmates
            }
            return 0 // Stalemate
        }
        if depth <= 0 {
            return useQuiescence
                ? quiescence(state: state, alpha: alpha, beta: beta, qDepth: 3, style: style, budget: &budget)
                : evaluate(state, style: style)
        }

        var localAlpha = alpha
        let ordered = orderMoves(legal, board: state.board)
        for move in ordered {
            if budget.shouldStop() { break }
            var next = state
            next.applyUnchecked(move)
            let score = -negamax(
                state: next,
                depth: depth - 1,
                alpha: -beta,
                beta: -localAlpha,
                ply: ply + 1,
                useQuiescence: useQuiescence,
                style: style,
                budget: &budget
            )
            if score >= beta { return beta }
            if score > localAlpha { localAlpha = score }
        }
        return localAlpha
    }

    private static func quiescence(
        state: MeowChessState,
        alpha: Int,
        beta: Int,
        qDepth: Int,
        style: MeowChessPersona?,
        budget: inout SearchBudget
    ) -> Int {
        if budget.shouldStop() { return evaluate(state, style: style) }
        let inCheck = state.isKingInCheck(state.turn)
        var localAlpha = alpha

        if !inCheck {
            let standPat = evaluate(state, style: style)
            if standPat >= beta { return beta }
            if standPat > localAlpha { localAlpha = standPat }
            if qDepth <= 0 { return localAlpha }
        } else if qDepth <= 0 {
            return evaluate(state, style: style)
        }

        let allMoves = state.allLegalMoves()
        if allMoves.isEmpty {
            return inCheck ? -99_000 : 0
        }
        // When in check, search all evasions; otherwise search captures & promotions
        let candidates = inCheck
            ? orderMoves(allMoves, board: state.board)
            : orderMoves(allMoves.filter { $0.captured != nil || $0.promotion != nil }, board: state.board)

        for move in candidates {
            if budget.shouldStop() { break }
            var next = state
            next.applyUnchecked(move)
            let score = -quiescence(state: next, alpha: -beta, beta: -localAlpha, qDepth: qDepth - 1, style: style, budget: &budget)
            if score >= beta { return beta }
            if score > localAlpha { localAlpha = score }
        }
        return localAlpha
    }

    /// MVV-LVA + promotion + castle ordering for sharp alpha-beta cutoffs.
    private static func orderMoves(_ moves: [ChessMove], board: [ChessPiece?]) -> [ChessMove] {
        moves.sorted { lhs, rhs in
            moveScore(lhs, board: board) > moveScore(rhs, board: board)
        }
    }

    private static func moveScore(_ move: ChessMove, board: [ChessPiece?]) -> Int {
        var score = 0
        if let cap = move.captured {
            let attacker = board[move.from.index]?.kind.materialValue ?? 100
            score += cap.kind.materialValue * 10 - attacker
        }
        if let promo = move.promotion {
            score += promo.materialValue * 8
        }
        if move.isCastleKingside || move.isCastleQueenside {
            score += 60
        }
        return score
    }

    static func evaluate(_ state: MeowChessState, style: MeowChessPersona? = nil) -> Int {
        var whiteScore = 0
        var blackScore = 0
        var whiteBishops = 0
        var blackBishops = 0
        var nonPawnMaterial = 0

        for idx in 0..<64 {
            guard let piece = state.board[idx] else { continue }
            if piece.kind != .pawn && piece.kind != .king {
                nonPawnMaterial += piece.kind.materialValue
            }
            if piece.kind == .bishop {
                if piece.color == .white { whiteBishops += 1 } else { blackBishops += 1 }
            }
        }
        let isEndgame = nonPawnMaterial <= 2600
        let posBoost = style?.positionalBonus ?? 0
        let aggBoost = style?.aggressionBonus ?? 0

        for idx in 0..<64 {
            guard let piece = state.board[idx] else { continue }
            let row = idx / 8
            let col = idx % 8
            let pstIdx = piece.color == .white ? idx : ((7 - row) * 8 + col)
            let positional: Int
            switch piece.kind {
            case .pawn: positional = pawnPST[pstIdx]
            case .knight: positional = knightPST[pstIdx]
            case .bishop: positional = bishopPST[pstIdx]
            case .rook: positional = rookPST[pstIdx]
            case .queen: positional = queenPST[pstIdx]
            case .king: positional = isEndgame ? kingEndPST[pstIdx] : kingMidPST[pstIdx]
            }
            // Calibrated persona tilt: aggressive companions reward forward advancement; positional reward center/structure
            var styleDelta = 0
            if aggBoost > 0 && (piece.kind == .queen || piece.kind == .knight || piece.kind == .bishop) {
                let advancement = piece.color == .white ? (7 - row) : row
                if advancement >= 4 { styleDelta += aggBoost }
            }
            if posBoost > 0 && (col == 3 || col == 4) && (row == 3 || row == 4) {
                styleDelta += posBoost
            }
            let total = piece.kind.materialValue + positional + styleDelta
            if piece.color == .white { whiteScore += total } else { blackScore += total }
        }
        if whiteBishops >= 2 { whiteScore += 30 + posBoost }
        if blackBishops >= 2 { blackScore += 30 + posBoost }
        let perspective = state.turn == .white ? (whiteScore - blackScore) : (blackScore - whiteScore)
        return perspective
    }
}
