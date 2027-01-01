// [LAYER: UI]
import Foundation

/// Per-`(botId, streamLane)` continuity cursor for tamper-evident tenant bot streams (`G185`).
struct StudioTenantStreamCursor: Equatable {
    let botId: String
    let lane: String
    var lastSeq: UInt64
    var lastEntryHash: String
}

/// Deterministic validation verdict for an incoming `bot.threadUpdated` tenant stream envelope (`G185`).
enum StudioTenantStreamVerdict: Equatable {
    case accept(lane: String, seq: UInt64)
    case dropDuplicate(lane: String, seq: UInt64)
    case rejectCrossTenant(expectedBotId: String, actualBotId: String)
    case gapOrChainBreak(lane: String, afterSeq: UInt64, receivedSeq: UInt64, reason: String)
}

/// Client-side tenant stream continuity, deduplication, gap-detection, and hash-chain verifier (`G185`, `G186`).
@MainActor
final class StudioTenantStreamTracker {
    private var cursors: [String: StudioTenantStreamCursor] = [:]
    private(set) var duplicatesDropped: Int = 0
    private(set) var gapsDetected: Int = 0
    private(set) var chainMismatches: Int = 0
    private(set) var crossTenantRejections: Int = 0
    private(set) var reconnectRecoveries: Int = 0

    func cursorKey(botId: String, lane: String) -> String {
        "\(botId)|\(lane)"
    }

    func activeCursors() -> [StudioTenantStreamCursor] {
        Array(cursors.values).sorted { ($0.botId, $0.lane) < ($1.botId, $1.lane) }
    }

    func recordReconnectRecovery() {
        reconnectRecoveries += 1
    }

    /// Validates an incoming `bot.threadUpdated` payload against the bot's monotonic per-lane
    /// cryptographic stream cursor (`tenantStream` envelope).
    func validateIncoming(botId: String, payload: [String: Any]) -> StudioTenantStreamVerdict {
        let lane = (payload["streamLane"] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased() ?? "interactive"
        guard let env = payload["tenantStream"] as? [String: Any] else {
            return .accept(lane: lane, seq: 0)
        }
        let envBot = env["tenantBotId"] as? String ?? botId
        if envBot != botId {
            crossTenantRejections += 1
            return .rejectCrossTenant(expectedBotId: botId, actualBotId: envBot)
        }
        let envLane = (env["streamLane"] as? String)?.lowercased() ?? lane
        let seqNum = (env["streamSeq"] as? NSNumber)?.uint64Value ?? 0
        let prevHash = env["prevHash"] as? String ?? ""
        let entryHash = env["entryHash"] as? String ?? ""
        guard seqNum > 0 else {
            return .accept(lane: envLane, seq: 0)
        }

        let key = cursorKey(botId: botId, lane: envLane)
        if var existing = cursors[key] {
            if seqNum <= existing.lastSeq {
                duplicatesDropped += 1
                return .dropDuplicate(lane: envLane, seq: seqNum)
            }
            if seqNum > existing.lastSeq + 1 {
                let missedAfter = existing.lastSeq
                gapsDetected += 1
                existing.lastSeq = seqNum
                if !entryHash.isEmpty { existing.lastEntryHash = entryHash }
                cursors[key] = existing
                return .gapOrChainBreak(
                    lane: envLane,
                    afterSeq: missedAfter,
                    receivedSeq: seqNum,
                    reason: "stream_seq_gap"
                )
            }
            if !existing.lastEntryHash.isEmpty && !prevHash.isEmpty && prevHash != existing.lastEntryHash {
                let prevSeq = existing.lastSeq
                chainMismatches += 1
                existing.lastSeq = seqNum
                if !entryHash.isEmpty { existing.lastEntryHash = entryHash }
                cursors[key] = existing
                return .gapOrChainBreak(
                    lane: envLane,
                    afterSeq: prevSeq,
                    receivedSeq: seqNum,
                    reason: "prev_hash_mismatch"
                )
            }
            existing.lastSeq = seqNum
            if !entryHash.isEmpty { existing.lastEntryHash = entryHash }
            cursors[key] = existing
            return .accept(lane: envLane, seq: seqNum)
        }

        cursors[key] = StudioTenantStreamCursor(
            botId: botId,
            lane: envLane,
            lastSeq: seqNum,
            lastEntryHash: entryHash
        )
        return .accept(lane: envLane, seq: seqNum)
    }

    /// Synchronizes cursor state after an `orchestration.replayStream` response succeeds.
    func applyReplayResponse(botId: String, lane: String, response: [String: Any]) {
        let latestSeq = (response["latestSeq"] as? NSNumber)?.uint64Value ?? 0
        let latestHash = response["latestHash"] as? String ?? ""
        guard latestSeq > 0 else { return }
        let key = cursorKey(botId: botId, lane: lane)
        let current = cursors[key]
        if current == nil || latestSeq >= (current?.lastSeq ?? 0) {
            cursors[key] = StudioTenantStreamCursor(
                botId: botId,
                lane: lane,
                lastSeq: latestSeq,
                lastEntryHash: latestHash
            )
        }
    }

    func dispose() {
        cursors.removeAll()
    }
}

/// Bounded exponential-backoff supervisor policy preventing infinite crash-restart loops (`G191`).
struct StudioRuntimeRestartPolicy {
    static let maxConsecutiveRestarts = 5
    static let rollingWindowSeconds: TimeInterval = 60
    private(set) var crashTimestamps: [Date] = []
    private(set) var consecutiveFailures: Int = 0
    private(set) var circuitOpen: Bool = false

    mutating func recordHealthyConnect() {
        consecutiveFailures = 0
        circuitOpen = false
    }

    /// Records an unexpected worker exit and returns the backoff delay in seconds, or `nil`
    /// when the circuit breaker trips (`> 5` crashes within `60s`).
    mutating func nextRestartDelay(now: Date = Date()) -> TimeInterval? {
        crashTimestamps.removeAll { now.timeIntervalSince($0) > Self.rollingWindowSeconds }
        crashTimestamps.append(now)
        consecutiveFailures += 1
        if crashTimestamps.count > Self.maxConsecutiveRestarts {
            circuitOpen = true
            return nil
        }
        let exp = min(consecutiveFailures - 1, 4)
        return TimeInterval(1 << exp) // 1s, 2s, 4s, 8s, 16s
    }
}
