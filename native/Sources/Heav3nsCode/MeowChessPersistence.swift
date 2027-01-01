// [LAYER: INFRASTRUCTURE]
import Foundation

enum MeowChessMode: String, CaseIterable, Codable, Equatable {
    case vsCompanion = "vs_companion"
    case onlineRanked = "online_ranked"
    case puzzles = "puzzles"
    case localTwoPlayer = "local_2p"

    var label: String {
        switch self {
        case .vsCompanion: return "Play"
        case .onlineRanked: return "Online"
        case .puzzles: return "Puzzles"
        case .localTwoPlayer: return "2-Player"
        }
    }
}

enum ChessAchievementID: String, CaseIterable, Codable, Equatable, Hashable {
    case firstPawMate = "first_paw_mate"
    case castledFortress = "castled_fortress"
    case enPassantWhisker = "en_passant_whisker"
    case promotionCrown = "promotion_crown"
    case puzzlePouncer = "puzzle_pouncer"
    case cleanMatch = "clean_match"
    case atelierChallenger = "atelier_challenger"
    case multitaskingArchitect = "multitasking_architect"

    var title: String {
        switch self {
        case .firstPawMate: return "First Paw-Mate"
        case .castledFortress: return "Castled Fortress"
        case .enPassantWhisker: return "En Passant Whisker"
        case .promotionCrown: return "Crown Promotion"
        case .puzzlePouncer: return "Tactical Pouncer"
        case .cleanMatch: return "Clean Sheet"
        case .atelierChallenger: return "Atelier Challenger"
        case .multitaskingArchitect: return "Flow-State Architect"
        }
    }

    var detail: String {
        switch self {
        case .firstPawMate: return "Win your first game against a Meow/ACC companion."
        case .castledFortress: return "Castle your King to safety in a live match."
        case .enPassantWhisker: return "Execute a legal en passant capture."
        case .promotionCrown: return "Promote a pawn on the 8th (or 1st) rank."
        case .puzzlePouncer: return "Solve 3 verified tactical or endgame puzzles."
        case .cleanMatch: return "Complete a match with 80%+ deterministic accuracy."
        case .atelierChallenger: return "Defeat Haku (1620) or Kuroha (1800)."
        case .multitaskingArchitect: return "Win a match while an agent task ran in the workspace."
        }
    }
}

struct PersistedChessMatch: Codable, Equatable {
    var mode: MeowChessMode = .vsCompanion
    var initialFEN: String = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    var uciMoves: [String] = []
    var playerColorRaw: Int = 0
    var opponentCompanionRaw: String = CompanionID.kuroha.rawValue
    var savedAtEpochMs: Double = 0

    var playerColor: ChessColor { ChessColor(rawValue: playerColorRaw) ?? .white }
    var opponentCompanionID: CompanionID { CompanionID(rawValue: opponentCompanionRaw) ?? .kuroha }
}

struct ChessPlayerProfile: Codable, Equatable {
    var schemaVersion: Int = 1
    var gamesPlayed: Int = 0
    var wins: Int = 0
    var draws: Int = 0
    var losses: Int = 0
    var solvedPuzzleIDs: [String] = []
    var discoveredOpenings: [String] = []
    var unlockedAchievements: [String] = []
    var soundEnabled: Bool = true
    var ambientMotionEnabled: Bool = true
    var showCoordinates: Bool = true
    var showEvalBar: Bool = true
    var boardThemeRaw: Int = 0
    var activeMatch: PersistedChessMatch? = nil

    enum CodingKeys: String, CodingKey {
        case schemaVersion, gamesPlayed, wins, draws, losses, solvedPuzzleIDs, discoveredOpenings,
             unlockedAchievements, soundEnabled, ambientMotionEnabled, showCoordinates, showEvalBar,
             boardThemeRaw, activeMatch
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        schemaVersion = (try? c.decode(Int.self, forKey: .schemaVersion)) ?? 1
        gamesPlayed = (try? c.decode(Int.self, forKey: .gamesPlayed)) ?? 0
        wins = (try? c.decode(Int.self, forKey: .wins)) ?? 0
        draws = (try? c.decode(Int.self, forKey: .draws)) ?? 0
        losses = (try? c.decode(Int.self, forKey: .losses)) ?? 0
        solvedPuzzleIDs = (try? c.decode([String].self, forKey: .solvedPuzzleIDs)) ?? []
        discoveredOpenings = (try? c.decode([String].self, forKey: .discoveredOpenings)) ?? []
        unlockedAchievements = (try? c.decode([String].self, forKey: .unlockedAchievements)) ?? []
        soundEnabled = (try? c.decode(Bool.self, forKey: .soundEnabled)) ?? true
        ambientMotionEnabled = (try? c.decode(Bool.self, forKey: .ambientMotionEnabled)) ?? true
        showCoordinates = (try? c.decode(Bool.self, forKey: .showCoordinates)) ?? true
        showEvalBar = (try? c.decode(Bool.self, forKey: .showEvalBar)) ?? true
        boardThemeRaw = (try? c.decode(Int.self, forKey: .boardThemeRaw)) ?? 0
        activeMatch = try? c.decodeIfPresent(PersistedChessMatch.self, forKey: .activeMatch)
    }
}

extension Notification.Name {
    static let meowChessStateDidChange = Notification.Name("MeowAccChessStateDidChange")
}

/// Durable, crash-safe JSON persistence for Meow/ACC Chess game recovery, profile stats, and achievements.
/// Strictly isolated from agent execution state and repository data.
final class MeowChessPersistenceStore {
    static let shared = MeowChessPersistenceStore()

    private static let maxFileBytes = 512 * 1024
    private let storageURL: URL
    private let persist: Bool
    private(set) var profile: ChessPlayerProfile
    private(set) var lastPersistenceError: String?

    init(
        storageURL: URL? = nil,
        persist: Bool = !ProcessInfo.processInfo.arguments.contains("--integration-probe") && NSClassFromString("XCTestCase") == nil
    ) {
        self.persist = persist
        if let storageURL {
            self.storageURL = storageURL
        } else {
            let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support", isDirectory: true)
            self.storageURL = appSupport
                .appendingPathComponent("HEAV3NS-CODE", isDirectory: true)
                .appendingPathComponent("meowacc-chess-v1.json")
        }
        self.profile = ChessPlayerProfile()
        if persist {
            loadFromDisk()
        }
    }

    deinit { dispose() }

    func dispose() {
        // Explicit lifecycle hook per Joyzoning SPI-110
    }

    func update(_ mutate: (inout ChessPlayerProfile) -> Void) {
        mutate(&profile)
        saveToDisk()
        NotificationCenter.default.post(name: .meowChessStateDidChange, object: self)
    }

    func saveActiveMatch(
        mode: MeowChessMode,
        state: MeowChessState,
        playerColor: ChessColor,
        opponent: CompanionID
    ) {
        guard mode != .puzzles && mode != .onlineRanked else { return }
        let match = PersistedChessMatch(
            mode: mode,
            initialFEN: state.initialFEN,
            uciMoves: state.history.map(\.move.uciString),
            playerColorRaw: playerColor.rawValue,
            opponentCompanionRaw: opponent.rawValue,
            savedAtEpochMs: Date().timeIntervalSince1970 * 1000.0
        )
        update { $0.activeMatch = match }
    }

    func clearActiveMatch() {
        guard profile.activeMatch != nil else { return }
        update { $0.activeMatch = nil }
    }

    /// Replays a saved match into a verified `MeowChessState`, safely discarding corrupt or impossible move logs.
    func restoreActiveMatch() -> (match: PersistedChessMatch, state: MeowChessState)? {
        guard let saved = profile.activeMatch, !saved.uciMoves.isEmpty else { return nil }
        guard var replay = MeowChessState(fen: saved.initialFEN) else { return nil }
        for uci in saved.uciMoves {
            guard replay.makeUCIMove(uci) else { return nil }
        }
        guard !replay.status.isGameOver else { return nil }
        return (saved, replay)
    }

    @discardableResult
    func unlockAchievement(_ id: ChessAchievementID) -> Bool {
        guard !profile.unlockedAchievements.contains(id.rawValue) else { return false }
        update { $0.unlockedAchievements.append(id.rawValue) }
        return true
    }

    func recordOpening(_ opening: ChessOpeningMatch) {
        let key = "\(opening.eco) \(opening.name)"
        guard !profile.discoveredOpenings.contains(key) else { return }
        update {
            if $0.discoveredOpenings.count < 120 {
                $0.discoveredOpenings.append(key)
            }
        }
    }

    func recordPuzzleSolved(_ puzzleID: String) -> [ChessAchievementID] {
        var newlyUnlocked = [ChessAchievementID]()
        if !profile.solvedPuzzleIDs.contains(puzzleID) {
            update { $0.solvedPuzzleIDs.append(puzzleID) }
        }
        if profile.solvedPuzzleIDs.count >= 3, unlockAchievement(.puzzlePouncer) {
            newlyUnlocked.append(.puzzlePouncer)
        }
        return newlyUnlocked
    }

    func recordCompletedGame(
        won: Bool,
        draw: Bool,
        opponent: CompanionID,
        accuracyPercent: Int?,
        agentWasRunning: Bool
    ) -> [ChessAchievementID] {
        update {
            $0.gamesPlayed += 1
            if won { $0.wins += 1 }
            else if draw { $0.draws += 1 }
            else { $0.losses += 1 }
            $0.activeMatch = nil
        }
        var unlocked = [ChessAchievementID]()
        if won && unlockAchievement(.firstPawMate) { unlocked.append(.firstPawMate) }
        if won && (opponent == .haku || opponent == .kuroha) && unlockAchievement(.atelierChallenger) {
            unlocked.append(.atelierChallenger)
        }
        if won && agentWasRunning && unlockAchievement(.multitaskingArchitect) {
            unlocked.append(.multitaskingArchitect)
        }
        if let acc = accuracyPercent, acc >= 80 && unlockAchievement(.cleanMatch) {
            unlocked.append(.cleanMatch)
        }
        return unlocked
    }

    private func loadFromDisk() {
        guard FileManager.default.fileExists(atPath: storageURL.path) else { return }
        do {
            let attrs = try FileManager.default.attributesOfItem(atPath: storageURL.path)
            if let size = (attrs[.size] as? NSNumber)?.intValue, size > Self.maxFileBytes {
                lastPersistenceError = "Chess state file exceeded safety cap; using defaults."
                profile = ChessPlayerProfile()
                return
            }
            let data = try Data(contentsOf: storageURL)
            let decoded = try JSONDecoder().decode(ChessPlayerProfile.self, from: data)
            profile = decoded
            lastPersistenceError = nil
        } catch {
            lastPersistenceError = "Recovered from unreadable chess state: \(error.localizedDescription)"
            profile = ChessPlayerProfile()
        }
    }

    private func saveToDisk() {
        guard persist else { return }
        do {
            let dir = storageURL.deletingLastPathComponent()
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try encoder.encode(profile)
            guard data.count <= Self.maxFileBytes else {
                lastPersistenceError = "Chess state exceeded persistence cap."
                return
            }
            try data.write(to: storageURL, options: .atomic)
            lastPersistenceError = nil
        } catch {
            lastPersistenceError = "Could not persist chess state: \(error.localizedDescription)"
        }
    }
}
