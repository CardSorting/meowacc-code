// [LAYER: DOMAIN]
import AppKit
import Foundation

/// Competitive rating pool matching the MEOW/ACC Glicko-2 backend (`bullet`, `blitz`, `rapid`).
enum ChessRatingPool: String, CaseIterable, Codable, Equatable, Hashable {
    case bullet = "bullet"
    case blitz = "blitz"
    case rapid = "rapid"

    var label: String {
        switch self {
        case .bullet: return "Bullet"
        case .blitz: return "Blitz"
        case .rapid: return "Rapid"
        }
    }

    var defaultPreset: ChessTimeControlPreset {
        switch self {
        case .bullet: return .bullet1_0
        case .blitz: return .blitz3_2
        case .rapid: return .rapid10_0
        }
    }

    var symbolName: String {
        switch self {
        case .bullet: return "bolt.fill"
        case .blitz: return "flame.fill"
        case .rapid: return "clock.fill"
        }
    }
}

/// Canonical time-control presets mapped 1:1 to MEOW/ACC server matchmaking pools.
enum ChessTimeControlPreset: String, CaseIterable, Codable, Equatable, Hashable {
    case bullet1_0 = "bullet_1_0"
    case bullet2_1 = "bullet_2_1"
    case blitz3_0 = "blitz_3_0"
    case blitz3_2 = "blitz_3_2"
    case blitz5_0 = "blitz_5_0"
    case rapid10_0 = "rapid_10_0"
    case rapid15_10 = "rapid_15_10"

    var label: String {
        switch self {
        case .bullet1_0: return "1+0"
        case .bullet2_1: return "2+1"
        case .blitz3_0: return "3+0"
        case .blitz3_2: return "3+2"
        case .blitz5_0: return "5+0"
        case .rapid10_0: return "10+0"
        case .rapid15_10: return "15+10"
        }
    }

    var pool: ChessRatingPool {
        switch self {
        case .bullet1_0, .bullet2_1: return .bullet
        case .blitz3_0, .blitz3_2, .blitz5_0: return .blitz
        case .rapid10_0, .rapid15_10: return .rapid
        }
    }

    var initialMs: Int64 {
        switch self {
        case .bullet1_0: return 60_000
        case .bullet2_1: return 120_000
        case .blitz3_0, .blitz3_2: return 180_000
        case .blitz5_0: return 300_000
        case .rapid10_0: return 600_000
        case .rapid15_10: return 900_000
        }
    }

    var incrementMs: Int64 {
        switch self {
        case .bullet1_0, .blitz3_0, .blitz5_0, .rapid10_0: return 0
        case .bullet2_1: return 1_000
        case .blitz3_2: return 2_000
        case .rapid15_10: return 10_000
        }
    }
}

enum ChessLeagueTier: String, CaseIterable, Codable, Equatable {
    case bronze = "bronze"
    case silver = "silver"
    case gold = "gold"
    case platinum = "platinum"
    case diamond = "diamond"
    case master = "master"
    case grandmaster = "grandmaster"
    case sovereign = "sovereign"

    static func from(rating: Int) -> ChessLeagueTier {
        switch rating {
        case ..<1100: return .bronze
        case 1100..<1300: return .silver
        case 1300..<1500: return .gold
        case 1500..<1700: return .platinum
        case 1700..<1900: return .diamond
        case 1900..<2100: return .master
        case 2100..<2300: return .grandmaster
        default: return .sovereign
        }
    }

    var label: String {
        switch self {
        case .bronze: return "Bronze"
        case .silver: return "Silver"
        case .gold: return "Gold"
        case .platinum: return "Platinum"
        case .diamond: return "Diamond"
        case .master: return "Master"
        case .grandmaster: return "Grandmaster"
        case .sovereign: return "Sovereign"
        }
    }

    var accentColor: NSColor {
        switch self {
        case .bronze: return NSColor(calibratedRed: 0.80, green: 0.52, blue: 0.34, alpha: 1)
        case .silver: return NSColor(calibratedRed: 0.76, green: 0.80, blue: 0.88, alpha: 1)
        case .gold: return NSColor(calibratedRed: 0.96, green: 0.78, blue: 0.28, alpha: 1)
        case .platinum: return NSColor(calibratedRed: 0.45, green: 0.88, blue: 0.94, alpha: 1)
        case .diamond: return NSColor(calibratedRed: 0.56, green: 0.66, blue: 1.00, alpha: 1)
        case .master: return NSColor(calibratedRed: 0.76, green: 0.52, blue: 0.99, alpha: 1)
        case .grandmaster: return NSColor(calibratedRed: 0.98, green: 0.38, blue: 0.62, alpha: 1)
        case .sovereign: return NSColor(calibratedRed: 1.00, green: 0.26, blue: 0.58, alpha: 1)
        }
    }
}

struct ChessStakesPreview: Equatable {
    let winDelta: Int
    let drawDelta: Int
    let lossDelta: Int

    init(winDelta: Int, drawDelta: Int, lossDelta: Int) {
        self.winDelta = winDelta
        self.drawDelta = drawDelta
        self.lossDelta = lossDelta
    }

    init?(_ dict: [String: Any]?) {
        guard let d = dict else { return nil }
        self.winDelta = ChessArenaParsing.int(d["win_delta"] ?? d["winDelta"]) ?? 0
        self.drawDelta = ChessArenaParsing.int(d["draw_delta"] ?? d["drawDelta"]) ?? 0
        self.lossDelta = ChessArenaParsing.int(d["loss_delta"] ?? d["lossDelta"]) ?? 0
    }

    var compactLabel: String {
        "W \(ChessArenaFormatting.signedDelta(winDelta)) · D \(ChessArenaFormatting.signedDelta(drawDelta)) · L \(ChessArenaFormatting.signedDelta(lossDelta))"
    }
}

struct ChessOnlineMove: Equatable {
    let ply: Int
    let uci: String
    let san: String
    let fenAfter: String
    let playedBy: ChessColor
    let whiteRemainingMs: Int64
    let blackRemainingMs: Int64

    init?(_ dict: [String: Any]) {
        guard let uci = dict["uci"] as? String, !uci.isEmpty else { return nil }
        self.ply = ChessArenaParsing.int(dict["ply"]) ?? 0
        self.uci = uci
        self.san = dict["san"] as? String ?? uci
        self.fenAfter = dict["fen_after"] as? String ?? ""
        self.playedBy = (dict["played_by"] as? String)?.lowercased() == "black" ? .black : .white
        self.whiteRemainingMs = ChessArenaParsing.int64(dict["white_remaining_ms"]) ?? 0
        self.blackRemainingMs = ChessArenaParsing.int64(dict["black_remaining_ms"]) ?? 0
    }
}

struct ChessOnlineMatch: Equatable {
    let matchId: String
    let pool: ChessRatingPool
    let timeControlId: String
    let timeControlLabel: String
    let initialMs: Int64
    let incrementMs: Int64
    let rated: Bool
    let whiteAccountId: String
    let blackAccountId: String
    let whiteName: String
    let blackName: String
    let whiteRatingBefore: Int
    let blackRatingBefore: Int
    let whiteProvisional: Bool
    let blackProvisional: Bool
    let whiteRatingAfter: Int?
    let blackRatingAfter: Int?
    let whiteDelta: Int?
    let blackDelta: Int?
    let whiteStakes: ChessStakesPreview?
    let blackStakes: ChessStakesPreview?
    let status: String
    let outcome: String?
    let winner: ChessColor?
    let termination: String?
    let initialFEN: String
    let currentFEN: String
    let turn: ChessColor
    let moves: [ChessOnlineMove]
    let effectiveWhiteRemainingMs: Int64
    let effectiveBlackRemainingMs: Int64
    let serverNowMs: Int64
    let drawOfferedBy: ChessColor?
    let rematchOfferedBy: String?
    let rematchMatchId: String?
    let canAbort: Bool
    let canClaimDraw: Bool
    let inCheck: Bool
    let viewerColor: ChessColor?

    var isFinished: Bool { status.lowercased() == "finished" }
    var isActive: Bool { !isFinished }

    func playerColor(forAccountId accountId: String?) -> ChessColor? {
        guard let accountId, !accountId.isEmpty else { return nil }
        if whiteAccountId == accountId { return .white }
        if blackAccountId == accountId { return .black }
        return nil
    }

    func formattedTermination() -> String {
        switch termination?.lowercased() {
        case "checkmate": return "Checkmate"
        case "stalemate": return "Stalemate"
        case "insufficient_material": return "Insufficient Material"
        case "fifty_move_rule": return "50-Move Rule"
        case "seventy_five_move_rule": return "75-Move Rule"
        case "threefold_repetition": return "Threefold Repetition"
        case "fivefold_repetition": return "Fivefold Repetition"
        case "timeout": return "Time Out"
        case "timeout_insufficient_material": return "Timeout vs Insufficient Material"
        case "resignation": return "Resignation"
        case "draw_agreement": return "Draw Agreed"
        case "aborted": return "Aborted (Unrated)"
        default: return isFinished ? "Match Finished" : "Live"
        }
    }

    init?(_ dict: [String: Any]) {
        guard let matchId = dict["match_id"] as? String, !matchId.isEmpty else { return nil }
        self.matchId = matchId
        self.pool = ChessRatingPool(rawValue: (dict["pool"] as? String ?? "blitz").lowercased()) ?? .blitz
        self.timeControlId = dict["time_control_id"] as? String ?? pool.defaultPreset.rawValue
        self.timeControlLabel = dict["time_control_label"] as? String ?? pool.defaultPreset.label
        self.initialMs = ChessArenaParsing.int64(dict["initial_ms"]) ?? 180_000
        self.incrementMs = ChessArenaParsing.int64(dict["increment_ms"]) ?? 0
        self.rated = dict["rated"] as? Bool ?? true
        self.whiteAccountId = dict["white_account_id"] as? String ?? ""
        self.blackAccountId = dict["black_account_id"] as? String ?? ""
        self.whiteName = dict["white_name"] as? String ?? "White"
        self.blackName = dict["black_name"] as? String ?? "Black"
        self.whiteRatingBefore = ChessArenaParsing.int(dict["white_rating_before"]) ?? 1500
        self.blackRatingBefore = ChessArenaParsing.int(dict["black_rating_before"]) ?? 1500
        self.whiteProvisional = dict["white_provisional"] as? Bool ?? true
        self.blackProvisional = dict["black_provisional"] as? Bool ?? true
        self.whiteRatingAfter = ChessArenaParsing.int(dict["white_rating_after"])
        self.blackRatingAfter = ChessArenaParsing.int(dict["black_rating_after"])
        self.whiteDelta = ChessArenaParsing.int(dict["white_delta"])
        self.blackDelta = ChessArenaParsing.int(dict["black_delta"])
        self.whiteStakes = ChessStakesPreview(dict["white_stakes"] as? [String: Any])
        self.blackStakes = ChessStakesPreview(dict["black_stakes"] as? [String: Any])
        self.status = dict["status"] as? String ?? "active"
        self.outcome = dict["outcome"] as? String
        if let w = (dict["winner"] as? String)?.lowercased() {
            self.winner = w == "white" ? .white : (w == "black" ? .black : nil)
        } else {
            self.winner = nil
        }
        self.termination = dict["termination"] as? String
        self.initialFEN = dict["initial_fen"] as? String ?? "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        self.currentFEN = dict["current_fen"] as? String ?? self.initialFEN
        self.turn = (dict["turn"] as? String)?.lowercased() == "black" ? .black : .white
        self.moves = (dict["moves"] as? [[String: Any]] ?? []).compactMap(ChessOnlineMove.init)
        self.effectiveWhiteRemainingMs = ChessArenaParsing.int64(dict["effective_white_remaining_ms"])
            ?? ChessArenaParsing.int64(dict["white_remaining_ms"]) ?? self.initialMs
        self.effectiveBlackRemainingMs = ChessArenaParsing.int64(dict["effective_black_remaining_ms"])
            ?? ChessArenaParsing.int64(dict["black_remaining_ms"]) ?? self.initialMs
        self.serverNowMs = ChessArenaParsing.int64(dict["server_now_ms"]) ?? Int64(Date().timeIntervalSince1970 * 1000)
        if let offered = (dict["draw_offered_by"] as? String)?.lowercased() {
            self.drawOfferedBy = offered == "white" ? .white : (offered == "black" ? .black : nil)
        } else {
            self.drawOfferedBy = nil
        }
        self.rematchOfferedBy = dict["rematch_offered_by"] as? String
        self.rematchMatchId = dict["rematch_match_id"] as? String
        self.canAbort = dict["can_abort"] as? Bool ?? (self.moves.count < 2 && self.status == "active")
        self.canClaimDraw = dict["can_claim_draw"] as? Bool ?? false
        self.inCheck = dict["in_check"] as? Bool ?? false
        if let vc = (dict["viewer_color"] as? String)?.lowercased() {
            self.viewerColor = vc == "white" ? .white : (vc == "black" ? .black : nil)
        } else {
            self.viewerColor = nil
        }
    }
}

struct ChessQueueState: Equatable {
    let state: String
    let waitMs: Int64
    let currentRatingWindow: Int?
    let poolQueuedPlayers: Int
    let activeMatch: ChessOnlineMatch?

    init(_ dict: [String: Any]) {
        self.state = (dict["state"] as? String ?? "idle").lowercased()
        self.waitMs = ChessArenaParsing.int64(dict["wait_ms"]) ?? 0
        self.currentRatingWindow = ChessArenaParsing.int(dict["current_rating_window"])
        self.poolQueuedPlayers = ChessArenaParsing.int(dict["pool_queued_players"]) ?? 0
        self.activeMatch = (dict["active_match"] as? [String: Any]).flatMap(ChessOnlineMatch.init)
    }
}

struct ChessChallengeInvite: Equatable {
    let code: String
    let creatorName: String
    let pool: ChessRatingPool
    let timeControlId: String
    let timeControlLabel: String
    let rated: Bool
    let expiresAtMs: Int64

    init?(_ dict: [String: Any]) {
        guard let code = dict["code"] as? String, !code.isEmpty else { return nil }
        self.code = code
        self.creatorName = dict["creator_name"] as? String ?? "Player"
        self.pool = ChessRatingPool(rawValue: (dict["pool"] as? String ?? "blitz").lowercased()) ?? .blitz
        self.timeControlId = dict["time_control_id"] as? String ?? pool.defaultPreset.rawValue
        self.timeControlLabel = dict["time_control_label"] as? String ?? pool.defaultPreset.label
        self.rated = dict["rated"] as? Bool ?? true
        self.expiresAtMs = ChessArenaParsing.int64(dict["expires_at_ms"]) ?? 0
    }
}

struct ChessPoolRating: Equatable {
    let pool: ChessRatingPool
    let rating: Int
    let rd: Int
    let provisional: Bool
    let league: ChessLeagueTier
    let peakRating: Int
    let games: Int
    let wins: Int
    let draws: Int
    let losses: Int
    let streak: Int
    let rank: Int?

    init?(_ dict: [String: Any]) {
        guard let poolStr = dict["pool"] as? String,
              let pool = ChessRatingPool(rawValue: poolStr.lowercased()) else { return nil }
        self.pool = pool
        let r = ChessArenaParsing.int(dict["rating"]) ?? 1500
        self.rating = r
        self.rd = ChessArenaParsing.int(dict["rd"]) ?? 350
        self.provisional = dict["provisional"] as? Bool ?? true
        self.league = (dict["league"] as? String).flatMap { ChessLeagueTier(rawValue: $0.lowercased()) }
            ?? ChessLeagueTier.from(rating: r)
        self.peakRating = ChessArenaParsing.int(dict["peak_rating"]) ?? r
        self.games = ChessArenaParsing.int(dict["games"]) ?? 0
        self.wins = ChessArenaParsing.int(dict["wins"]) ?? 0
        self.draws = ChessArenaParsing.int(dict["draws"]) ?? 0
        self.losses = ChessArenaParsing.int(dict["losses"]) ?? 0
        self.streak = ChessArenaParsing.int(dict["streak"]) ?? 0
        self.rank = ChessArenaParsing.int(dict["rank"])
    }
}

struct ChessLeaderboardRow: Equatable {
    let rank: Int
    let accountId: String
    let displayName: String
    let pool: ChessRatingPool
    let rating: Int
    let provisional: Bool
    let league: ChessLeagueTier
    let games: Int
    let wins: Int
    let draws: Int
    let losses: Int
    let streak: Int

    init?(_ dict: [String: Any]) {
        guard let accountId = dict["account_id"] as? String else { return nil }
        self.rank = ChessArenaParsing.int(dict["rank"]) ?? 0
        self.accountId = accountId
        self.displayName = dict["display_name"] as? String ?? "Player"
        self.pool = ChessRatingPool(rawValue: (dict["pool"] as? String ?? "blitz").lowercased()) ?? .blitz
        let r = ChessArenaParsing.int(dict["rating"]) ?? 1500
        self.rating = r
        self.provisional = dict["provisional"] as? Bool ?? true
        self.league = (dict["league"] as? String).flatMap { ChessLeagueTier(rawValue: $0.lowercased()) }
            ?? ChessLeagueTier.from(rating: r)
        self.games = ChessArenaParsing.int(dict["games"]) ?? 0
        self.wins = ChessArenaParsing.int(dict["wins"]) ?? 0
        self.draws = ChessArenaParsing.int(dict["draws"]) ?? 0
        self.losses = ChessArenaParsing.int(dict["losses"]) ?? 0
        self.streak = ChessArenaParsing.int(dict["streak"]) ?? 0
    }
}

struct ChessRatingHistoryItem: Equatable {
    let historyId: String
    let pool: ChessRatingPool
    let opponentName: String
    let ratingBefore: Int
    let ratingAfter: Int
    let delta: Int
    let outcome: String

    init?(_ dict: [String: Any]) {
        guard let historyId = dict["history_id"] as? String else { return nil }
        self.historyId = historyId
        self.pool = ChessRatingPool(rawValue: (dict["pool"] as? String ?? "blitz").lowercased()) ?? .blitz
        self.opponentName = dict["opponent_name"] as? String ?? "Opponent"
        self.ratingBefore = ChessArenaParsing.int(dict["rating_before"]) ?? 1500
        self.ratingAfter = ChessArenaParsing.int(dict["rating_after"]) ?? self.ratingBefore
        self.delta = ChessArenaParsing.int(dict["delta"]) ?? (self.ratingAfter - self.ratingBefore)
        self.outcome = (dict["outcome"] as? String ?? "").lowercased()
    }

    var formLetter: String {
        if outcome == "draw" { return "D" }
        if delta > 0 { return "W" }
        if delta < 0 { return "L" }
        return "D"
    }
}

struct ChessPlayerArenaProfile: Equatable {
    let accountId: String
    let displayName: String
    let overallRating: Int
    let overallLeague: ChessLeagueTier
    let totalGames: Int
    let totalWins: Int
    let totalDraws: Int
    let totalLosses: Int
    let pools: [ChessPoolRating]
    let activeMatch: ChessOnlineMatch?
    let queue: ChessQueueState?
    let activeChallenge: ChessChallengeInvite?
    let recentHistory: [ChessRatingHistoryItem]

    init?(_ dict: [String: Any]) {
        guard let accountId = dict["account_id"] as? String else { return nil }
        self.accountId = accountId
        self.displayName = dict["display_name"] as? String ?? "Player"
        let ov = ChessArenaParsing.int(dict["overall_rating"]) ?? 1500
        self.overallRating = ov
        self.overallLeague = (dict["overall_league"] as? String).flatMap { ChessLeagueTier(rawValue: $0.lowercased()) }
            ?? ChessLeagueTier.from(rating: ov)
        self.totalGames = ChessArenaParsing.int(dict["total_games"]) ?? 0
        self.totalWins = ChessArenaParsing.int(dict["total_wins"]) ?? 0
        self.totalDraws = ChessArenaParsing.int(dict["total_draws"]) ?? 0
        self.totalLosses = ChessArenaParsing.int(dict["total_losses"]) ?? 0
        self.pools = (dict["pools"] as? [[String: Any]] ?? []).compactMap(ChessPoolRating.init)
        self.activeMatch = (dict["active_match"] as? [String: Any]).flatMap(ChessOnlineMatch.init)
        self.queue = (dict["queue"] as? [String: Any]).map(ChessQueueState.init)
        self.activeChallenge = (dict["active_challenge"] as? [String: Any]).flatMap(ChessChallengeInvite.init)
        self.recentHistory = (dict["recent_history"] as? [[String: Any]] ?? []).compactMap(ChessRatingHistoryItem.init)
    }

    func rating(for pool: ChessRatingPool) -> ChessPoolRating? {
        pools.first { $0.pool == pool }
    }

    /// Formats the player's last 5 rated games in `pool` as a compact form strip, e.g. `Form W·W·D·L·W (+24)`.
    func recentFormSummary(for pool: ChessRatingPool) -> String? {
        let slice = Array(recentHistory.filter { $0.pool == pool }.prefix(5))
        guard !slice.isEmpty else { return nil }
        let letters = slice.map(\.formLetter).joined(separator: "·")
        let net = slice.reduce(0) { $0 + $1.delta }
        return "Form \(letters) (\(ChessArenaFormatting.signedDelta(net)))"
    }
}

enum ChessArenaParsing {
    static func int(_ raw: Any?) -> Int? {
        if let v = raw as? Int { return v }
        if let v = raw as? Int64 { return Int(v) }
        if let v = raw as? Double { return Int(v.rounded()) }
        if let v = raw as? NSNumber { return v.intValue }
        return nil
    }

    static func int64(_ raw: Any?) -> Int64? {
        if let v = raw as? Int64 { return v }
        if let v = raw as? Int { return Int64(v) }
        if let v = raw as? Double { return Int64(v.rounded()) }
        if let v = raw as? NSNumber { return v.int64Value }
        return nil
    }
}

enum ChessArenaFormatting {
    /// Industry-standard chess clock formatting: `MM:SS` above 20s, `0:SS.d` with tenths under 20s.
    static func formatClock(ms: Int64) -> String {
        let clamped = max(0, ms)
        if clamped < 20_000 {
            let secs = clamped / 1_000
            let tenths = (clamped % 1_000) / 100
            return String(format: "0:%02d.%d", secs, tenths)
        }
        let totalSecs = (clamped + 999) / 1_000
        let mins = totalSecs / 60
        let secs = totalSecs % 60
        return String(format: "%d:%02d", mins, secs)
    }

    static func signedDelta(_ delta: Int) -> String {
        delta > 0 ? "+\(delta)" : "\(delta)"
    }
}
