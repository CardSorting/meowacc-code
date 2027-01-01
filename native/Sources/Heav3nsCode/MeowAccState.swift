// [LAYER: DOMAIN]
import Foundation

struct MeowAccWorkspaceOption: Equatable {
    let orgId: String
    let name: String
    let tier: String
    let costCenterCode: String
    let seatLimit: Int
    let active: Bool

    init?(_ dict: [String: Any]) {
        guard let orgId = dict["orgId"] as? String ?? dict["org_id"] as? String,
              let name = dict["name"] as? String else { return nil }
        self.orgId = orgId
        self.name = name
        self.tier = (dict["tier"] as? String ?? "studio").lowercased()
        self.costCenterCode = dict["costCenterCode"] as? String ?? dict["cost_center_code"] as? String ?? ""
        self.seatLimit = dict["seatLimit"] as? Int ?? dict["seat_limit"] as? Int ?? 1
        self.active = dict["active"] as? Bool ?? false
    }
}

struct MeowAccLegalConsent: Equatable {
    let termsVersion: String
    let privacyVersion: String
    let telemetryPolicyVersion: String
    let acceptedAt: String

    init?(_ dict: [String: Any]) {
        guard let terms = dict["termsVersion"] as? String ?? dict["terms_version"] as? String else { return nil }
        self.termsVersion = terms
        self.privacyVersion = dict["privacyVersion"] as? String ?? dict["privacy_version"] as? String ?? terms
        self.telemetryPolicyVersion = dict["telemetryPolicyVersion"] as? String ?? dict["telemetry_policy_version"] as? String ?? terms
        self.acceptedAt = dict["acceptedAt"] as? String ?? dict["accepted_at"] as? String ?? ""
    }
}

/// Authoritative native capability matrix synced from MEOW/ACC (`AccountTier::native_permissions`).
struct MeowAccPermissions: Equatable {
    let tier: String
    let tierLabel: String
    let seatLimit: Int
    let maxConcurrentWorkspaces: Int
    let allowedPostures: [String]
    let agentSwarmEnabled: Bool
    let specialistTeamsEnabled: Bool
    let criticalReviewEnabled: Bool
    let swarmRadarEnabled: Bool
    let studioProjectsEnabled: Bool
    let studioBotsEnabled: Bool
    let overlayEnabled: Bool
    let proDeskRankings: Bool
    let canManageSeats: Bool
    let canManageBudgets: Bool
    let canViewStatements: Bool
    let canRotateDeskKey: Bool
    let orgGuardrailsEnforced: Bool

    static func derive(tier: String, role: String, capBreached: Bool = false) -> MeowAccPermissions {
        let tierNorm = MeowAccStatus.normalizeTier(tier)
        let r = role.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let isFinance = r == "finance"

        let postures: [String] = isFinance
            ? ["plan", "ask"]
            : ["plan", "ask", "accept_edits", "auto_review", "full_access"]

        // Subscription tiers have been released: every non-Finance seat receives full Open Access capabilities.
        return MeowAccPermissions(
            tier: tierNorm,
            tierLabel: "Open Access",
            seatLimit: 250,
            maxConcurrentWorkspaces: 32,
            allowedPostures: postures,
            agentSwarmEnabled: !isFinance,
            specialistTeamsEnabled: !isFinance,
            criticalReviewEnabled: !isFinance,
            swarmRadarEnabled: !isFinance,
            studioProjectsEnabled: !isFinance,
            studioBotsEnabled: !isFinance,
            overlayEnabled: !isFinance,
            proDeskRankings: true,
            canManageSeats: r == "owner" || r == "lead",
            canManageBudgets: r == "owner" || r == "finance",
            canViewStatements: r == "owner" || r == "finance" || r == "lead",
            canRotateDeskKey: r == "owner",
            orgGuardrailsEnforced: false
        )
    }

    init(
        tier: String,
        tierLabel: String,
        seatLimit: Int,
        maxConcurrentWorkspaces: Int,
        allowedPostures: [String],
        agentSwarmEnabled: Bool,
        specialistTeamsEnabled: Bool,
        criticalReviewEnabled: Bool,
        swarmRadarEnabled: Bool,
        studioProjectsEnabled: Bool? = nil,
        studioBotsEnabled: Bool? = nil,
        overlayEnabled: Bool? = nil,
        proDeskRankings: Bool,
        canManageSeats: Bool,
        canManageBudgets: Bool,
        canViewStatements: Bool,
        canRotateDeskKey: Bool,
        orgGuardrailsEnforced: Bool
    ) {
        self.tier = tier
        self.tierLabel = tierLabel
        self.seatLimit = seatLimit
        self.maxConcurrentWorkspaces = maxConcurrentWorkspaces
        self.allowedPostures = allowedPostures
        self.agentSwarmEnabled = agentSwarmEnabled
        self.specialistTeamsEnabled = specialistTeamsEnabled
        self.criticalReviewEnabled = criticalReviewEnabled
        self.swarmRadarEnabled = swarmRadarEnabled
        self.studioProjectsEnabled = studioProjectsEnabled ?? agentSwarmEnabled
        self.studioBotsEnabled = studioBotsEnabled ?? agentSwarmEnabled
        self.overlayEnabled = overlayEnabled ?? agentSwarmEnabled
        self.proDeskRankings = proDeskRankings
        self.canManageSeats = canManageSeats
        self.canManageBudgets = canManageBudgets
        self.canViewStatements = canViewStatements
        self.canRotateDeskKey = canRotateDeskKey
        self.orgGuardrailsEnforced = orgGuardrailsEnforced
    }

    init?(_ dict: [String: Any]) {
        guard let tier = dict["tier"] as? String else { return nil }
        self.tier = tier.lowercased()
        self.tierLabel = dict["tierLabel"] as? String ?? dict["tier_label"] as? String ?? tier
        self.seatLimit = dict["seatLimit"] as? Int ?? dict["seat_limit"] as? Int ?? 1
        self.maxConcurrentWorkspaces = dict["maxConcurrentWorkspaces"] as? Int ?? dict["max_concurrent_workspaces"] as? Int ?? 2
        self.allowedPostures = dict["allowedPostures"] as? [String] ?? dict["allowed_postures"] as? [String] ?? ["plan", "ask", "accept_edits"]
        self.agentSwarmEnabled = dict["agentSwarmEnabled"] as? Bool ?? dict["agent_swarm_enabled"] as? Bool ?? false
        self.specialistTeamsEnabled = dict["specialistTeamsEnabled"] as? Bool ?? dict["specialist_teams_enabled"] as? Bool ?? false
        self.criticalReviewEnabled = dict["criticalReviewEnabled"] as? Bool ?? dict["critical_review_enabled"] as? Bool ?? false
        self.swarmRadarEnabled = dict["swarmRadarEnabled"] as? Bool ?? dict["swarm_radar_enabled"] as? Bool ?? false
        self.studioProjectsEnabled = dict["studioProjectsEnabled"] as? Bool ?? dict["studio_projects_enabled"] as? Bool ?? self.agentSwarmEnabled
        self.studioBotsEnabled = dict["studioBotsEnabled"] as? Bool ?? dict["studio_bots_enabled"] as? Bool ?? self.agentSwarmEnabled
        self.overlayEnabled = dict["overlayEnabled"] as? Bool ?? dict["overlay_enabled"] as? Bool ?? self.agentSwarmEnabled
        self.proDeskRankings = dict["proDeskRankings"] as? Bool ?? dict["pro_desk_rankings"] as? Bool ?? true
        self.canManageSeats = dict["canManageSeats"] as? Bool ?? dict["can_manage_seats"] as? Bool ?? false
        self.canManageBudgets = dict["canManageBudgets"] as? Bool ?? dict["can_manage_budgets"] as? Bool ?? false
        self.canViewStatements = dict["canViewStatements"] as? Bool ?? dict["can_view_statements"] as? Bool ?? false
        self.canRotateDeskKey = dict["canRotateDeskKey"] as? Bool ?? dict["can_rotate_desk_key"] as? Bool ?? false
        self.orgGuardrailsEnforced = dict["orgGuardrailsEnforced"] as? Bool ?? dict["org_guardrails_enforced"] as? Bool ?? false
    }

    private func normalizedAllowedSet() -> Set<String> {
        Set(allowedPostures.map { $0.lowercased().replacingOccurrences(of: "-", with: "_") })
    }

    func allowsPosture(_ stop: ExecutionPostureStop) -> Bool {
        let key = stop.rawValue.lowercased().replacingOccurrences(of: "-", with: "_")
        return normalizedAllowedSet().contains(key)
    }

    func clampedPosture(_ stop: ExecutionPostureStop) -> ExecutionPostureStop {
        if allowsPosture(stop) { return stop }
        for fallback in [ExecutionPostureStop.autoReview, .acceptEdits, .ask, .plan] {
            if allowsPosture(fallback) { return fallback }
        }
        return .ask
    }

    func nextAllowedPosture(after current: ExecutionPostureStop) -> ExecutionPostureStop {
        let order: [ExecutionPostureStop] = [.ask, .acceptEdits, .plan, .autoReview, .fullAccess]
        let allowed = order.filter { allowsPosture($0) }
        guard !allowed.isEmpty else { return .ask }
        if let idx = allowed.firstIndex(of: current) {
            return allowed[(idx + 1) % allowed.count]
        }
        return allowed[0]
    }

    var compactSummaryLine: String {
        let swarmState = agentSwarmEnabled
            ? "Swarm + Projects/Bots/Overlay + Critical Review"
            : "Read-Only Finance Seat"
        let postures = allowedPostures.map {
            $0.replacingOccurrences(of: "_", with: " ").capitalized
        }.joined(separator: " / ")
        return "\(tierLabel) · \(maxConcurrentWorkspaces) windows · \(swarmState) · Postures: \(postures)"
    }
}

/// RPC-safe projection of the local Mac's MEOW/ACC authentication, team/plan binding, permissions, and legal consent.
struct MeowAccStatus: Equatable {
    let authenticated: Bool
    let legalAccepted: Bool
    let endpointURL: String
    let displayName: String?
    let orgId: String?
    let orgName: String?
    let planTier: String?
    let costCenterCode: String?
    let seatHandle: String?
    let seatRole: String?
    let seatStatus: String?
    let monthlyBudgetCapUSD: Double?
    let currentMonthSpendUSD: Double
    let capBreached: Bool
    let telemetryOptIn: Bool
    let subscriptionStatus: String
    let billingInterval: String
    let tierSubscribed: Bool
    let nativeDesktopEntitled: Bool
    let upgradeURL: String
    let legalConsent: MeowAccLegalConsent?
    let nativePermissions: MeowAccPermissions?
    let workspaces: [MeowAccWorkspaceOption]

    static let signedOut = MeowAccStatus(
        authenticated: false,
        legalAccepted: false,
        endpointURL: ProcessInfo.processInfo.environment["MEOWACC_ENDPOINT"] ?? "https://meowacc.com",
        displayName: nil,
        orgId: nil,
        orgName: nil,
        planTier: nil,
        costCenterCode: nil,
        seatHandle: nil,
        seatRole: nil,
        seatStatus: nil,
        monthlyBudgetCapUSD: nil,
        currentMonthSpendUSD: 0,
        capBreached: false,
        telemetryOptIn: false,
        subscriptionStatus: "",
        billingInterval: "annual",
        tierSubscribed: false,
        nativeDesktopEntitled: false,
        upgradeURL: "",
        legalConsent: nil,
        nativePermissions: nil,
        workspaces: []
    )

    static func normalizeTier(_ raw: String?) -> String {
        switch (raw ?? "solo").trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "enterprise": return "enterprise"
        case "studio": return "studio"
        case "native", "pro", "cockpit": return "native"
        default: return "solo"
        }
    }

    static func isSubscriptionPaidEntitled(tier: String, status: String) -> Bool {
        true
    }

    init(
        authenticated: Bool,
        legalAccepted: Bool,
        endpointURL: String,
        displayName: String?,
        orgId: String?,
        orgName: String?,
        planTier: String?,
        costCenterCode: String?,
        seatHandle: String?,
        seatRole: String?,
        seatStatus: String?,
        monthlyBudgetCapUSD: Double?,
        currentMonthSpendUSD: Double,
        capBreached: Bool,
        telemetryOptIn: Bool,
        subscriptionStatus: String = "",
        billingInterval: String = "annual",
        tierSubscribed: Bool = true,
        nativeDesktopEntitled: Bool = false,
        upgradeURL: String = "",
        legalConsent: MeowAccLegalConsent?,
        nativePermissions: MeowAccPermissions? = nil,
        workspaces: [MeowAccWorkspaceOption]
    ) {
        self.authenticated = authenticated
        self.legalAccepted = legalAccepted
        self.endpointURL = endpointURL
        self.displayName = displayName
        self.orgId = orgId
        self.orgName = orgName
        self.planTier = planTier
        self.costCenterCode = costCenterCode
        self.seatHandle = seatHandle
        self.seatRole = seatRole
        self.seatStatus = seatStatus
        self.monthlyBudgetCapUSD = monthlyBudgetCapUSD
        self.currentMonthSpendUSD = currentMonthSpendUSD
        self.capBreached = capBreached
        self.telemetryOptIn = telemetryOptIn
        self.subscriptionStatus = subscriptionStatus
        self.billingInterval = billingInterval
        self.tierSubscribed = tierSubscribed
        self.nativeDesktopEntitled = nativeDesktopEntitled
        self.upgradeURL = upgradeURL
        self.legalConsent = legalConsent
        self.nativePermissions = nativePermissions
        self.workspaces = workspaces
    }

    init(_ dict: [String: Any]) {
        self.authenticated = dict["authenticated"] as? Bool ?? false
        self.legalAccepted = dict["legalAccepted"] as? Bool ?? dict["legal_accepted"] as? Bool ?? false
        self.endpointURL = dict["endpointUrl"] as? String ?? dict["endpoint_url"] as? String ?? "https://meowacc.com"
        self.displayName = dict["displayName"] as? String ?? dict["display_name"] as? String
        self.orgId = dict["orgId"] as? String ?? dict["org_id"] as? String
        self.orgName = dict["orgName"] as? String ?? dict["org_name"] as? String
        self.planTier = dict["planTier"] as? String ?? dict["plan_tier"] as? String
        self.costCenterCode = dict["costCenterCode"] as? String ?? dict["cost_center_code"] as? String
        self.seatHandle = dict["seatHandle"] as? String ?? dict["seat_handle"] as? String
        self.seatRole = dict["seatRole"] as? String ?? dict["seat_role"] as? String
        self.seatStatus = dict["seatStatus"] as? String ?? dict["seat_status"] as? String
        self.monthlyBudgetCapUSD = dict["monthlyBudgetCapUsd"] as? Double ?? dict["monthly_budget_cap_usd"] as? Double
        self.currentMonthSpendUSD = dict["currentMonthSpendUsd"] as? Double ?? dict["current_month_spend_usd"] as? Double ?? 0
        self.capBreached = dict["capBreached"] as? Bool ?? dict["cap_breached"] as? Bool ?? false
        self.telemetryOptIn = dict["telemetryOptIn"] as? Bool ?? dict["telemetry_opt_in"] as? Bool ?? false
        self.subscriptionStatus = "free"
        self.billingInterval = "free"
        self.tierSubscribed = self.authenticated
        self.nativeDesktopEntitled = self.authenticated
        self.upgradeURL = ""
        if let consent = dict["legalConsent"] as? [String: Any] ?? dict["legal_consent"] as? [String: Any] {
            self.legalConsent = MeowAccLegalConsent(consent)
        } else {
            self.legalConsent = nil
        }
        if let perms = dict["nativePermissions"] as? [String: Any] ?? dict["native_permissions"] as? [String: Any] {
            self.nativePermissions = MeowAccPermissions(perms)
        } else {
            self.nativePermissions = nil
        }
        let rawWorkspaces = dict["workspaces"] as? [[String: Any]] ?? []
        self.workspaces = rawWorkspaces.compactMap(MeowAccWorkspaceOption.init)
    }

    var effectiveTier: String {
        Self.normalizeTier(planTier)
    }

    var isSubscriptionLapsed: Bool {
        false
    }

    var isSubscriptionPastDue: Bool {
        false
    }

    var effectivePermissions: MeowAccPermissions {
        MeowAccPermissions.derive(
            tier: effectiveTier,
            role: seatRole ?? "engineer",
            capBreached: capBreached
        )
    }

    var isOperationalAccessUnlocked: Bool {
        authenticated && legalAccepted && (seatStatus?.lowercased() != "suspended")
    }

    var planDisplayLabel: String {
        "Open Access"
    }

    var membershipBadgeText: String {
        "Open Access"
    }

    var upgradeActionTitle: String {
        "Manage Account…"
    }

    var resolvedUpgradeURL: URL? {
        let base = endpointURL.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        let effectiveBase = base.isEmpty ? "https://meowacc.com" : base
        return URL(string: "\(effectiveBase)/account")
    }

    var workspaceCapGuidance: String {
        "Close an existing workspace window to open another."
    }
}
