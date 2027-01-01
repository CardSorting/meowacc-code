// [LAYER: INFRASTRUCTURE]
import AppKit
import Foundation

/// Sovereign client contract for the MEOW/ACC Pooled Chess ELO & Online Matchmaking Arena.
/// Injectable for deterministic offline UI & integration tests.
protocol IChessArenaClient: AnyObject {
    func fetchLeaderboard(pool: ChessRatingPool, includeProvisional: Bool, limit: Int, completion: @escaping (Result<[ChessLeaderboardRow], Error>) -> Void)
    func fetchMyProfile(completion: @escaping (Result<ChessPlayerArenaProfile, Error>) -> Void)
    func joinQueue(preset: ChessTimeControlPreset, minRatingDelta: Int, maxRatingDelta: Int, completion: @escaping (Result<ChessQueueState, Error>) -> Void)
    func pollQueueStatus(completion: @escaping (Result<ChessQueueState, Error>) -> Void)
    func cancelQueue(completion: @escaping (Result<Bool, Error>) -> Void)
    func fetchMatch(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func submitMove(matchId: String, uci: String, claimDraw: Bool, expectedPly: Int?, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func resign(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func abort(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func offerDraw(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func respondDraw(matchId: String, accept: Bool, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func claimTimeout(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func requestRematch(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func createChallenge(preset: ChessTimeControlPreset, rated: Bool, completion: @escaping (Result<ChessChallengeInvite, Error>) -> Void)
    func acceptChallenge(code: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void)
    func cancelChallenge(code: String, completion: @escaping (Result<Bool, Error>) -> Void)
    func openWebArena(pool: ChessRatingPool)
    func dispose()
}

/// Live MEOW/ACC Chess Arena adapter backed by `AccountClient` (`meowaccChess` JSON-RPC).
/// Keeps bearer credentials strictly inside the Rust `MeowAccAuthStore` subprocess.
final class MeowChessArenaClient: IChessArenaClient {
    private let accountClient: AccountClient
    private let disposeLock = NSLock()
    private var isDisposed = false

    init(accountClient: AccountClient = AccountClient()) {
        self.accountClient = accountClient
        self.accountClient.onBrowser = { [weak self] url in
            guard self?.checkDisposed() == false else { return }
            DispatchQueue.main.async {
                NSWorkspace.shared.open(url)
            }
        }
    }

    deinit { dispose() }

    private func checkDisposed() -> Bool {
        disposeLock.lock()
        defer { disposeLock.unlock() }
        return isDisposed
    }

    func dispose() {
        disposeLock.lock()
        let already = isDisposed
        isDisposed = true
        disposeLock.unlock()
        guard !already else { return }
        accountClient.onBrowser = nil
        accountClient.dispose()
    }

    private func call(
        action: String,
        extra: [String: Any] = [:],
        completion: @escaping (Result<[String: Any], Error>) -> Void
    ) {
        if checkDisposed() {
            DispatchQueue.main.async {
                completion(.failure(BridgeError.message("Chess arena client has been disposed.")))
            }
            return
        }
        var params = extra
        params["action"] = action
        accountClient.request("meowaccChess", params: params) { [weak self] result in
            guard self?.checkDisposed() == false else { return }
            DispatchQueue.main.async {
                guard self?.checkDisposed() == false else { return }
                completion(result)
            }
        }
    }

    func fetchLeaderboard(
        pool: ChessRatingPool,
        includeProvisional: Bool = true,
        limit: Int = 50,
        completion: @escaping (Result<[ChessLeaderboardRow], Error>) -> Void
    ) {
        call(
            action: "leaderboard",
            extra: ["pool": pool.rawValue, "includeProvisional": includeProvisional, "limit": limit]
        ) { result in
            switch result {
            case .success(let data):
                let rows = (data["entries"] as? [[String: Any]] ?? []).compactMap(ChessLeaderboardRow.init)
                completion(.success(rows))
            case .failure(let err):
                completion(.failure(err))
            }
        }
    }

    func fetchMyProfile(completion: @escaping (Result<ChessPlayerArenaProfile, Error>) -> Void) {
        call(action: "profile") { result in
            switch result {
            case .success(let data):
                if let profile = ChessPlayerArenaProfile(data) {
                    completion(.success(profile))
                } else {
                    completion(.failure(BridgeError.message("Invalid chess profile payload.")))
                }
            case .failure(let err):
                completion(.failure(err))
            }
        }
    }

    func joinQueue(
        preset: ChessTimeControlPreset,
        minRatingDelta: Int,
        maxRatingDelta: Int,
        completion: @escaping (Result<ChessQueueState, Error>) -> Void
    ) {
        call(
            action: "queueJoin",
            extra: [
                "pool": preset.pool.rawValue,
                "timeControl": preset.rawValue,
                "minRatingDelta": minRatingDelta,
                "maxRatingDelta": maxRatingDelta,
            ]
        ) { result in
            switch result {
            case .success(let data): completion(.success(ChessQueueState(data)))
            case .failure(let err): completion(.failure(err))
            }
        }
    }

    func pollQueueStatus(completion: @escaping (Result<ChessQueueState, Error>) -> Void) {
        call(action: "queueStatus") { result in
            switch result {
            case .success(let data): completion(.success(ChessQueueState(data)))
            case .failure(let err): completion(.failure(err))
            }
        }
    }

    func cancelQueue(completion: @escaping (Result<Bool, Error>) -> Void) {
        call(action: "queueCancel") { result in
            switch result {
            case .success(let data): completion(.success(data["cancelled"] as? Bool ?? true))
            case .failure(let err): completion(.failure(err))
            }
        }
    }

    func fetchMatch(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "matchGet", extra: ["matchId": matchId]) { Self.decodeMatch(result: $0, completion: completion) }
    }

    func submitMove(
        matchId: String,
        uci: String,
        claimDraw: Bool = false,
        expectedPly: Int? = nil,
        completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void
    ) {
        var extra: [String: Any] = ["matchId": matchId, "uci": uci, "claimDraw": claimDraw]
        if let expectedPly { extra["expectedPly"] = expectedPly }
        call(action: "move", extra: extra) {
            Self.decodeMatch(result: $0, completion: completion)
        }
    }

    func resign(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "resign", extra: ["matchId": matchId]) { Self.decodeMatch(result: $0, completion: completion) }
    }

    func abort(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "abort", extra: ["matchId": matchId]) { Self.decodeMatch(result: $0, completion: completion) }
    }

    func offerDraw(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "drawOffer", extra: ["matchId": matchId]) { Self.decodeMatch(result: $0, completion: completion) }
    }

    func respondDraw(
        matchId: String,
        accept: Bool,
        completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void
    ) {
        call(action: "drawRespond", extra: ["matchId": matchId, "accept": accept]) {
            Self.decodeMatch(result: $0, completion: completion)
        }
    }

    func claimTimeout(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "claimTimeout", extra: ["matchId": matchId]) { Self.decodeMatch(result: $0, completion: completion) }
    }

    func requestRematch(matchId: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "rematch", extra: ["matchId": matchId]) { Self.decodeMatch(result: $0, completion: completion) }
    }

    func createChallenge(
        preset: ChessTimeControlPreset,
        rated: Bool = true,
        completion: @escaping (Result<ChessChallengeInvite, Error>) -> Void
    ) {
        call(
            action: "challengeCreate",
            extra: ["pool": preset.pool.rawValue, "timeControl": preset.rawValue, "rated": rated]
        ) { result in
            switch result {
            case .success(let data):
                if let invite = ChessChallengeInvite(data) {
                    completion(.success(invite))
                } else {
                    completion(.failure(BridgeError.message("Invalid challenge invite payload.")))
                }
            case .failure(let err):
                completion(.failure(err))
            }
        }
    }

    func acceptChallenge(code: String, completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void) {
        call(action: "challengeAccept", extra: ["code": code.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()]) {
            Self.decodeMatch(result: $0, completion: completion)
        }
    }

    func cancelChallenge(code: String, completion: @escaping (Result<Bool, Error>) -> Void) {
        call(action: "challengeCancel", extra: ["code": code.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()]) { result in
            switch result {
            case .success(let data): completion(.success(data["cancelled"] as? Bool ?? true))
            case .failure(let err): completion(.failure(err))
            }
        }
    }

    func openWebArena(pool: ChessRatingPool) {
        call(action: "openArena", extra: ["pool": pool.rawValue]) { _ in }
    }

    private static func decodeMatch(
        result: Result<[String: Any], Error>,
        completion: @escaping (Result<ChessOnlineMatch, Error>) -> Void
    ) {
        switch result {
        case .success(let data):
            if let match = ChessOnlineMatch(data) {
                completion(.success(match))
            } else {
                completion(.failure(BridgeError.message("Invalid chess match payload.")))
            }
        case .failure(let err):
            completion(.failure(err))
        }
    }
}
