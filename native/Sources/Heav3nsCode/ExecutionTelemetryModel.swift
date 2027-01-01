// [LAYER: PLUMBING]
import Foundation

/// Authoritative execution lifecycle state derived strictly from verified runtime telemetry.
/// Companion visuals and narratives are strictly subordinate to this model.
enum ExecutionLifecyclePhase: String, CaseIterable, Equatable, Codable {
    case created
    case queued
    case initializing
    case running
    case waiting
    case awaitingInput = "awaiting_input"
    case verifying
    case completed
    case failed
    case cancelled
    case interrupted
    case disconnected
    case unknown

    var displayLabel: String {
        switch self {
        case .created: return "Created"
        case .queued: return "Queued"
        case .initializing: return "Initializing"
        case .running: return "Running"
        case .waiting: return "Waiting on Provider"
        case .awaitingInput: return "Awaiting Input"
        case .verifying: return "Verifying"
        case .completed: return "Completed"
        case .failed: return "Failed"
        case .cancelled: return "Cancelled"
        case .interrupted: return "Interrupted"
        case .disconnected: return "Disconnected"
        case .unknown: return "Status Unknown"
        }
    }

    var symbolName: String {
        switch self {
        case .created: return "circle.dotted"
        case .queued: return "clock"
        case .initializing: return "power.circle"
        case .running: return "bolt.circle"
        case .waiting: return "antenna.radiowaves.left.and.right"
        case .awaitingInput: return "hand.raised.circle"
        case .verifying: return "checklist.checked"
        case .completed: return "checkmark.circle.fill"
        case .failed: return "exclamationmark.triangle.fill"
        case .cancelled: return "stop.circle"
        case .interrupted: return "pause.circle"
        case .disconnected: return "wifi.slash"
        case .unknown: return "questionmark.circle"
        }
    }

    var isLiveWork: Bool {
        switch self {
        case .initializing, .running, .waiting, .verifying: return true
        default: return false
        }
    }

    var isTerminal: Bool {
        switch self {
        case .completed, .failed, .cancelled, .interrupted: return true
        default: return false
        }
    }
}

/// Specific, verified execution activity that drives companion pose and narrative.
/// Never claims active work unless the runtime has established it.
enum ExecutionActivityKind: String, CaseIterable, Equatable, Codable {
    case idle
    case queued
    case initializing
    case inspecting
    case planning
    case implementing
    case testing
    case waitingExternal
    case awaitingInput
    case blocked
    case completed
    case failed
    case cancelled
    case disconnected
    case unknown

    var plainDescription: String {
        switch self {
        case .idle: return "Ready for your next instruction"
        case .queued: return "Queued behind active work"
        case .initializing: return "Preparing workspace context"
        case .inspecting: return "Inspecting workspace files"
        case .planning: return "Planning the next step"
        case .implementing: return "Applying workspace changes"
        case .testing: return "Running verification checks"
        case .waitingExternal: return "Waiting on external model response"
        case .awaitingInput: return "Paused for your review"
        case .blocked: return "Paused — assistance needed"
        case .completed: return "Completed cleanly"
        case .failed: return "Stopped with an error"
        case .cancelled: return "Stopped at your request"
        case .disconnected: return "Runtime disconnected"
        case .unknown: return "Execution state unconfirmed"
        }
    }

    /// True ONLY when the runtime has confirmed local or in-flight active work (excluding disconnected/unknown/waiting-on-user).
    var isConfirmedActiveWork: Bool {
        switch self {
        case .initializing, .inspecting, .planning, .implementing, .testing:
            return true
        default:
            return false
        }
    }
}

/// Honest, decomposed timing instrumentation. Never fabricates progress percentages
/// and never conflates queue time or external provider waits with local processing.
struct ExecutionTimingBreakdown: Equatable {
    let submittedAtMs: Double?
    let dispatchedAtMs: Double?
    let finishedAtMs: Double?
    let queueMs: Double?
    let processingMs: Double?
    let toolExecMs: Double?
    let externalWaitMs: Double?
    let approvalWaitMs: Double?
    let totalElapsedMs: Double?
    let timeSinceMeaningfulActivityMs: Double?

    static let empty = ExecutionTimingBreakdown(
        submittedAtMs: nil, dispatchedAtMs: nil, finishedAtMs: nil,
        queueMs: nil, processingMs: nil, toolExecMs: nil,
        externalWaitMs: nil, approvalWaitMs: nil,
        totalElapsedMs: nil, timeSinceMeaningfulActivityMs: nil
    )

    var hasRecordedTiming: Bool {
        totalElapsedMs != nil || queueMs != nil || externalWaitMs != nil || toolExecMs != nil
    }

    static func formatDuration(_ ms: Double) -> String {
        guard ms.isFinite && ms >= 0 else { return "—" }
        let seconds = ms / 1000.0
        if seconds < 1.0 { return "\(Int(ms.rounded()))ms" }
        if seconds < 60.0 { return String(format: "%.1fs", seconds) }
        let totalSecs = Int(seconds)
        let mins = totalSecs / 60
        let remSecs = totalSecs % 60
        if mins < 60 { return "\(mins)m \(remSecs)s" }
        let hours = mins / 60
        let remMins = mins % 60
        return "\(hours)h \(remMins)m"
    }

    /// Compact, truthful timing summary distinguishing waiting vs active tool execution.
    func compactSummary(phase: ExecutionLifecyclePhase) -> String {
        var parts = [String]()
        if let total = totalElapsedMs, total >= 0 {
            let prefix = phase.isTerminal ? "Total" : "Elapsed"
            parts.append("\(prefix) \(Self.formatDuration(total))")
        }
        if let q = queueMs, q >= 250 {
            parts.append("Queued \(Self.formatDuration(q))")
        }
        if let ext = externalWaitMs, ext >= 250 {
            parts.append("Provider wait \(Self.formatDuration(ext))")
        }
        if let tools = toolExecMs, tools >= 100 {
            parts.append("Tools \(Self.formatDuration(tools))")
        }
        if let approval = approvalWaitMs, approval >= 500 {
            parts.append("Review wait \(Self.formatDuration(approval))")
        }
        if phase.isLiveWork, let quiet = timeSinceMeaningfulActivityMs, quiet >= 15_000 {
            parts.append("Quiet \(Self.formatDuration(quiet))")
        }
        return parts.joined(separator: " · ")
    }

    /// Full timing breakdown for tooltips and expanded inspection.
    var detailedSummary: String {
        var lines = [String]()
        if let total = totalElapsedMs { lines.append("Total elapsed: \(Self.formatDuration(total))") }
        if let q = queueMs { lines.append("Queue wait: \(Self.formatDuration(q))") }
        if let proc = processingMs { lines.append("Local orchestration: \(Self.formatDuration(proc))") }
        if let tools = toolExecMs { lines.append("Tool execution: \(Self.formatDuration(tools))") }
        if let ext = externalWaitMs { lines.append("External provider wait: \(Self.formatDuration(ext))") }
        if let apr = approvalWaitMs, apr > 0 { lines.append("Approval wait: \(Self.formatDuration(apr))") }
        if let quiet = timeSinceMeaningfulActivityMs { lines.append("Since last recorded activity: \(Self.formatDuration(quiet))") }
        return lines.isEmpty ? "No timing recorded yet." : lines.joined(separator: "\n")
    }
}

/// Complete, read-only telemetry snapshot for a workspace or concurrent task.
struct ExecutionTelemetrySnapshot: Equatable {
    let workspaceID: String
    let workspaceName: String
    let runID: String?
    let instructionPreview: String
    let lifecyclePhase: ExecutionLifecyclePhase
    let activityKind: ExecutionActivityKind
    let timing: ExecutionTimingBreakdown
    let narrativeHeadline: String
    let narrativeSummary: String
    let technicalDetail: String
    let connected: Bool
    let queuedCount: Int
    let observedActivityCount: Int
    let completedChecksCount: Int
    let failedChecksCount: Int
    let requiresUserAttention: Bool
    let isUncertain: Bool

    static func idle(workspaceID: String, workspaceName: String, connected: Bool) -> ExecutionTelemetrySnapshot {
        ExecutionTelemetrySnapshot(
            workspaceID: workspaceID,
            workspaceName: workspaceName,
            runID: nil,
            instructionPreview: "",
            lifecyclePhase: connected ? .created : .disconnected,
            activityKind: connected ? .idle : .disconnected,
            timing: .empty,
            narrativeHeadline: connected ? "Ready in \(workspaceName)" : "Runtime disconnected",
            narrativeSummary: connected
                ? "Send an instruction when ready. Your companion will follow verified runtime progress."
                : "Connection to the local runtime is offline. Reconnect to inspect or submit work.",
            technicalDetail: connected ? "No active run in this conversation." : "Worker transport is not connected.",
            connected: connected,
            queuedCount: 0,
            observedActivityCount: 0,
            completedChecksCount: 0,
            failedChecksCount: 0,
            requiresUserAttention: false,
            isUncertain: !connected
        )
    }
}

/// Pure, deterministic telemetry projector. Never mutates runtime state and never fabricates progress.
enum ExecutionTelemetryProjector {
    static func project(
        workspaceID: String,
        workspaceName: String,
        runs: [[String: Any]],
        connected: Bool,
        pendingSubmission: Bool,
        cancelRequested: Bool,
        uncertainSubmission: Bool,
        hasApprovalRequest: Bool,
        nowMs: Double = Date().timeIntervalSince1970 * 1000
    ) -> ExecutionTelemetrySnapshot {
        let queuedCount = runs.filter { ($0["state"] as? String) == "queued" }.count

        if uncertainSubmission {
            return ExecutionTelemetrySnapshot(
                workspaceID: workspaceID,
                workspaceName: workspaceName,
                runID: nil,
                instructionPreview: "",
                lifecyclePhase: connected ? .unknown : .disconnected,
                activityKind: connected ? .unknown : .disconnected,
                timing: .empty,
                narrativeHeadline: "Confirming previous submission",
                narrativeSummary: connected
                    ? "Checking whether the runtime recorded your last instruction before accepting new work."
                    : "Runtime disconnected while checking submission status. Reconnect to reconcile.",
                technicalDetail: "Submission acceptance is unconfirmed; nothing is replayed automatically.",
                connected: connected,
                queuedCount: queuedCount,
                observedActivityCount: 0,
                completedChecksCount: 0,
                failedChecksCount: 0,
                requiresUserAttention: true,
                isUncertain: true
            )
        }

        if pendingSubmission {
            return ExecutionTelemetrySnapshot(
                workspaceID: workspaceID,
                workspaceName: workspaceName,
                runID: nil,
                instructionPreview: "",
                lifecyclePhase: .created,
                activityKind: .initializing,
                timing: .empty,
                narrativeHeadline: "Submitting instruction",
                narrativeSummary: "Handing your request to the local runtime.",
                technicalDetail: "Awaiting runtime acceptance frame.",
                connected: connected,
                queuedCount: queuedCount,
                observedActivityCount: 0,
                completedChecksCount: 0,
                failedChecksCount: 0,
                requiresUserAttention: false,
                isUncertain: false
            )
        }

        guard let run = WalkthroughProjection.preferredRun(in: runs, pinned: nil) else {
            return .idle(workspaceID: workspaceID, workspaceName: workspaceName, connected: connected)
        }

        let runID = run["id"] as? String
        let rawState = (run["state"] as? String ?? "unknown").lowercased()
        let rawText = (run["text"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let preview = rawText.count > 96 ? String(rawText.prefix(95)) + "…" : rawText
        let activities = WalkthroughProjection.activities(run)
        let observedCount = max(run["activityCount"] as? Int ?? activities.count, activities.count)
        let checks = activities.filter { $0.kind == .check || $0.phase == "verifying" }
        let completedChecks = checks.filter { $0.status == "completed" }.count
        let failedChecks = checks.filter { $0.isIssue }.count
        let latest = activities.filter { $0.isActive && $0.scope != "turn" }.max { $0.sequence < $1.sequence }
            ?? activities.max { $0.sequence < $1.sequence }

        let timing = extractTiming(run: run, activities: activities, rawState: rawState, nowMs: nowMs)

        let isRunLive = ["running", "cancelling", "awaiting_approval", "queued", "initializing"].contains(rawState)
        if !connected && isRunLive {
            return ExecutionTelemetrySnapshot(
                workspaceID: workspaceID,
                workspaceName: workspaceName,
                runID: runID,
                instructionPreview: preview,
                lifecyclePhase: .disconnected,
                activityKind: .disconnected,
                timing: timing,
                narrativeHeadline: "Connection lost",
                narrativeSummary: "Showing last recorded state. Reconnect to verify whether this task finished.",
                technicalDetail: latest.map { "Last observed: \($0.displayTitle)" } ?? "No activity was recorded before disconnect.",
                connected: false,
                queuedCount: queuedCount,
                observedActivityCount: observedCount,
                completedChecksCount: completedChecks,
                failedChecksCount: failedChecks,
                requiresUserAttention: true,
                isUncertain: true
            )
        }

        let (phase, kind, headline, summary, detail, attention) = classifyRun(
            rawState: rawState,
            run: run,
            latest: latest,
            activities: activities,
            cancelRequested: cancelRequested,
            hasApprovalRequest: hasApprovalRequest,
            timing: timing
        )

        return ExecutionTelemetrySnapshot(
            workspaceID: workspaceID,
            workspaceName: workspaceName,
            runID: runID,
            instructionPreview: preview,
            lifecyclePhase: phase,
            activityKind: kind,
            timing: timing,
            narrativeHeadline: headline,
            narrativeSummary: summary,
            technicalDetail: detail,
            connected: connected,
            queuedCount: queuedCount,
            observedActivityCount: observedCount,
            completedChecksCount: completedChecks,
            failedChecksCount: failedChecks,
            requiresUserAttention: attention,
            isUncertain: phase == .unknown || phase == .disconnected
        )
    }

    private static func positiveDouble(_ value: Any?) -> Double? {
        if let d = value as? Double, d.isFinite, d > 0 { return d }
        if let i = value as? Int, i > 0 { return Double(i) }
        if let n = value as? NSNumber {
            let d = n.doubleValue
            if d.isFinite && d > 0 { return d }
        }
        return nil
    }

    private static func nonNegativeDouble(_ value: Any?) -> Double? {
        if let d = value as? Double, d.isFinite, d >= 0 { return d }
        if let i = value as? Int, i >= 0 { return Double(i) }
        if let n = value as? NSNumber {
            let d = n.doubleValue
            if d.isFinite && d >= 0 { return d }
        }
        return nil
    }

    private static let maxPlausibleDurationMs: Double = 7 * 24 * 60 * 60 * 1000

    private static func normalizeEpochMs(_ raw: Double?, nowMs: Double) -> Double? {
        guard let v = raw, v.isFinite, v > 0 else { return nil }
        // Normalize 10-digit Unix seconds timestamps to milliseconds when nowMs is in ms.
        if v >= 1_000_000_000 && v < 10_000_000_000 && nowMs >= 100_000_000_000 {
            return v * 1000.0
        }
        return v
    }

    private static func plausibleDelta(from start: Double?, to end: Double) -> Double? {
        guard let start, end.isFinite, start.isFinite, end >= start else { return nil }
        let delta = end - start
        return delta <= maxPlausibleDurationMs ? delta : nil
    }

    private static func extractTiming(
        run: [String: Any],
        activities: [WalkthroughActivity],
        rawState: String,
        nowMs: Double
    ) -> ExecutionTimingBreakdown {
        let timingDict = run["timing"] as? [String: Any]
        let receipt = run["receipt"] as? [String: Any]
        let orch = receipt?["orchestration"] as? [String: Any]

        let submittedAt = normalizeEpochMs(
            positiveDouble(timingDict?["submittedAtMs"])
                ?? positiveDouble(run["submittedAt"])
                ?? positiveDouble(run["createdAt"]),
            nowMs: nowMs
        )
        let dispatchedAt = normalizeEpochMs(
            positiveDouble(timingDict?["dispatchedAtMs"])
                ?? positiveDouble(run["dispatchedAt"])
                ?? positiveDouble(run["startedAt"]),
            nowMs: nowMs
        )
        let finishedAt = normalizeEpochMs(
            positiveDouble(timingDict?["finishedAtMs"])
                ?? positiveDouble(run["finishedAt"]),
            nowMs: nowMs
        )

        let queueMs: Double?
        if let explicitQ = nonNegativeDouble(timingDict?["queueMs"]) ?? nonNegativeDouble(run["queueMs"]),
           explicitQ <= maxPlausibleDurationMs {
            queueMs = explicitQ
        } else if let sub = submittedAt, let disp = dispatchedAt {
            queueMs = plausibleDelta(from: sub, to: disp)
        } else if rawState == "queued", let sub = submittedAt {
            queueMs = plausibleDelta(from: sub, to: nowMs)
        } else {
            queueMs = nil
        }

        let processingMs = nonNegativeDouble(timingDict?["processingMs"])
            ?? nonNegativeDouble(orch?["orchestrationMs"])
        let toolExecMs: Double?
        if let explicitTools = nonNegativeDouble(timingDict?["toolExecMs"]) ?? nonNegativeDouble(orch?["toolExecMs"]) {
            toolExecMs = explicitTools
        } else {
            let sum = activities.filter { $0.scope != "turn" }.compactMap(\.elapsed).reduce(0, +)
            toolExecMs = sum > 0 ? sum : nil
        }
        let externalWaitMs = nonNegativeDouble(timingDict?["externalWaitMs"])
            ?? nonNegativeDouble(orch?["llmWaitMs"])
        let approvalWaitMs = nonNegativeDouble(timingDict?["approvalWaitMs"])
            ?? nonNegativeDouble(orch?["approvalWaitMs"])

        let totalElapsedMs: Double?
        if let explicitTotal = nonNegativeDouble(timingDict?["totalElapsedMs"]),
           finishedAt != nil,
           explicitTotal <= maxPlausibleDurationMs {
            totalElapsedMs = explicitTotal
        } else if let anchor = dispatchedAt ?? submittedAt {
            let end = finishedAt ?? nowMs
            totalElapsedMs = plausibleDelta(from: anchor, to: end)
        } else {
            totalElapsedMs = nil
        }

        let lastActTs = normalizeEpochMs(
            positiveDouble(timingDict?["lastMeaningfulActivityAtMs"])
                ?? positiveDouble(run["lastMeaningfulActivityAt"])
                ?? activities.map(\.timestamp).filter { $0 > 0 }.max()
                ?? dispatchedAt
                ?? submittedAt,
            nowMs: nowMs
        )

        let sinceActivity: Double?
        if let last = lastActTs {
            let end = finishedAt ?? nowMs
            sinceActivity = plausibleDelta(from: last, to: end)
        } else {
            sinceActivity = nil
        }

        return ExecutionTimingBreakdown(
            submittedAtMs: submittedAt,
            dispatchedAtMs: dispatchedAt,
            finishedAtMs: finishedAt,
            queueMs: queueMs,
            processingMs: processingMs,
            toolExecMs: toolExecMs,
            externalWaitMs: externalWaitMs,
            approvalWaitMs: approvalWaitMs,
            totalElapsedMs: totalElapsedMs,
            timeSinceMeaningfulActivityMs: sinceActivity
        )
    }

    private static func classifyRun(
        rawState: String,
        run: [String: Any],
        latest: WalkthroughActivity?,
        activities: [WalkthroughActivity],
        cancelRequested: Bool,
        hasApprovalRequest: Bool,
        timing: ExecutionTimingBreakdown
    ) -> (ExecutionLifecyclePhase, ExecutionActivityKind, String, String, String, Bool) {
        if hasApprovalRequest || rawState == "awaiting_approval" {
            let approval = run["approval"] as? [String: Any]
            let tool = approval?["tool"] as? String ?? "operation"
            let reason = approval?["reason"] as? String ?? "This action needs your explicit permission."
            return (.awaitingInput, .awaitingInput, "Review needed", "Paused before running \(tool). Allow or deny when ready.", reason, true)
        }

        if cancelRequested || rawState == "cancelling" {
            return (.cancelled, .cancelled, "Stopping safely", "Waiting for the runtime to confirm the stopping boundary.", "Existing workspace edits remain untouched.", false)
        }

        switch rawState {
        case "created":
            return (.created, .initializing, "Instruction recorded", "Accepted by the workspace runtime.", "Awaiting dispatch.", false)
        case "queued":
            return (.queued, .queued, "Queued up next", "Waiting for the current task to finish. No work has started yet.", "Queue order is preserved.", false)
        case "initializing":
            return (.initializing, .initializing, "Initializing workspace", "Preparing session context and snapshot state.", "No file mutations have started yet.", false)
        case "completed":
            let actionCount = activities.filter { $0.scope != "turn" }.count
            let summary = actionCount > 0
                ? "Finished cleanly after \(actionCount) recorded \(actionCount == 1 ? "action" : "actions"). Review changes before applying."
                : "Response ready in the conversation."
            return (.completed, .completed, "Completed", summary, timing.compactSummary(phase: .completed), false)
        case "failed":
            let errText = (run["error"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let detail = errText.isEmpty ? "Check Walkthrough or Run Details for the recorded failure." : String(errText.prefix(220))
            return (.failed, .failed, "Execution failed", "The run stopped with an error. Recorded work is preserved for inspection.", detail, true)
        case "cancelled":
            return (.cancelled, .cancelled, "Stopped", "Execution stopped cleanly. Existing edits are retained.", "Send a follow-up whenever you want to continue.", false)
        case "interrupted", "timed_out":
            return (.interrupted, .blocked, rawState == "timed_out" ? "Timed out" : "Interrupted", "The previous run did not finish. Recorded activity is preserved without auto-replay.", "Inspect the last checkpoint or continue explicitly.", true)
        case "running":
            return classifyLiveRunningActivity(latest: latest, activities: activities, timing: timing)
        default:
            return (.unknown, .unknown, "Status unconfirmed", "The runtime reported an unrecognized state (\(rawState)).", "Refresh or inspect Saved State for details.", true)
        }
    }

    private static func classifyLiveRunningActivity(
        latest: WalkthroughActivity?,
        activities: [WalkthroughActivity],
        timing: ExecutionTimingBreakdown
    ) -> (ExecutionLifecyclePhase, ExecutionActivityKind, String, String, String, Bool) {
        guard let latest else {
            let quietSec = Int((timing.timeSinceMeaningfulActivityMs ?? 0) / 1000)
            let summary = quietSec >= 3
                ? "Waiting \(quietSec)s for the first runtime event — not claiming active tool execution yet."
                : "Preparing execution environment and opening session."
            return (.initializing, .initializing, "Initializing", summary, "Awaiting first verified activity event.", false)
        }

        let phaseStr = latest.phase.lowercased()
        let op = latest.operation.lowercased()
        let tool = latest.tool.lowercased()
        let quietNote: String = {
            if let q = timing.timeSinceMeaningfulActivityMs, q >= 25_000 {
                return " (quiet for \(Int(q / 1000))s — waiting externally)"
            }
            return ""
        }()

        if phaseStr == "connecting" || (phaseStr == "thinking" && latest.source == "provider") {
            return (.waiting, .waitingExternal, "Waiting on provider", "Request sent to model provider; waiting for response stream\(quietNote).", latest.displayTitle, false)
        }
        if phaseStr == "verifying" || op == "verify" || ["workspace_check", "workspace_verification", "spider_check", "joy_check"].contains(tool) {
            return (.verifying, .testing, "Verifying changes", "\(latest.displayTitle)\(quietNote)", latest.detail.isEmpty ? "Running verification checks." : latest.detail, false)
        }
        if phaseStr == "planning" || phaseStr == "thinking" {
            return (.running, .planning, "Planning approach", "\(latest.displayTitle)\(quietNote)", latest.detail.isEmpty ? "Structuring tool calls and edits." : latest.detail, false)
        }
        if phaseStr == "inspecting" || op == "read" || op == "search"
            || ["read_file", "view_file", "list_dir", "grep_search", "find_files", "find_files_by_pattern"].contains(tool) {
            return (.running, .inspecting, "Inspecting workspace", "\(latest.displayTitle)\(quietNote)", latest.files.isEmpty ? latest.detail : latest.files.joined(separator: ", "), false)
        }
        if phaseStr == "writing" || op == "write" || op == "command"
            || ["edit_file", "write_file", "apply_patch", "replace_file_content", "run_command", "env_execute_command"].contains(tool) {
            return (.running, .implementing, "Implementing", "\(latest.displayTitle)\(quietNote)", latest.files.isEmpty ? latest.detail : latest.files.joined(separator: ", "), false)
        }
        if phaseStr == "responding" {
            return (.running, .implementing, "Drafting summary", "Compiling verified results for the conversation.", latest.displayTitle, false)
        }

        return (.running, .inspecting, latest.stage, "\(latest.displayTitle)\(quietNote)", latest.detail, false)
    }
}
