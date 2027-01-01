// [LAYER: PLUMBING]
import AppKit
import Foundation

/// Read-only formatter and event parser for `workspace-hygiene-v1` reports and auto-sweeper updates.
struct WorkspaceHygieneDetails {
    struct Candidate: Decodable {
        let relativePath: String
        let kind: String
        let sizeBytes: UInt64
        let fileCount: Int
        let ageSecs: UInt64
        let action: String
        let reason: String
        let sizeEstimated: Bool?
    }

    struct Report: Decodable {
        let workspaceRoot: String
        let mode: String
        let startedAtMs: Double
        let durationMs: UInt64
        let reclaimableBytes: UInt64
        let reclaimedBytes: UInt64
        let removedCount: Int
        let gitGcRan: Bool
        let gitLooseObjectsBefore: Int
        let gitBytesBefore: UInt64
        let gitBytesAfter: UInt64
        let casReconciled: Bool
        let diskFreeBytes: UInt64
        let diskTotalBytes: UInt64
        let diskPressure: String
        let walkBudgetReached: Bool
        let removedItems: [Candidate]
        let untouchedAdvisories: [Candidate]
        let skippedItems: [Candidate]
        let orphanProcessAdvisories: [String]
        let nextScheduledAtMs: Double
        let summary: String
    }

    let report: Report
    let enabled: Bool
    let intervalHours: Int
    let totalReclaimedBytes: UInt64
    let sweepCount: UInt64

    init?(_ data: [String: Any]) {
        guard let reportDict = data["report"] as? [String: Any],
              let encoded = try? JSONSerialization.data(withJSONObject: reportDict),
              encoded.count < 512_000,
              let decoded = try? JSONDecoder().decode(Report.self, from: encoded) else {
            return nil
        }
        self.report = decoded
        let status = data["status"] as? [String: Any]
        self.enabled = status?["enabled"] as? Bool ?? true
        let policy = status?["policy"] as? [String: Any]
        let intervalSecs = (policy?["intervalSecs"] as? Int) ?? 21_600
        self.intervalHours = max(1, intervalSecs / 3600)
        self.totalReclaimedBytes = (status?["totalReclaimedBytes"] as? NSNumber)?.uint64Value ?? decoded.reclaimedBytes
        self.sweepCount = (status?["sweepCount"] as? NSNumber)?.uint64Value ?? 0
    }

    static func formatBytes(_ bytes: UInt64) -> String {
        let kb = 1024.0
        let mb = kb * 1024.0
        let gb = mb * 1024.0
        let value = Double(bytes)
        if value >= gb { return String(format: "%.1f GB", value / gb) }
        if value >= 100.0 * mb { return String(format: "%.0f MB", value / mb) }
        if value >= mb { return String(format: "%.1f MB", value / mb) }
        if value >= kb { return String(format: "%.0f KB", value / kb) }
        return "\(bytes) B"
    }

    var observed: String {
        let scheduleLabel = enabled ? "Auto-Sweep ON (every \(intervalHours)h)" : "Auto-Sweep PAUSED"
        return "\(scheduleLabel) · Disk \(Self.formatBytes(report.diskFreeBytes)) free (\(report.diskPressure))"
    }

    var inlineActionTitles: [String] {
        [
            "Sweep Stale Caches (Safe)",
            "Deep Force Sweep (All Caches + git gc)",
            enabled ? "Pause Auto-Sweeper" : "Enable Auto-Sweeper",
            "Refresh Audit"
        ]
    }

    func noticeSummary(automatic: Bool) -> String? {
        if report.reclaimedBytes > 0 {
            let prefix = automatic ? "Auto-Sweeper" : "Workspace Sweeper"
            return "\(prefix) reclaimed \(Self.formatBytes(report.reclaimedBytes)) of stale build caches (git status clean)."
        }
        if report.gitGcRan {
            let saved = report.gitBytesBefore > report.gitBytesAfter ? report.gitBytesBefore - report.gitBytesAfter : 0
            let prefix = automatic ? "Auto-Sweeper" : "Workspace Sweeper"
            return "\(prefix) compacted .git objects (\(Self.formatBytes(saved)) saved)."
        }
        if report.diskPressure == "critical" || report.diskPressure == "high" {
            return "Low disk space (\(Self.formatBytes(report.diskFreeBytes)) free). Open Workspace Hygiene to sweep stale build caches."
        }
        return nil
    }

    var text: String {
        var sections = [String]()
        let scheduleState = enabled ? "Enabled (every \(intervalHours)h)" : "Paused"
        let nextLine: String
        if enabled && report.nextScheduledAtMs > 0 {
            nextLine = Date(timeIntervalSince1970: report.nextScheduledAtMs / 1000).formatted(date: .abbreviated, time: .shortened)
        } else {
            nextLine = enabled ? "On next idle window" : "Paused"
        }
        sections.append("Summary\n\(report.summary)")
        sections.append(
            "Auto-Sweeper Schedule\nStatus: \(scheduleState)\nNext scheduled check: \(nextLine)\nCompleted sweeps: \(sweepCount) · Lifetime reclaimed: \(Self.formatBytes(totalReclaimedBytes))\nDisk health: \(Self.formatBytes(report.diskFreeBytes)) free / \(Self.formatBytes(report.diskTotalBytes)) total (\(report.diskPressure))"
        )

        if !report.removedItems.isEmpty {
            let heading = report.mode == "audit" ? "Reclaimable Build Caches" : "Removed / Compacted"
            let rows = report.removedItems.map { item in
                let sizePrefix = item.sizeEstimated == true ? "~" : ""
                let tag = item.action == "prune_surgical"
                    ? " [Surgical warm prune]"
                    : item.kind == "stale_trash_recovery" ? " [Crash recovery]" : ""
                return "• \(item.relativePath) — \(sizePrefix)\(Self.formatBytes(item.sizeBytes))\(tag) (\(item.fileCount) files · \(item.reason))"
            }
            sections.append(heading + "\n" + rows.joined(separator: "\n"))
        }

        if report.gitGcRan {
            let saved = report.gitBytesBefore > report.gitBytesAfter ? report.gitBytesBefore - report.gitBytesAfter : 0
            sections.append(
                "Git Object Compaction\n.git/ compacted \(Self.formatBytes(report.gitBytesBefore)) → \(Self.formatBytes(report.gitBytesAfter)) (\(Self.formatBytes(saved)) saved; \(report.gitLooseObjectsBefore) loose objects packed)"
            )
        } else if report.gitLooseObjectsBefore > 0 {
            sections.append(
                "Git Object Health\n.git/ size: \(Self.formatBytes(report.gitBytesBefore)) (\(report.gitLooseObjectsBefore) loose objects)"
            )
        }

        if !report.untouchedAdvisories.isEmpty {
            let rows = report.untouchedAdvisories.map { item in
                "• \(item.relativePath) — \(Self.formatBytes(item.sizeBytes)) (\(item.reason))"
            }
            sections.append("Left Untouched (Protected)\n" + rows.joined(separator: "\n"))
        }

        if !report.skippedItems.isEmpty {
            let rows = report.skippedItems.map { item in
                "• \(item.relativePath) — \(Self.formatBytes(item.sizeBytes)) (\(item.reason))"
            }
            sections.append("Skipped (Active / Fresh / Tracked)\n" + rows.joined(separator: "\n"))
        }

        if !report.orphanProcessAdvisories.isEmpty {
            sections.append(
                "Long-Running Workspace Processes (Left Untouched)\n" + report.orphanProcessAdvisories.map { "• \($0)" }.joined(separator: "\n")
            )
        }

        sections.append(
            "Safety Guarantees\nThe Auto-Sweeper never deletes Git-tracked files, active compiler lockfiles, node_modules/, or local dev state. Use Workspace Actions (⌘⇧P) → Sweep Stale Build Caches Now or Toggle Auto-Sweeper Schedule."
        )
        return sections.joined(separator: "\n\n")
    }

    var attributedText: NSAttributedString {
        let contents = text
        let result = NSMutableAttributedString(string: contents, attributes: [.font: NSFont.systemFont(ofSize: 14), .foregroundColor: NSColor.labelColor])
        let headings = [
            "Summary", "Auto-Sweeper Schedule", "Reclaimable Build Caches", "Removed / Compacted",
            "Git Object Compaction", "Git Object Health", "Left Untouched (Protected)",
            "Skipped (Active / Fresh / Tracked)", "Long-Running Workspace Processes (Left Untouched)",
            "Safety Guarantees"
        ]
        for heading in headings {
            let range = (contents as NSString).range(of: heading + "\n")
            if range.location != NSNotFound {
                result.addAttribute(.font, value: NSFont.systemFont(ofSize: 14, weight: .semibold), range: range)
            }
        }
        return result
    }
}
