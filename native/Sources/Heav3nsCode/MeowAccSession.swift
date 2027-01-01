// [LAYER: CORE]
import AppKit
import Foundation

/// Live `@MainActor` session bus holding the synced MEOW/ACC account, plan tier, and native
/// permissions across `LauncherWindow`, `WorkspaceWindow`, and `ApplicationDelegate`.
@MainActor
final class MeowAccSession {
    static let shared = MeowAccSession()
    static let didChange = Notification.Name("MeowAccSession.didChange")

    private(set) var status: MeowAccStatus = .signedOut
    private weak var sharedClient: AccountClient?
    private var ownedClient: AccountClient?
    private var heartbeatTimer: Timer?
    private var appActiveObserver: NSObjectProtocol?
    private(set) var lastSyncAt: Date = .distantPast
    private(set) var lastBillingOpenedAt: Date?
    private var refreshInFlight = false

    private init() {}

    /// True when real MEOW/ACC tier/role permissions should actively gate native features.
    /// Integration probes and unauthenticated unit test fixtures bypass enforcement so isolated tests stay hermetic.
    var enforcementActive: Bool {
        !ProcessInfo.processInfo.arguments.contains("--integration-probe") && status.authenticated
    }

    var permissions: MeowAccPermissions {
        status.effectivePermissions
    }

    var canAccessAgentSwarm: Bool {
        !enforcementActive || permissions.agentSwarmEnabled
    }

    var canEngageSpecialists: Bool {
        !enforcementActive || permissions.specialistTeamsEnabled
    }

    var canRequestCriticalReview: Bool {
        !enforcementActive || permissions.criticalReviewEnabled
    }

    var canUseSwarmRadar: Bool {
        !enforcementActive || permissions.swarmRadarEnabled
    }

    var canAccessProjects: Bool {
        !enforcementActive || permissions.studioProjectsEnabled
    }

    var canAccessBots: Bool {
        !enforcementActive || permissions.studioBotsEnabled
    }

    var canAccessOverlay: Bool {
        !enforcementActive || permissions.overlayEnabled
    }

    func canOpenAdditionalWorkspace(currentOpenCount: Int) -> Bool {
        guard enforcementActive else { return true }
        return currentOpenCount < permissions.maxConcurrentWorkspaces
    }

    func allowsPosture(_ stop: ExecutionPostureStop) -> Bool {
        guard enforcementActive else { return true }
        return permissions.allowsPosture(stop)
    }

    func clampedPosture(_ stop: ExecutionPostureStop) -> ExecutionPostureStop {
        guard enforcementActive else { return stop }
        return permissions.clampedPosture(stop)
    }

    func nextAllowedPosture(after current: ExecutionPostureStop) -> ExecutionPostureStop {
        guard enforcementActive else { return current.stepNext() }
        return permissions.nextAllowedPosture(after: current)
    }

    func update(_ next: MeowAccStatus) {
        let changed = next != status
        status = next
        if changed {
            NotificationCenter.default.post(name: Self.didChange, object: self)
        }
    }

    /// Starts a lightweight 5-minute entitlement heartbeat AND an app-focus sync observer so
    /// returning from Stripe Checkout in the browser unlocks upgraded plans immediately.
    func startHeartbeat() {
        guard !ProcessInfo.processInfo.arguments.contains("--integration-probe") else { return }
        heartbeatTimer?.invalidate()
        heartbeatTimer = Timer.scheduledTimer(withTimeInterval: 300, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.refreshEntitlementNow()
            }
        }
        if appActiveObserver == nil {
            appActiveObserver = NotificationCenter.default.addObserver(
                forName: NSApplication.didBecomeActiveNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                Task { @MainActor in
                    self?.handleApplicationDidBecomeActive()
                }
            }
        }
    }

    func markBillingOpened(now: Date = Date()) {
        lastBillingOpenedAt = now
    }

    /// Canonical billing opener used by every UI affordance so returning to MEOWACC triggers an
    /// immediate post-checkout entitlement sync.
    func openBillingInBrowser(overrideURL: URL? = nil) {
        guard let url = overrideURL ?? status.resolvedUpgradeURL else { return }
        markBillingOpened()
        NSWorkspace.shared.open(url)
    }

    func shouldRefreshOnFocus(now: Date = Date()) -> Bool {
        guard status.authenticated, !refreshInFlight else { return false }
        if let opened = lastBillingOpenedAt,
           now.timeIntervalSince(opened) <= 900,
           now.timeIntervalSince(lastSyncAt) >= 3 {
            return true
        }
        return now.timeIntervalSince(lastSyncAt) >= 60
    }

    func handleApplicationDidBecomeActive(now: Date = Date()) {
        guard shouldRefreshOnFocus(now: now) else { return }
        refreshEntitlementNow()
    }

    /// Reuses an existing `AccountClient` (e.g. `LauncherWindow`'s) so MEOWACC spawns only one `--desktop-account` worker.
    func attachAccountClient(_ client: AccountClient) {
        sharedClient = client
    }

    func refreshEntitlementNow() {
        guard status.authenticated, !refreshInFlight else { return }
        refreshInFlight = true
        let activeClient: AccountClient = {
            if let sharedClient { return sharedClient }
            if let ownedClient { return ownedClient }
            let created = AccountClient()
            ownedClient = created
            return created
        }()
        activeClient.request("meowaccStatus", params: ["sync": true]) { [weak self] result in
            guard let self else { return }
            self.refreshInFlight = false
            self.lastSyncAt = Date()
            if case .success(let data) = result {
                let next = MeowAccStatus(data)
                if next.effectiveTier != self.status.effectiveTier {
                    self.lastBillingOpenedAt = nil
                }
                self.update(next)
            }
        }
    }

    func dispose() {
        heartbeatTimer?.invalidate()
        heartbeatTimer = nil
        if let appActiveObserver {
            NotificationCenter.default.removeObserver(appActiveObserver)
            self.appActiveObserver = nil
        }
        ownedClient?.dispose()
        ownedClient = nil
        refreshInFlight = false
    }

    func resetForTests() {
        heartbeatTimer?.invalidate()
        heartbeatTimer = nil
        if let appActiveObserver {
            NotificationCenter.default.removeObserver(appActiveObserver)
            self.appActiveObserver = nil
        }
        status = .signedOut
        lastSyncAt = .distantPast
        lastBillingOpenedAt = nil
        refreshInFlight = false
    }
}
