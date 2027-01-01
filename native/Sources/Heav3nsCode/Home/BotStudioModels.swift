// [LAYER: PLUMBING]
import Foundation

/// Top-level feature destinations in the left-hand navigation rail of the Native Studio Home.
enum HomeDestination: String, CaseIterable {
    case bots = "bots"
    case board = "board"
    case ide = "ide"
    case overlay = "overlay"

    /// Destinations exposed in the native app UI (Kanban is hidden from end users).
    static var visibleCases: [HomeDestination] {
        allCases.filter { $0 != .board }
    }

    var title: String {
        switch self {
        case .bots: return "MAJO"
        case .board: return "Kanban"
        case .ide: return "IDE"
        case .overlay: return "Overlay"
        }
    }

    var shortcutHint: String {
        switch self {
        case .bots: return "⌘1"
        case .board: return "⌘2"
        case .ide: return "⌘3"
        case .overlay: return "⌘4"
        }
    }

    var symbol: String {
        switch self {
        case .bots: return "bubble.left.and.bubble.right"
        case .board: return "rectangle.3.group"
        case .ide: return "chevron.left.forwardslash.chevron.right"
        case .overlay: return "sparkles.rectangle.stack"
        }
    }
}

enum StudioKanbanColumn: String, CaseIterable {
    case backlog = "backlog"
    case inProgress = "in_progress"
    case review = "review"
    case done = "done"

    var title: String {
        switch self {
        case .backlog: return "Queued"
        case .inProgress: return "In Progress"
        case .review: return "Review"
        case .done: return "Done"
        }
    }
}

struct StudioBotProfile: Equatable {
    let id: String
    let name: String
    let role: String
    let tier: String
    let reportsTo: String?
    let hiredBy: String?
    let avatarSymbol: String
    let accentHex: String
    let profileId: String
    let allowGuiControl: Bool
    let paused: Bool
    let skills: [String]
    let workspacePath: String?

    /// Built-in specialists and executive triad members that belong to MAJO's internal team
    /// rather than separate top-level bots in the left navigation rail.
    static let majoInternalTeamIds: Set<String> = [
        "project-manager",
        "arbiter",
        "general-operator",
        "code-architect",
        "desktop-automator",
        "editorial-director",
        "game-asset-creator",
        "game-director",
        "ops-watchdog",
        "looping-engineer"
    ]

    /// True when this profile is an internal subordinate/specialist managed inside MAJO's team.
    var isMajoInternalTeamMember: Bool {
        Self.majoInternalTeamIds.contains(id)
            || (id != "ceo-parent" && (reportsTo == "ceo-parent" || reportsTo == "project-manager"))
    }

    static let defaults: [StudioBotProfile] = [
        StudioBotProfile(
            id: "ceo-parent",
            name: "MAJO",
            role: "CEO & Executor of the World: designs strategy & team topology, delegates to PM, escalates only real user gates",
            tier: "ceo",
            reportsTo: nil,
            hiredBy: nil,
            avatarSymbol: "crown.fill",
            accentHex: "#F0AD92",
            profileId: "joyzoning-architect",
            allowGuiControl: true,
            paused: false,
            skills: ["executive-strategy", "delegation", "sovereign-docs"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "project-manager",
            name: "Project Manager",
            role: "Creator of Laws through Documentation: /docs codification, Project Ledger, Phases & tight write scope",
            tier: "pm",
            reportsTo: "ceo-parent",
            hiredBy: "ceo-parent",
            avatarSymbol: "list.bullet.clipboard.fill",
            accentHex: "#A89BF6",
            profileId: "joyzoning-architect",
            allowGuiControl: false,
            paused: false,
            skills: ["pm-handoffs", "sovereign-docs", "kanban"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "arbiter",
            name: "Arbiter",
            role: "Keeper of Truth · Disaster Recovery · Ledger Guardian · Rewind Chief · Undo Dungeon Master (arbiter.md)",
            tier: "arbiter",
            reportsTo: "ceo-parent",
            hiredBy: "ceo-parent",
            avatarSymbol: "scale.3d",
            accentHex: "#64D2FF",
            profileId: "strict-ci",
            allowGuiControl: false,
            paused: false,
            skills: ["trust-integrity", "pressure-cooker", "dogfood-qa", "meow-joy", "architecture-scaffolding"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "general-operator",
            name: "General Operator",
            role: "Everyday assistant, research, and cross-app workflows",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "sparkles",
            accentHex: "#F0AD92",
            profileId: "joyzoning-architect",
            allowGuiControl: true,
            paused: false,
            skills: ["research", "triage"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "code-architect",
            name: "Code Architect",
            role: "Engineering, architecture audits, tests, and PR prep",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "chevron.left.forwardslash.chevron.right",
            accentHex: "#6DD19C",
            profileId: "joyzoning-architect",
            allowGuiControl: false,
            paused: false,
            skills: ["joyzoning", "testing", "git"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "desktop-automator",
            name: "Desktop Automator",
            role: "Hands-free macOS GUI workflows with Human Override",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "macwindow.on.rectangle",
            accentHex: "#7FB2F0",
            profileId: "computer-use-operator",
            allowGuiControl: true,
            paused: false,
            skills: ["computer-use", "hands-free"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "editorial-director",
            name: "Editorial Director",
            role: "Creative Director: 6-pillar editorial sweep for taste, typography, book/manga geometry & visual pop",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "sparkles.rectangle.stack.fill",
            accentHex: "#E8B86D",
            profileId: "joyzoning-architect",
            allowGuiControl: false,
            paused: false,
            skills: ["editorial-typesetting-visuals", "book-compiler-typesetting", "sequential-visual-typesetting", "heav3ns-pass"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "game-director",
            name: "Game Director",
            role: "Creative Game Director: 8-pillar GDD Bible, MDA, SDT/Flow Psychology, Loops, Machinations Economy & Ergonomics",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "gamecontroller.fill",
            accentHex: "#A78BFA",
            profileId: "joyzoning-architect",
            allowGuiControl: false,
            paused: false,
            skills: ["game-director-design", "game-psychology-loops", "heav3ns-pass", "dogfood-qa"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "game-asset-creator",
            name: "Game Asset Creator",
            role: "Tandem Art & Audio Producer: xAI Native + Google Flow (flow.google.com) + Flow Music (flowmusic.app)",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "paintbrush.pointed.fill",
            accentHex: "#F472B6",
            profileId: "joyzoning-architect",
            allowGuiControl: true,
            paused: false,
            skills: ["game-asset-creator-pipeline", "game-director-design", "heav3ns-pass"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "ops-watchdog",
            name: "Ops Watchdog",
            role: "Scheduled routines, CI hygiene, queue & DR health",
            tier: "specialist",
            reportsTo: "project-manager",
            hiredBy: nil,
            avatarSymbol: "shield.lefthalf.filled",
            accentHex: "#F5B971",
            profileId: "strict-ci",
            allowGuiControl: false,
            paused: false,
            skills: ["ci-gate", "hygiene", "dr-scrub"],
            workspacePath: nil
        ),
        StudioBotProfile(
            id: "looping-engineer",
            name: "Looping Engineer",
            role: "Recursive Self-Refinement, Adversarial Verification & Convergence Gate",
            tier: "specialist",
            reportsTo: "ceo-parent",
            hiredBy: "system",
            avatarSymbol: "arrow.triangle.2.circlepath.circle.fill",
            accentHex: "#06B6D4",
            profileId: "default",
            allowGuiControl: false,
            paused: false,
            skills: ["recursive-engineering", "adversarial-verification", "convergence-gate", "trust-integrity", "meow-joy"],
            workspacePath: nil
        )
    ]

    init(
        id: String,
        name: String,
        role: String,
        tier: String = "specialist",
        reportsTo: String? = nil,
        hiredBy: String? = nil,
        avatarSymbol: String,
        accentHex: String,
        profileId: String,
        allowGuiControl: Bool,
        paused: Bool,
        skills: [String],
        workspacePath: String?
    ) {
        self.id = id
        self.name = name
        self.role = role
        self.tier = tier
        self.reportsTo = reportsTo
        self.hiredBy = hiredBy
        self.avatarSymbol = avatarSymbol
        self.accentHex = accentHex
        self.profileId = profileId
        self.allowGuiControl = allowGuiControl
        self.paused = paused
        self.skills = skills
        self.workspacePath = workspacePath
    }

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String, !id.isEmpty,
              let name = dict["name"] as? String, !name.isEmpty else { return nil }
        self.id = id
        self.name = name
        self.role = dict["role"] as? String ?? "Local shared-computer bot"
        self.tier = dict["tier"] as? String ?? "specialist"
        self.reportsTo = dict["reportsTo"] as? String
        self.hiredBy = dict["hiredBy"] as? String
        self.avatarSymbol = dict["avatarSymbol"] as? String ?? "cpu"
        self.accentHex = dict["accentHex"] as? String ?? "#F0AD92"
        self.profileId = dict["profileId"] as? String ?? "joyzoning-architect"
        self.allowGuiControl = dict["allowGuiControl"] as? Bool ?? false
        self.paused = dict["paused"] as? Bool ?? false
        self.skills = dict["skills"] as? [String] ?? []
        self.workspacePath = dict["workspacePath"] as? String
    }
}

struct StudioBotMessage: Equatable {
    let id: String
    let isUser: Bool
    let text: String
    let badge: String?
    let timestamp: Date
}

struct StudioResourceLock: Equatable {
    let resource: String
    let owner: String
    let expiresAtMs: Int64

    init?(_ dict: [String: Any]) {
        guard let resource = dict["resource"] as? String,
              let owner = dict["owner"] as? String else { return nil }
        self.resource = resource
        self.owner = owner
        self.expiresAtMs = (dict["expiresAtMs"] as? NSNumber)?.int64Value ?? 0
    }
}

struct StudioKanbanCard: Equatable {
    let id: String
    let botId: String
    let botName: String
    let title: String
    let column: StudioKanbanColumn
    let queueState: String
    let priority: Int
    let requiresGui: Bool
    let tags: [String]
    let pendingApprovalId: String?
    let summary: String?
    let lastError: String?
    let missionId: String?
    let phaseId: String?
    let milestoneId: String?
    let handedOffFromBotId: String?
    let ownedFiles: [String]
    let isArbiterGate: Bool

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String, !id.isEmpty,
              let title = dict["title"] as? String else { return nil }
        self.id = id
        self.botId = dict["botId"] as? String ?? "general-operator"
        self.botName = dict["botName"] as? String ?? self.botId
        self.title = title
        let rawCol = dict["column"] as? String ?? "backlog"
        self.column = StudioKanbanColumn(rawValue: rawCol) ?? .backlog
        self.queueState = dict["queueState"] as? String ?? "waiting"
        self.priority = (dict["priority"] as? NSNumber)?.intValue ?? 0
        self.requiresGui = dict["requiresGui"] as? Bool ?? false
        self.tags = dict["tags"] as? [String] ?? []
        self.pendingApprovalId = dict["pendingApprovalId"] as? String
        self.summary = dict["summary"] as? String
        self.lastError = dict["lastError"] as? String
        self.missionId = dict["missionId"] as? String
        self.phaseId = dict["phaseId"] as? String
        self.milestoneId = dict["milestoneId"] as? String
        self.handedOffFromBotId = dict["handedOffFromBotId"] as? String
        self.ownedFiles = dict["ownedFiles"] as? [String] ?? []
        self.isArbiterGate = dict["isArbiterGate"] as? Bool ?? false
    }
}

struct StudioKanbanSnapshot: Equatable {
    let revision: Int
    let total: Int
    let guiQueuePaused: Bool
    let humanOverrideActive: Bool
    let guiLockHolder: StudioResourceLock?
    let locks: [StudioResourceLock]
    let cards: [StudioKanbanCard]

    static let empty = StudioKanbanSnapshot(
        revision: 0,
        total: 0,
        guiQueuePaused: false,
        humanOverrideActive: false,
        guiLockHolder: nil,
        locks: [],
        cards: []
    )

    init(
        revision: Int,
        total: Int,
        guiQueuePaused: Bool,
        humanOverrideActive: Bool,
        guiLockHolder: StudioResourceLock?,
        locks: [StudioResourceLock],
        cards: [StudioKanbanCard]
    ) {
        self.revision = revision
        self.total = total
        self.guiQueuePaused = guiQueuePaused
        self.humanOverrideActive = humanOverrideActive
        self.guiLockHolder = guiLockHolder
        self.locks = locks
        self.cards = cards
    }

    init?(_ dict: [String: Any]) {
        guard let cardsRaw = dict["cards"] as? [[String: Any]] else { return nil }
        self.revision = (dict["revision"] as? NSNumber)?.intValue ?? 0
        self.total = (dict["total"] as? NSNumber)?.intValue ?? cardsRaw.count
        self.guiQueuePaused = dict["guiQueuePaused"] as? Bool ?? false
        self.humanOverrideActive = dict["humanOverrideActive"] as? Bool ?? false
        self.guiLockHolder = (dict["guiLockHolder"] as? [String: Any]).flatMap(StudioResourceLock.init)
        self.locks = (dict["locks"] as? [[String: Any]] ?? []).compactMap(StudioResourceLock.init)
        self.cards = cardsRaw.compactMap(StudioKanbanCard.init)
    }
}

struct StudioBlackboardContract: Equatable {
    let id: String
    let botId: String
    let category: String
    let title: String
    let summary: String
    let files: [String]
    let resolved: Bool

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String,
              let title = dict["title"] as? String else { return nil }
        self.id = id
        self.botId = dict["botId"] as? String ?? "studio-main"
        self.category = dict["category"] as? String ?? "architecture"
        self.title = title
        self.summary = dict["summary"] as? String ?? ""
        self.files = dict["files"] as? [String] ?? []
        self.resolved = dict["resolved"] as? Bool ?? false
    }
}

struct StudioBlackboardSnapshot: Equatable {
    let epoch: Int
    let codeMutationsSinceDocSync: Int
    let dirtyCodePaths: [String]
    let contracts: [StudioBlackboardContract]
    let activeLocks: [StudioResourceLock]

    static let empty = StudioBlackboardSnapshot(
        epoch: 0,
        codeMutationsSinceDocSync: 0,
        dirtyCodePaths: [],
        contracts: [],
        activeLocks: []
    )

    init(
        epoch: Int,
        codeMutationsSinceDocSync: Int,
        dirtyCodePaths: [String],
        contracts: [StudioBlackboardContract],
        activeLocks: [StudioResourceLock]
    ) {
        self.epoch = epoch
        self.codeMutationsSinceDocSync = codeMutationsSinceDocSync
        self.dirtyCodePaths = dirtyCodePaths
        self.contracts = contracts
        self.activeLocks = activeLocks
    }

    init?(_ dict: [String: Any]) {
        let bb = (dict["blackboard"] as? [String: Any]) ?? dict
        self.epoch = (bb["epoch"] as? NSNumber)?.intValue ?? 0
        self.codeMutationsSinceDocSync = (bb["codeMutationsSinceDocSync"] as? NSNumber)?.intValue
            ?? (dict["codeMutationsSinceDocSync"] as? NSNumber)?.intValue ?? 0
        self.dirtyCodePaths = (bb["dirtyCodePaths"] as? [String])
            ?? (dict["dirtyCodePaths"] as? [String]) ?? []
        self.contracts = (bb["contracts"] as? [[String: Any]] ?? []).compactMap(StudioBlackboardContract.init)
        self.activeLocks = (dict["activeLocks"] as? [[String: Any]] ?? []).compactMap(StudioResourceLock.init)
    }
}

struct StudioAutopilotEscalation: Equatable {
    let id: String
    let missionId: String
    let raisedByBotId: String
    let gateKind: String
    let title: String
    let detail: String
    let suggestedAction: String?
    let status: String

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String,
              let title = dict["title"] as? String else { return nil }
        self.id = id
        self.missionId = dict["missionId"] as? String ?? ""
        self.raisedByBotId = dict["raisedByBotId"] as? String ?? "ceo-parent"
        self.gateKind = dict["gateKind"] as? String ?? "ambiguous_requirement"
        self.title = title
        self.detail = dict["detail"] as? String ?? ""
        self.suggestedAction = dict["suggestedAction"] as? String
        self.status = dict["status"] as? String ?? "open"
    }
}

struct StudioHandoffLedgerEntry: Equatable {
    let id: String
    let targetBotId: String
    let title: String
    let status: String
    let docsDigest: String
    let ownedFiles: [String]
    let allowedZones: [String]
    let maxContextTokens: Int
    let scopeViolations: [String]

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String,
              let targetBotId = dict["targetBotId"] as? String else { return nil }
        self.id = id
        self.targetBotId = targetBotId
        self.title = dict["title"] as? String ?? "PM Handoff"
        self.status = dict["status"] as? String ?? "active"
        self.docsDigest = dict["docsDigest"] as? String ?? ""
        let scope = dict["scope"] as? [String: Any] ?? [:]
        self.ownedFiles = scope["ownedFiles"] as? [String] ?? []
        self.allowedZones = scope["allowedZones"] as? [String] ?? []
        self.maxContextTokens = (scope["maxContextTokens"] as? NSNumber)?.intValue ?? 12000
        self.scopeViolations = dict["scopeViolations"] as? [String] ?? []
    }
}

struct StudioProjectMilestone: Equatable {
    let id: String
    let title: String
    let status: String
    let ownerBotId: String?

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String else { return nil }
        self.id = id
        self.title = dict["title"] as? String ?? id
        self.status = dict["status"] as? String ?? "pending"
        self.ownerBotId = dict["ownerBotId"] as? String
    }
}

struct StudioProjectPhase: Equatable {
    let id: String
    let index: Int
    let title: String
    let status: String
    let passNumber: Int
    let maxPasses: Int
    let contextBudgetTokens: Int
    let allocatedContextTokens: Int
    let milestones: [StudioProjectMilestone]

    var completedMilestones: Int {
        milestones.filter { $0.status == "completed" || $0.status == "skipped" }.count
    }

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String else { return nil }
        self.id = id
        self.index = (dict["index"] as? NSNumber)?.intValue ?? 1
        self.title = dict["title"] as? String ?? id
        self.status = dict["status"] as? String ?? "pending"
        self.passNumber = (dict["passNumber"] as? NSNumber)?.intValue ?? 0
        self.maxPasses = (dict["maxPasses"] as? NSNumber)?.intValue ?? 3
        self.contextBudgetTokens = (dict["contextBudgetTokens"] as? NSNumber)?.intValue ?? 64000
        self.allocatedContextTokens = (dict["allocatedContextTokens"] as? NSNumber)?.intValue ?? 0
        self.milestones = (dict["milestones"] as? [[String: Any]] ?? []).compactMap(StudioProjectMilestone.init)
    }
}

struct StudioProjectPhasePlan: Equatable {
    let planId: String
    let autoRollEnabled: Bool
    let totalRolls: Int
    let phases: [StudioProjectPhase]

    var activePhase: StudioProjectPhase? {
        phases.first { $0.status == "active" || $0.status == "verifying" } ?? phases.last
    }

    init?(_ dict: [String: Any]) {
        guard let planId = dict["planId"] as? String else { return nil }
        self.planId = planId
        self.autoRollEnabled = dict["autoRollEnabled"] as? Bool ?? true
        self.totalRolls = (dict["totalRolls"] as? NSNumber)?.intValue ?? 0
        self.phases = (dict["phases"] as? [[String: Any]] ?? []).compactMap(StudioProjectPhase.init)
    }
}

struct StudioArbiterState: Equatable {
    let openingStatus: String
    let closingStatus: String
    let remediationCycles: Int
    let maxRemediationCycles: Int
    let arbiterDoctrineDetected: Bool
    let closingMeowJoyClean: Bool
    let closingDogfoodQaPassed: Bool
    let closingVerificationLevel: Int

    init?(_ dict: [String: Any]) {
        guard dict["openingStatus"] != nil || dict["closingStatus"] != nil else { return nil }
        self.openingStatus = dict["openingStatus"] as? String ?? "pending"
        self.closingStatus = dict["closingStatus"] as? String ?? "pending"
        self.remediationCycles = (dict["remediationCycles"] as? NSNumber)?.intValue ?? 0
        self.maxRemediationCycles = (dict["maxRemediationCycles"] as? NSNumber)?.intValue ?? 2
        self.arbiterDoctrineDetected = dict["arbiterDoctrineDetected"] as? Bool ?? false
        let closingRec = dict["closingRecord"] as? [String: Any]
        self.closingMeowJoyClean = closingRec?["meowJoyClean"] as? Bool ?? false
        self.closingDogfoodQaPassed = closingRec?["dogfoodQaPassed"] as? Bool ?? false
        self.closingVerificationLevel = (closingRec?["verificationLevel"] as? NSNumber)?.intValue ?? 0
    }
}

struct StudioAutopilotMission: Equatable {
    let id: String
    let objective: String
    let status: String
    let hiredBotIds: [String]
    let activeJobIds: [String]
    let completedJobIds: [String]
    let executiveSummary: String?
    let handoffLedger: [StudioHandoffLedgerEntry]
    let phasePlan: StudioProjectPhasePlan?
    let arbiterState: StudioArbiterState?

    var activeLedgerScopesCount: Int {
        handoffLedger.filter { $0.status == "active" }.count
    }

    var scopeViolationCount: Int {
        handoffLedger.reduce(0) { $0 + $1.scopeViolations.count }
    }

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String,
              let objective = dict["objective"] as? String else { return nil }
        self.id = id
        self.objective = objective
        self.status = dict["status"] as? String ?? "running"
        self.hiredBotIds = dict["hiredBotIds"] as? [String] ?? []
        self.activeJobIds = dict["activeJobIds"] as? [String] ?? []
        self.completedJobIds = dict["completedJobIds"] as? [String] ?? []
        self.executiveSummary = dict["executiveSummary"] as? String
        self.handoffLedger = (dict["handoffLedger"] as? [[String: Any]] ?? []).compactMap(StudioHandoffLedgerEntry.init)
        self.phasePlan = (dict["phasePlan"] as? [String: Any]).flatMap(StudioProjectPhasePlan.init)
        self.arbiterState = (dict["arbiterState"] as? [String: Any]).flatMap(StudioArbiterState.init)
    }
}

struct StudioAutopilotSnapshot: Equatable {
    let epoch: Int
    let activeMissionId: String?
    let missions: [StudioAutopilotMission]
    let escalations: [StudioAutopilotEscalation]

    static let empty = StudioAutopilotSnapshot(epoch: 0, activeMissionId: nil, missions: [], escalations: [])

    var activeMission: StudioAutopilotMission? {
        if let id = activeMissionId, let match = missions.first(where: { $0.id == id }) {
            return match
        }
        return missions.last
    }

    var openEscalations: [StudioAutopilotEscalation] {
        escalations.filter { $0.status == "open" }
    }

    init(epoch: Int, activeMissionId: String?, missions: [StudioAutopilotMission], escalations: [StudioAutopilotEscalation]) {
        self.epoch = epoch
        self.activeMissionId = activeMissionId
        self.missions = missions
        self.escalations = escalations
    }

    init?(_ dict: [String: Any]) {
        let ap = (dict["autopilot"] as? [String: Any]) ?? dict
        self.epoch = (ap["epoch"] as? NSNumber)?.intValue ?? 0
        self.activeMissionId = ap["activeMissionId"] as? String
        self.missions = (ap["missions"] as? [[String: Any]] ?? []).compactMap(StudioAutopilotMission.init)
        self.escalations = (ap["escalations"] as? [[String: Any]] ?? []).compactMap(StudioAutopilotEscalation.init)
    }
}

struct StudioFirewallBypassTicket: Equatable {
    let id: String
    let agentId: String
    let action: String
    let targetPreview: String
    let category: String
    let reason: String
    let bypassable: Bool
    let status: String

    init?(_ dict: [String: Any]) {
        guard let id = dict["id"] as? String,
              let agentId = dict["agentId"] as? String else { return nil }
        self.id = id
        self.agentId = agentId
        self.action = dict["action"] as? String ?? "EXECUTE_BASH"
        self.targetPreview = dict["targetPreview"] as? String ?? ""
        self.category = dict["category"] as? String ?? "unknown"
        self.reason = dict["reason"] as? String ?? ""
        self.bypassable = dict["bypassable"] as? Bool ?? true
        self.status = dict["status"] as? String ?? "pending_user_confirmation"
    }
}

struct StudioFirewallStatus: Equatable {
    let active: Bool
    let totalInspected: Int
    let blockedCount: Int
    let quarantinedCount: Int
    let antiCheatCatches: Int
    let prodDbCatches: Int
    let autoRewindsTriggered: Int
    let frozenBots: [String]
    let pendingBypasses: [StudioFirewallBypassTicket]
    let cacheHitCount: Int

    static let empty = StudioFirewallStatus(
        active: true,
        totalInspected: 0,
        blockedCount: 0,
        quarantinedCount: 0,
        antiCheatCatches: 0,
        prodDbCatches: 0,
        autoRewindsTriggered: 0,
        frozenBots: [],
        pendingBypasses: [],
        cacheHitCount: 0
    )

    init(
        active: Bool,
        totalInspected: Int,
        blockedCount: Int,
        quarantinedCount: Int,
        antiCheatCatches: Int,
        prodDbCatches: Int = 0,
        autoRewindsTriggered: Int = 0,
        frozenBots: [String] = [],
        pendingBypasses: [StudioFirewallBypassTicket] = [],
        cacheHitCount: Int
    ) {
        self.active = active
        self.totalInspected = totalInspected
        self.blockedCount = blockedCount
        self.quarantinedCount = quarantinedCount
        self.antiCheatCatches = antiCheatCatches
        self.prodDbCatches = prodDbCatches
        self.autoRewindsTriggered = autoRewindsTriggered
        self.frozenBots = frozenBots
        self.pendingBypasses = pendingBypasses
        self.cacheHitCount = cacheHitCount
    }

    init?(_ dict: [String: Any]) {
        guard dict["active"] != nil || dict["totalInspected"] != nil else { return nil }
        self.active = dict["active"] as? Bool ?? true
        self.totalInspected = (dict["totalInspected"] as? NSNumber)?.intValue ?? 0
        self.blockedCount = (dict["blockedCount"] as? NSNumber)?.intValue ?? 0
        self.quarantinedCount = (dict["quarantinedCount"] as? NSNumber)?.intValue ?? 0
        self.antiCheatCatches = (dict["antiCheatCatches"] as? NSNumber)?.intValue ?? 0
        self.prodDbCatches = (dict["prodDbCatches"] as? NSNumber)?.intValue ?? 0
        self.autoRewindsTriggered = (dict["autoRewindsTriggered"] as? NSNumber)?.intValue ?? 0
        self.frozenBots = dict["frozenBots"] as? [String] ?? []
        self.pendingBypasses = (dict["pendingBypasses"] as? [[String: Any]] ?? []).compactMap(StudioFirewallBypassTicket.init)
        self.cacheHitCount = (dict["cacheHitCount"] as? NSNumber)?.intValue ?? 0
    }
}
