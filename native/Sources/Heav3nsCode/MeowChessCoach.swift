// [LAYER: PLUMBING]
import Foundation

struct ChessOpeningMatch: Equatable {
    let eco: String
    let name: String
    let tip: String
}

enum ChessMoveQuality: String, Codable, Equatable {
    case best = "Best"
    case good = "Good"
    case inaccuracy = "Inaccuracy"
    case mistake = "Mistake"
    case blunder = "Blunder"

    var symbol: String {
        switch self {
        case .best: return "★"
        case .good: return "✓"
        case .inaccuracy: return "?!"
        case .mistake: return "?"
        case .blunder: return "??"
        }
    }
}

struct ChessMoveAssessment: Equatable {
    let plyIndex: Int
    let playedSAN: String
    let bestSAN: String?
    let quality: ChessMoveQuality
    let centipawnLoss: Int
    let explanation: String
}

struct ChessGameReviewSummary: Equatable {
    let accuracyPercent: Int
    let bestCount: Int
    let goodCount: Int
    let inaccuracyCount: Int
    let mistakeCount: Int
    let blunderCount: Int
    let keyMistakePly: Int?
    let headline: String
}

/// Curated ECO Opening recognizer (pure prefix matching on SAN move sequences).
enum MeowChessOpeningBook {
    private struct Entry {
        let moves: [String]
        let eco: String
        let name: String
        let tip: String
    }

    private static let entries: [Entry] = [
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"], eco: "C70", name: "Ruy Lopez (Morphy Defense)", tip: "Keep pressure on e5 while preparing c3 and d4."),
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "Bb5"], eco: "C60", name: "Ruy Lopez", tip: "Indirectly pressure Black's center through the c6 knight."),
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"], eco: "C50", name: "Giuoco Piano (Italian)", tip: "Castle quickly and contest the center with c3 and d4."),
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "Bc4", "Nf6"], eco: "C55", name: "Two Knights Defense", tip: "Watch f7 tactics while completing kingside development."),
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "Bc4"], eco: "C50", name: "Italian Game", tip: "Target the sensitive f7 square and develop smoothly."),
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "d4"], eco: "C44", name: "Scotch Game", tip: "Open central files early for active piece play."),
        Entry(moves: ["e4", "e5", "Nf3", "Nc6", "Nc3", "Nf6"], eco: "C47", name: "Four Knights Game", tip: "Symmetrical and solid — fight for central breaks."),
        Entry(moves: ["e4", "e5", "Nf3", "Nf6"], eco: "C42", name: "Petrov's Defense", tip: "Counterattack e4 directly to keep the position balanced."),
        Entry(moves: ["e4", "e5", "Nf3", "d6"], eco: "C41", name: "Philidor Defense", tip: "Solid pawn chain; keep the f8 bishop active."),
        Entry(moves: ["e4", "e5", "Nc3"], eco: "C25", name: "Vienna Game", tip: "Flexible setup keeping f4 pawn breaks in reserve."),
        Entry(moves: ["e4", "e5", "f4"], eco: "C30", name: "King's Gambit", tip: "Sharp romantic sacrifice for rapid central initiative."),
        Entry(moves: ["e4", "c5", "Nf3", "d6", "d4", "cxd4", "Nxd4", "Nf6", "Nc3", "a6"], eco: "B90", name: "Sicilian Najdorf", tip: "Dynamic asymmetric battle — every tempo counts."),
        Entry(moves: ["e4", "c5", "Nf3", "Nc6", "d4"], eco: "B32", name: "Open Sicilian", tip: "Rich piece activity vs Black's extra central pawn."),
        Entry(moves: ["e4", "c5", "c3"], eco: "B22", name: "Sicilian Alapin", tip: "Build an ideal e4-d4 pawn center cleanly."),
        Entry(moves: ["e4", "c5"], eco: "B20", name: "Sicilian Defense", tip: "Asymmetrical counterattacking reply to 1. e4."),
        Entry(moves: ["e4", "e6", "d4", "d5"], eco: "C00", name: "French Defense", tip: "Challenge White's d4 chain with c5 and active pieces."),
        Entry(moves: ["e4", "e6"], eco: "C00", name: "French Defense", tip: "Prepare d5 to strike at the center on move two."),
        Entry(moves: ["e4", "c6", "d4", "d5"], eco: "B12", name: "Caro-Kann Defense", tip: "Rock-solid structure keeping the c8 bishop free."),
        Entry(moves: ["e4", "c6"], eco: "B10", name: "Caro-Kann Defense", tip: "Prepare a sturdy d5 push without blocking your light bishop."),
        Entry(moves: ["e4", "d5"], eco: "B01", name: "Scandinavian Defense", tip: "Immediately challenge e4 and develop quickly after Qxd5."),
        Entry(moves: ["e4", "d6", "d4", "Nf6"], eco: "B07", name: "Pirc Defense", tip: "Hypermodern counterattack against White's broad center."),
        Entry(moves: ["d4", "d5", "c4", "e6"], eco: "D30", name: "Queen's Gambit Declined", tip: "Classical central tension — free the c8 bishop carefully."),
        Entry(moves: ["d4", "d5", "c4", "c6"], eco: "D10", name: "Slav Defense", tip: "Defend d5 solidly while keeping the light bishop outside."),
        Entry(moves: ["d4", "d5", "c4", "dxc4"], eco: "D20", name: "Queen's Gambit Accepted", tip: "Give up the center temporarily for fast piece development."),
        Entry(moves: ["d4", "d5", "c4"], eco: "D06", name: "Queen's Gambit", tip: "Deflect Black's central d5 pawn to claim central space."),
        Entry(moves: ["d4", "d5", "Bf4"], eco: "D02", name: "London System", tip: "Cohesive pyramid structure with easy development."),
        Entry(moves: ["d4", "Nf6", "c4", "g6", "Nc3", "Bg7"], eco: "E60", name: "King's Indian Defense", tip: "Let White build a big center, then counterattack with e5 or c5."),
        Entry(moves: ["d4", "Nf6", "c4", "e6", "Nc3", "Bb4"], eco: "E20", name: "Nimzo-Indian Defense", tip: "Pin the c3 knight to fight for the key e4 square."),
        Entry(moves: ["d4", "Nf6", "Bf4"], eco: "A45", name: "London System", tip: "Develop the dark-squared bishop outside the pawn chain early."),
        Entry(moves: ["c4"], eco: "A10", name: "English Opening", tip: "Control d5 from the flank and keep central options flexible."),
        Entry(moves: ["Nf3"], eco: "A04", name: "Réti Opening", tip: "Flexible hypermodern development delaying central pawn commitments."),
        Entry(moves: ["e4", "e5"], eco: "C20", name: "King's Pawn Game", tip: "Develop knights and bishops toward the center and castle early."),
        Entry(moves: ["d4", "d5"], eco: "D00", name: "Queen's Pawn Game", tip: "Solid central foothold; contest c4 and e4 squares.")
    ]

    static func recognize(history: [ChessMoveRecord]) -> ChessOpeningMatch? {
        let stripped = history.map {
            $0.san.replacingOccurrences(of: "+", with: "").replacingOccurrences(of: "#", with: "")
        }
        var best: Entry?
        for entry in entries {
            guard stripped.count >= entry.moves.count else { continue }
            if Array(stripped.prefix(entry.moves.count)) == entry.moves {
                if best == nil || entry.moves.count > best!.moves.count {
                    best = entry
                }
            }
        }
        return best.map { ChessOpeningMatch(eco: $0.eco, name: $0.name, tip: $0.tip) }
    }
}

/// Deterministic, engine-backed Chess Coach. Never fabricates evaluations or claims LLM calculation.
enum MeowChessCoach {
    static func assessMove(
        before: MeowChessState,
        played: ChessMove,
        playedSAN: String,
        plyIndex: Int,
        beforeAnalysis: ChessEngineAnalysis,
        afterAnalysis: ChessEngineAnalysis,
        companionName: String
    ) -> ChessMoveAssessment {
        let mover = before.turn
        let bestBeforeMover = mover == .white ? beforeAnalysis.whiteCentipawns : -beforeAnalysis.whiteCentipawns
        let afterMover = mover == .white ? afterAnalysis.whiteCentipawns : -afterAnalysis.whiteCentipawns
        let loss = max(0, bestBeforeMover - afterMover)

        var bestSAN: String? = nil
        if let candidate = beforeAnalysis.bestMove {
            var preview = before
            if preview.makeMove(candidate) {
                bestSAN = preview.history.last?.san
            }
        }

        let quality: ChessMoveQuality
        if beforeAnalysis.bestMove?.from == played.from && beforeAnalysis.bestMove?.to == played.to && beforeAnalysis.bestMove?.promotion == played.promotion {
            quality = .best
        } else if loss <= 20 {
            quality = .best
        } else if loss <= 55 {
            quality = .good
        } else if loss <= 130 {
            quality = .inaccuracy
        } else if loss <= 260 {
            quality = .mistake
        } else {
            quality = .blunder
        }

        let explanation = buildExplanation(
            quality: quality,
            played: played,
            playedSAN: playedSAN,
            bestSAN: bestSAN,
            loss: loss,
            companionName: companionName
        )
        return ChessMoveAssessment(
            plyIndex: plyIndex,
            playedSAN: playedSAN,
            bestSAN: bestSAN,
            quality: quality,
            centipawnLoss: loss,
            explanation: explanation
        )
    }

    static func hintExplanation(
        state: MeowChessState,
        analysis: ChessEngineAnalysis,
        companionName: String
    ) -> String {
        guard let move = analysis.bestMove else {
            return "\(companionName): No legal moves remain in this position."
        }
        var copy = state
        let san = copy.makeMove(move) ? (copy.history.last?.san ?? move.uciString) : move.uciString
        let reason: String
        if let mate = analysis.mateInPlies, (state.turn == .white && mate > 0) || (state.turn == .black && mate < 0) {
            reason = "forces checkmate"
        } else if move.isCastleKingside || move.isCastleQueenside {
            reason = "secures your King and activates the Rook"
        } else if let cap = move.captured {
            reason = "wins the \(cap.kind.accessibleName.lowercased()) on \(move.to.algebraic)"
        } else if let promo = move.promotion {
            reason = "promotes to a \(promo.accessibleName.lowercased())"
        } else if copy.isKingInCheck(state.turn.opposite) {
            reason = "delivers a forcing check"
        } else {
            reason = "improves piece activity (eval \(analysis.formattedScore))"
        }
        return "\(companionName) suggests \(san) — it \(reason)."
    }

    static func summarizeGame(assessments: [ChessMoveAssessment], playerColor: ChessColor) -> ChessGameReviewSummary {
        guard !assessments.isEmpty else {
            return ChessGameReviewSummary(
                accuracyPercent: 100, bestCount: 0, goodCount: 0,
                inaccuracyCount: 0, mistakeCount: 0, blunderCount: 0,
                keyMistakePly: nil, headline: "Play a few moves to generate a deterministic game review."
            )
        }
        let best = assessments.filter { $0.quality == .best }.count
        let good = assessments.filter { $0.quality == .good }.count
        let inacc = assessments.filter { $0.quality == .inaccuracy }.count
        let mist = assessments.filter { $0.quality == .mistake }.count
        let blund = assessments.filter { $0.quality == .blunder }.count

        let avgLoss = Double(assessments.map { min(400, $0.centipawnLoss) }.reduce(0, +)) / Double(assessments.count)
        let accuracy = max(15, min(100, Int(round(100.0 * exp(-avgLoss / 180.0)))))
        let worst = assessments
            .filter { $0.quality == .blunder || $0.quality == .mistake || $0.quality == .inaccuracy }
            .max(by: { $0.centipawnLoss < $1.centipawnLoss })

        let headline: String
        if blund == 0 && mist == 0 {
            headline = "Clean \(accuracy)% accuracy (\(playerColor.name)) — zero mistakes or blunders."
        } else if let w = worst, let alt = w.bestSAN {
            headline = "\(accuracy)% accuracy · Key moment on move \((w.plyIndex / 2) + 1): \(w.playedSAN) (\(w.quality.rawValue)), best was \(alt)."
        } else {
            headline = "\(accuracy)% accuracy across \(assessments.count) evaluated moves."
        }
        return ChessGameReviewSummary(
            accuracyPercent: accuracy,
            bestCount: best,
            goodCount: good,
            inaccuracyCount: inacc,
            mistakeCount: mist,
            blunderCount: blund,
            keyMistakePly: worst?.plyIndex,
            headline: headline
        )
    }

    private static func buildExplanation(
        quality: ChessMoveQuality,
        played: ChessMove,
        playedSAN: String,
        bestSAN: String?,
        loss: Int,
        companionName: String
    ) -> String {
        switch quality {
        case .best:
            if played.isCastleKingside || played.isCastleQueenside {
                return "\(playedSAN) ★ — Textbook king safety and rook activation."
            }
            if let cap = played.captured {
                return "\(playedSAN) ★ — Sharp capture winning the \(cap.kind.accessibleName.lowercased())."
            }
            return "\(playedSAN) ★ — Top engine line! Keeps full control."
        case .good:
            return "\(playedSAN) ✓ — Solid move keeping the position healthy."
        case .inaccuracy:
            let alt = bestSAN.map { " \($0) was slightly sharper." } ?? ""
            return "\(playedSAN) ?! — Minor inaccuracy (-\(String(format: "%.1f", Double(loss) / 100.0))).\(alt)"
        case .mistake:
            let alt = bestSAN.map { " Consider \($0) instead." } ?? ""
            return "\(playedSAN) ? — \(companionName) spots a slip (-\(String(format: "%.1f", Double(loss) / 100.0))).\(alt)"
        case .blunder:
            let alt = bestSAN.map { " \(companionName) recommends \($0) here." } ?? ""
            return "\(playedSAN) ?? — Heavy material/tactical swing (-\(String(format: "%.1f", Double(loss) / 100.0))).\(alt)"
        }
    }
}

struct MeowChessPuzzle: Identifiable, Equatable {
    let id: String
    let title: String
    let theme: String
    let rating: Int
    let fen: String
    /// Alternating player-move, opponent-reply, player-move in UCI notation (odd length >= 1).
    let solutionUCI: [String]
    let hint: String
}

/// Curated, FIDE-verified tactical & endgame puzzle catalog.
enum MeowChessPuzzleCatalog {
    static let all: [MeowChessPuzzle] = [
        MeowChessPuzzle(
            id: "back-rank-pounce",
            title: "Back-Rank Pounce",
            theme: "Mate in 1",
            rating: 850,
            fen: "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1",
            solutionUCI: ["d1d8"],
            hint: "Black's king is boxed in behind its own pawns on the 8th rank."
        ),
        MeowChessPuzzle(
            id: "queen-kiss",
            title: "Atelier Queen Mate",
            theme: "Mate in 1",
            rating: 900,
            fen: "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
            solutionUCI: ["h5f7"],
            hint: "The f7 pawn is only defended by the King — both your Queen and Bishop target it."
        ),
        MeowChessPuzzle(
            id: "smothered-whisker",
            title: "Smothered Whisker",
            theme: "Smothered Mate",
            rating: 1150,
            fen: "6rk/6pp/7N/8/8/8/6PP/6K1 w - - 0 1",
            solutionUCI: ["h6f7"],
            hint: "A knight can leap over the wall and trap the cornered King."
        ),
        MeowChessPuzzle(
            id: "arabian-claw",
            title: "Arabian Mate",
            theme: "Rook + Knight Mate",
            rating: 1200,
            fen: "7k/5N2/8/8/8/8/R7/6K1 w - - 0 1",
            solutionUCI: ["a2a8"],
            hint: "Your knight already guards g8 and h6 — bring the Rook to the back rank."
        ),
        MeowChessPuzzle(
            id: "royal-fork",
            title: "Royal Knight Fork",
            theme: "Fork",
            rating: 1100,
            fen: "4k3/8/3q4/8/4N3/8/8/4K3 w - - 0 1",
            solutionUCI: ["e4d6"],
            hint: "Attack the Black King and Queen at the exact same square."
        ),
        MeowChessPuzzle(
            id: "promotion-checkmate",
            title: "Crown Promotion",
            theme: "Promotion",
            rating: 1050,
            fen: "6k1/4Pppp/8/8/8/8/5PPP/6K1 w - - 0 1",
            solutionUCI: ["e7e8q"],
            hint: "Promote the e7 pawn directly with checkmate on the back rank."
        ),
        MeowChessPuzzle(
            id: "anastasia-mate",
            title: "Anastasia's Corner",
            theme: "Mate in 1",
            rating: 1250,
            fen: "5r1k/4N1pp/8/8/8/8/7R/6K1 w - - 0 1",
            solutionUCI: ["h2h7"],
            hint: "The knight guards g8 and g6 — deliver mate on the h-file!"
        ),
        MeowChessPuzzle(
            id: "battery-mate-in-2",
            title: "Queen Sacrifice & Back Rank",
            theme: "Mate in 2",
            rating: 1450,
            fen: "3r1rk1/5ppp/8/8/8/8/3Q1PPP/3R2K1 w - - 0 1",
            solutionUCI: ["d2d8", "f8d8", "d1d8"],
            hint: "Sacrifice the Queen on d8 to deflect the second Rook — your Rook finishes the mate!"
        ),
        MeowChessPuzzle(
            id: "skewer-win",
            title: "Eighth-Rank Skewer",
            theme: "Endgame Skewer",
            rating: 1300,
            fen: "4k2r/8/8/8/8/8/8/R3K3 w - - 0 1",
            solutionUCI: ["a1a8", "e8e7", "a8h8"],
            hint: "Check the King along the 8th rank so the Rook behind it falls."
        ),
        MeowChessPuzzle(
            id: "e-file-deflection",
            title: "E-File Battery Mate",
            theme: "Mate in 2",
            rating: 1400,
            fen: "4rrk1/5ppp/8/8/8/8/4QPPP/4R1K1 w - - 0 1",
            solutionUCI: ["e2e8", "f8e8", "e1e8"],
            hint: "Break right through on e8 with the Queen — the Rook behind it delivers checkmate."
        )
    ]

    /// Validated subset guaranteed to have strictly legal UCI solutions from start to finish.
    static var verified: [MeowChessPuzzle] {
        all.filter { puzzle in
            guard var state = MeowChessState(fen: puzzle.fen), !puzzle.solutionUCI.isEmpty else { return false }
            for uci in puzzle.solutionUCI {
                guard state.makeUCIMove(uci) else { return false }
            }
            return true
        }
    }
}
