// [LAYER: PLUMBING]
import Foundation

/// Lifecycle stage of a seamless in-chat Studio Project managed by MAJO Team Builder.
enum StudioProjectStage: String, Equatable {
    case deliberating = "deliberating"
    case proposed = "proposed"
    case executing = "executing"
    case completed = "completed"
    case archived = "archived"

    var displayLabel: String {
        switch self {
        case .deliberating: return "Scoping"
        case .proposed: return "Ready to Launch"
        case .executing: return "Active"
        case .completed: return "Done"
        case .archived: return "Archived"
        }
    }
}

/// Bespoke specialist proposed or staffed for a specific Studio Project.
struct StudioProjectTeamMember: Equatable {
    let id: String
    let name: String
    let role: String
    let skills: [String]

    init(id: String, name: String, role: String, skills: [String] = []) {
        self.id = id
        self.name = name
        self.role = role
        self.skills = skills
    }

    init?(_ dict: [String: Any]) {
        guard let name = dict["name"] as? String, !name.isEmpty else { return nil }
        self.id = dict["id"] as? String ?? name.lowercased().replacingOccurrences(of: " ", with: "-")
        self.name = name
        self.role = dict["role"] as? String ?? "Project specialist"
        self.skills = dict["skills"] as? [String] ?? []
    }
}

/// Self-contained Studio Project record synced from the Rust runtime (`projects.*`).
struct StudioProjectRecord: Equatable {
    let id: String
    let title: String
    let phase: StudioProjectStage
    let brief: String
    let proposedTeam: [StudioProjectTeamMember]
    let workspacePath: String
    let missionId: String?
    let threadKey: String
    let autoPromoted: Bool
    let createdAtMs: Int64
    let updatedAtMs: Int64

    init(
        id: String,
        title: String,
        phase: StudioProjectStage,
        brief: String = "",
        proposedTeam: [StudioProjectTeamMember] = [],
        workspacePath: String = "",
        missionId: String? = nil,
        threadKey: String? = nil,
        autoPromoted: Bool = false,
        createdAtMs: Int64 = 0,
        updatedAtMs: Int64 = 0
    ) {
        self.id = id
        self.title = title
        self.phase = phase
        self.brief = brief
        self.proposedTeam = proposedTeam
        self.workspacePath = workspacePath
        self.missionId = missionId
        self.threadKey = threadKey ?? "project-\(id)-lead"
        self.autoPromoted = autoPromoted
        self.createdAtMs = createdAtMs
        self.updatedAtMs = updatedAtMs
    }

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String, !id.isEmpty,
              let title = dict["title"] as? String, !title.isEmpty else { return nil }
        self.id = id
        self.title = title
        self.phase = StudioProjectStage(rawValue: dict["phase"] as? String ?? "deliberating") ?? .deliberating
        self.brief = dict["brief"] as? String ?? ""
        self.proposedTeam = (dict["proposedTeam"] as? [[String: Any]] ?? []).compactMap(StudioProjectTeamMember.init)
        self.workspacePath = dict["workspacePath"] as? String ?? ""
        self.missionId = dict["missionId"] as? String
        self.threadKey = dict["threadKey"] as? String ?? "project-\(id)-lead"
        self.autoPromoted = dict["autoPromoted"] as? Bool ?? false
        self.createdAtMs = (dict["createdAtMs"] as? NSNumber)?.int64Value ?? 0
        self.updatedAtMs = (dict["updatedAtMs"] as? NSNumber)?.int64Value ?? 0
    }

    /// 1–2 letter uppercase monogram for the Discord-style left-rail Project server icon.
    var serverMonogram: String {
        let words = title
            .split { !$0.isLetter && !$0.isNumber }
            .map(String.init)
            .filter { !$0.isEmpty }
        if words.count >= 2 {
            let a = words[0].prefix(1)
            let b = words[1].prefix(1)
            return "\(a)\(b)".uppercased()
        }
        if let first = words.first {
            return String(first.prefix(2)).uppercased()
        }
        return "PR"
    }

    /// Deterministic muted dark-studio server icon palette color keyed by stable project id.
    var serverAccentHex: String {
        let palette = [
            "#D97757", // Terracotta
            "#4A9D7C", // Jade Mint
            "#5B86D6", // Studio Cobalt
            "#8A76D6", // Iris Violet
            "#D49A4A", // Warm Amber
            "#C96B84", // Dusty Rose
            "#3F999E"  // Deep Teal
        ]
        var hash: UInt64 = 14_695_981_039_346_656_037
        for b in id.utf8 {
            hash ^= UInt64(b)
            hash = hash &* 1_099_511_628_211
        }
        return palette[Int(hash % UInt64(palette.count))]
    }
}

/// Durable touchless Direct Chat session record synced from `direct.*`.
struct StudioDirectChatSession: Equatable {
    let id: String
    let title: String
    let threadKey: String
    let workspacePath: String
    let createdAtMs: Int64
    let updatedAtMs: Int64

    init(
        id: String,
        title: String,
        threadKey: String? = nil,
        workspacePath: String = "",
        createdAtMs: Int64 = 0,
        updatedAtMs: Int64 = 0
    ) {
        self.id = id
        self.title = title
        self.threadKey = threadKey ?? "direct-\(id)"
        self.workspacePath = workspacePath
        self.createdAtMs = createdAtMs
        self.updatedAtMs = updatedAtMs
    }

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String, !id.isEmpty,
              let title = dict["title"] as? String, !title.isEmpty else { return nil }
        self.id = id
        self.title = title
        self.threadKey = dict["threadKey"] as? String ?? "direct-\(id)"
        self.workspacePath = dict["workspacePath"] as? String ?? ""
        self.createdAtMs = (dict["createdAtMs"] as? NSNumber)?.int64Value ?? 0
        self.updatedAtMs = (dict["updatedAtMs"] as? NSNumber)?.int64Value ?? 0
    }
}

/// Summary of one user-visible file/folder inside a Direct Chat or Project deliverables directory.
struct StudioDeliverableFile: Equatable {
    let name: String
    let path: String
    let sizeBytes: UInt64
    let modifiedAtMs: UInt64
    let isDir: Bool

    init(name: String, path: String, sizeBytes: UInt64 = 0, modifiedAtMs: UInt64 = 0, isDir: Bool = false) {
        self.name = name
        self.path = path
        self.sizeBytes = sizeBytes
        self.modifiedAtMs = modifiedAtMs
        self.isDir = isDir
    }

    init?(_ dict: [String: Any]) {
        guard let name = dict["name"] as? String, !name.isEmpty,
              let path = dict["path"] as? String, !path.isEmpty else { return nil }
        self.name = name
        self.path = path
        self.sizeBytes = (dict["sizeBytes"] as? NSNumber)?.uint64Value ?? 0
        self.modifiedAtMs = (dict["modifiedAtMs"] as? NSNumber)?.uint64Value ?? 0
        self.isDir = dict["isDir"] as? Bool ?? false
    }

    var formattedDetail: String {
        if isDir { return "Folder" }
        if sizeBytes < 1024 { return "\(sizeBytes) B" }
        let kb = Double(sizeBytes) / 1024.0
        if kb < 1024.0 { return String(format: "%.1f KB", kb) }
        return String(format: "%.1f MB", kb / 1024.0)
    }
}
