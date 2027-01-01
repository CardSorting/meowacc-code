// [LAYER: INFRASTRUCTURE]
import AppKit
import XCTest
@testable import Heav3nsCode

@MainActor
final class MeowAccPermissionsTests: XCTestCase {
    override func tearDown() {
        MeowAccSession.shared.resetForTests()
        super.tearDown()
    }

    private func makeStatus(
        tier: String,
        role: String = "owner",
        capBreached: Bool = false,
        seatStatus: String = "active",
        explicitPermissions: MeowAccPermissions? = nil
    ) -> MeowAccStatus {
        MeowAccStatus(
            authenticated: true,
            legalAccepted: true,
            endpointURL: "http://127.0.0.1:8080",
            displayName: "Grace Hopper",
            orgId: "org_\(tier)",
            orgName: "Command \(tier.capitalized)",
            planTier: tier,
            costCenterCode: "GL-6420-AI",
            seatHandle: "grace-core",
            seatRole: role,
            seatStatus: seatStatus,
            monthlyBudgetCapUSD: 500,
            currentMonthSpendUSD: capBreached ? 512 : 48,
            capBreached: capBreached,
            telemetryOptIn: true,
            legalConsent: MeowAccLegalConsent([
                "termsVersion": "2026.12",
                "privacyVersion": "2026.12",
                "telemetryPolicyVersion": "2026.12",
                "acceptedAt": "2026-12-11T00:00:00Z"
            ]),
            nativePermissions: explicitPermissions,
            workspaces: []
        )
    }

    func testOpenAccessUnlocksAllTiersForNonFinanceUsers() {
        for tier in ["solo", "native", "studio", "enterprise"] {
            let perms = MeowAccPermissions.derive(tier: tier, role: "owner")
            XCTAssertEqual(perms.tierLabel, "Open Access")
            XCTAssertEqual(perms.seatLimit, 250)
            XCTAssertEqual(perms.maxConcurrentWorkspaces, 32)
            XCTAssertTrue(perms.agentSwarmEnabled)
            XCTAssertTrue(perms.specialistTeamsEnabled)
            XCTAssertTrue(perms.swarmRadarEnabled)
            XCTAssertTrue(perms.studioProjectsEnabled)
            XCTAssertTrue(perms.studioBotsEnabled)
            XCTAssertTrue(perms.overlayEnabled)
            XCTAssertTrue(perms.criticalReviewEnabled)
            XCTAssertTrue(perms.allowsPosture(.plan))
            XCTAssertTrue(perms.allowsPosture(.ask))
            XCTAssertTrue(perms.allowsPosture(.acceptEdits))
            XCTAssertTrue(perms.allowsPosture(.autoReview))
            XCTAssertTrue(perms.allowsPosture(.fullAccess))
            XCTAssertEqual(perms.clampedPosture(.fullAccess), .fullAccess)
            XCTAssertEqual(perms.nextAllowedPosture(after: .autoReview), .fullAccess)
        }
    }

    func testCapBreachIsAdvisoryOnlyAndFinanceRoleIsReadOnly() {
        let alerted = MeowAccPermissions.derive(tier: "solo", role: "owner", capBreached: true)
        XCTAssertTrue(alerted.allowsPosture(.fullAccess))
        XCTAssertTrue(alerted.allowsPosture(.autoReview))
        XCTAssertEqual(alerted.clampedPosture(.fullAccess), .fullAccess)
        XCTAssertFalse(alerted.orgGuardrailsEnforced)

        let finance = MeowAccPermissions.derive(tier: "enterprise", role: "finance", capBreached: false)
        XCTAssertFalse(finance.agentSwarmEnabled)
        XCTAssertFalse(finance.specialistTeamsEnabled)
        XCTAssertFalse(finance.swarmRadarEnabled)
        XCTAssertFalse(finance.criticalReviewEnabled)
        XCTAssertTrue(finance.canManageBudgets)
        XCTAssertTrue(finance.canViewStatements)
        XCTAssertFalse(finance.canManageSeats)
        XCTAssertTrue(finance.allowsPosture(.plan))
        XCTAssertTrue(finance.allowsPosture(.ask))
        XCTAssertFalse(finance.allowsPosture(.acceptEdits))
        XCTAssertEqual(finance.clampedPosture(.fullAccess), .ask)
        XCTAssertEqual(finance.nextAllowedPosture(after: .ask), .plan)
    }

    func testLiveSessionUnlocksAllCapabilitiesAndStillRespectsSeatSuspension() throws {
        let session = MeowAccSession.shared
        session.update(makeStatus(tier: "solo", role: "owner"))
        XCTAssertTrue(session.enforcementActive)
        XCTAssertTrue(session.canOpenAdditionalWorkspace(currentOpenCount: 31))
        XCTAssertFalse(session.canOpenAdditionalWorkspace(currentOpenCount: 32))
        XCTAssertTrue(session.canAccessAgentSwarm)
        XCTAssertTrue(session.canAccessProjects)
        XCTAssertTrue(session.canAccessBots)
        XCTAssertTrue(session.canAccessOverlay)
        XCTAssertTrue(session.canUseSwarmRadar)
        XCTAssertTrue(session.canRequestCriticalReview)
        XCTAssertEqual(session.clampedPosture(.fullAccess), .fullAccess)

        _ = NSApplication.shared
        let suite = "MeowAccPermissionsTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }

        let launcher = LauncherWindow(
            library: ProjectLibrary(defaults: defaults),
            defaults: defaults,
            initialMeowStatus: makeStatus(tier: "solo", role: "owner")
        )
        defer { launcher.dispose(); launcher.window?.close() }
        XCTAssertTrue(launcher.isOperationalAccessUnlocked)

        // Live seat suspension still locks operational access (auth enforcement preserved)
        MeowAccSession.shared.update(makeStatus(tier: "solo", role: "owner", seatStatus: "suspended"))
        XCTAssertFalse(launcher.isOperationalAccessUnlocked)
    }

    func testWorkspaceWindowReactivelyClampsPostureOnFinanceRoleOnly() throws {
        _ = NSApplication.shared
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("meow-perms-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        MeowAccSession.shared.update(makeStatus(tier: "solo", role: "owner", capBreached: false))
        let workspace = WorkspaceWindow(folder: tmp)
        defer { workspace.dispose(); workspace.window?.close() }

        workspace.applyPosture(.fullAccess, syncRemote: false)
        XCTAssertEqual(workspace.activePosture, .fullAccess)

        MeowAccSession.shared.update(makeStatus(tier: "solo", role: "owner", capBreached: true))
        XCTAssertEqual(workspace.activePosture, .fullAccess)

        MeowAccSession.shared.update(makeStatus(tier: "solo", role: "finance", capBreached: false))
        XCTAssertEqual(workspace.activePosture, .ask)
    }

    func testOpenAccessStatusBadgesAndAccountURL() {
        let status = MeowAccStatus([
            "authenticated": true,
            "legal_accepted": true,
            "endpoint_url": "https://meowacc.com",
            "plan_tier": "solo",
            "seat_role": "owner",
            "seat_status": "active",
            "subscription_status": "canceled",
            "tier_subscribed": false
        ])
        XCTAssertFalse(status.isSubscriptionLapsed)
        XCTAssertFalse(status.isSubscriptionPastDue)
        XCTAssertEqual(status.planDisplayLabel, "Open Access")
        XCTAssertEqual(status.membershipBadgeText, "Open Access")
        XCTAssertEqual(status.upgradeActionTitle, "Manage Account…")
        XCTAssertEqual(status.resolvedUpgradeURL?.absoluteString, "https://meowacc.com/account")
        XCTAssertTrue(status.effectivePermissions.agentSwarmEnabled)
        XCTAssertEqual(status.effectivePermissions.maxConcurrentWorkspaces, 32)
    }

    func testOperationalGateOnboardingHasNoPlanPaywallCards() {
        _ = NSApplication.shared
        let gate = OperationalGateView(defaultEndpoint: "https://meowacc.com")
        XCTAssertTrue(gate.planCards.isEmpty)
        XCTAssertTrue(gate.checkoutRecoveryButton.isHidden)
        XCTAssertTrue(gate.switchToClassicButton.isHidden)

        gate.setError("Invalid email or password.")
        XCTAssertTrue(gate.checkoutRecoveryButton.isHidden)
        XCTAssertTrue(gate.switchToClassicButton.isHidden)
    }

    func testHomeTopBarAndWorkspacePillShowOpenAccessAndUpdateInPlace() throws {
        _ = NSApplication.shared
        let suite = "MeowAccPermissionsTests.PlanPill.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        func views(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(views) }

        let launcher = LauncherWindow(
            library: ProjectLibrary(defaults: defaults),
            defaults: defaults,
            initialMeowStatus: makeStatus(tier: "solo", role: "owner")
        )
        defer { launcher.dispose(); launcher.window?.close() }
        XCTAssertEqual(launcher.studioHomeBuildCount, 1)
        let launcherViews = views(try XCTUnwrap(launcher.window?.contentView))
        let topBarPill = try XCTUnwrap(launcherViews.first { $0.identifier?.rawValue == "topbar.planPill" } as? NSButton)
        XCTAssertFalse(topBarPill.isHidden)
        XCTAssertEqual(topBarPill.title, "Open Access")

        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("meow-pill-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        MeowAccSession.shared.update(makeStatus(tier: "solo", role: "owner"))
        let workspace = WorkspaceWindow(folder: tmp)
        defer { workspace.dispose(); workspace.window?.close() }
        XCTAssertFalse(workspace.planPillButton.isHidden)
        XCTAssertEqual(workspace.planPillButton.title, "Open Access")

        // Signing out disposes StudioHome cleanly
        MeowAccSession.shared.update(.signedOut)
        XCTAssertNil(launcher.studioHome)
    }

    func testSettingsPageRendersMeowAccAccountCardAndSignOut() throws {
        _ = NSApplication.shared
        let suite = "MeowAccPermissionsTests.Settings.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        func views(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(views) }

        let launcher = LauncherWindow(
            library: ProjectLibrary(defaults: defaults),
            defaults: defaults,
            initialMeowStatus: makeStatus(tier: "solo", role: "owner")
        )
        defer { launcher.dispose(); launcher.window?.close() }
        launcher.showSignIn()

        let allViews = views(try XCTUnwrap(launcher.window?.contentView))
        XCTAssertTrue(allViews.contains { $0.identifier?.rawValue == "settings.meowaccCard" })
        XCTAssertTrue(allViews.contains { $0.identifier?.rawValue == "settings.meowaccBadge" })
        XCTAssertTrue(allViews.contains { $0.identifier?.rawValue == "settings.meowaccBilling" })
        XCTAssertTrue(allViews.contains { $0.identifier?.rawValue == "settings.meowaccRefresh" })
        XCTAssertTrue(allViews.contains { $0.identifier?.rawValue == "settings.meowaccSignOut" })
    }

    func testStudioHomeUnlocksBotsProjectsAndOverlayForAllAuthenticatedUsers() throws {
        _ = NSApplication.shared
        let suite = "MeowAccPermissionsTests.OpenHome.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }

        let launcher = LauncherWindow(
            library: ProjectLibrary(defaults: defaults),
            defaults: defaults,
            initialMeowStatus: makeStatus(tier: "solo", role: "owner")
        )
        defer { launcher.dispose(); launcher.window?.close() }
        let home = try XCTUnwrap(launcher.studioHome)

        XCTAssertEqual(home.activeDestination, .bots)
        XCTAssertFalse(home.botChatView.isHidden)

        home.selectDestination(.overlay)
        XCTAssertFalse(home.overlayStudioView.isHidden)

        home.selectDestination(.ide)
        home.navRail.onCreateProject?()
        XCTAssertEqual(home.activeDestination, .bots)
        XCTAssertFalse(home.botChatView.isHidden)
    }
}
