// [LAYER: UI]
import AppKit
import Foundation

/// Single-process Studio runtime coordinator (`G3`): multiplexes Home Bot Chat, BroccoliQueue Kanban,
/// and the lazy nested `OverlayCoordinator` over ONE `heav3ns-micro --stdio` process so `.heav3ns/`
/// WAL files never face split-brain multi-process contention.
@MainActor
final class SharedStudioRuntime {
    static let shared = SharedStudioRuntime()

    var client: RuntimeClient
    var overlayCoordinator: OverlayCoordinator?
    private let backgroundPresenceWatcher = ExternalCuaPresenceMonitor()
    private(set) var studioFolder: URL
    private(set) var bots: [StudioBotProfile] = StudioBotProfile.defaults
    private(set) var threads: [String: [StudioBotMessage]] = [:]
    private(set) var jobThreads: [String: [StudioBotMessage]] = [:]
    private(set) var workingBotIds = Set<String>()
    var projects: [StudioProjectRecord] = []
    var activeProjectId: String?
    var projectDraftMode = false
    var projectThreads: [String: [StudioBotMessage]] = [:]
    var workingProjectIds = Set<String>()
    var pendingDraftProjectPrompt: String?
    var isCreatingProjectSession = false
    var queuedProjectDraftPrompts: [String] = []
    var directSessions: [StudioDirectChatSession] = []
    var activeDirectSessionId: String?
    var directThreads: [String: [StudioBotMessage]] = [:]
    var workingDirectSessionIds = Set<String>()
    var pendingDraftDirectPrompt: String?
    var isCreatingDirectSession = false
    var queuedDirectDraftPrompts: [String] = []
    var directChatWorkspacePath: String = ""
    var directChatFileCount: Int = 0
    var directChatRecentFiles: [StudioDeliverableFile] = []
    var projectFileCounts: [String: Int] = [:]
    var projectRecentFiles: [String: [StudioDeliverableFile]] = [:]
    var deliverablesLocationLabel: String = "Desktop/MAJO"
    let streamTracker = StudioTenantStreamTracker()
    var restartPolicy = StudioRuntimeRestartPolicy()
    var pendingRestartTask: Task<Void, Never>?
    var isDisposed = false
    private var hasConnectedOnce = false
    private(set) var kanban: StudioKanbanSnapshot = .empty
    private(set) var blackboard: StudioBlackboardSnapshot = .empty
    private(set) var autopilot: StudioAutopilotSnapshot = .empty
    private(set) var firewall: StudioFirewallStatus = .empty
    var connectionStatus = "Starting Studio runtime…"
    private(set) var activeProviderModel = "Local / Auto"
    var isStarted = false

    var onStateChanged: (() -> Void)?

    init(client: RuntimeClient = RuntimeClient(), studioFolder: URL? = nil) {
        self.client = client
        let defaultDir = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".heav3ns", isDirectory: true)
            .appendingPathComponent("studio", isDirectory: true)
        self.studioFolder = studioFolder ?? defaultDir
        wireEvents()
    }

    func ensureStarted() {
        guard !isStarted else { return }
        isStarted = true
        try? FileManager.default.createDirectory(at: studioFolder, withIntermediateDirectories: true)
        client.start(folder: studioFolder)
        if NSClassFromString("XCTestCase") == nil {
            backgroundPresenceWatcher.onPresenceChanged = { [weak self] snap in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    if let snap, snap.active {
                        let coord = self.ensureOverlayCoordinator()
                        coord.handleExternalPresenceUpdate(snap)
                    } else if let coord = self.overlayCoordinator {
                        coord.handleExternalPresenceUpdate(snap)
                    }
                    self.onStateChanged?()
                }
            }
            backgroundPresenceWatcher.onMissingFieldPromptChanged = { [weak self] prompt in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    if prompt != nil {
                        let coord = self.ensureOverlayCoordinator()
                        coord.handleExternalFieldPromptUpdate(prompt)
                    } else if let coord = self.overlayCoordinator {
                        coord.handleExternalFieldPromptUpdate(nil)
                    }
                    self.onStateChanged?()
                }
            }
            backgroundPresenceWatcher.start()
        }
    }

    func emergencyTakeOver(reason: String = "studio_take_over") {
        overlayCoordinator?.emergencyStop(reason: reason)
        client.request("kanban.takeOver", params: ["reason": reason]) { [weak self] _ in
            Task { @MainActor in self?.refreshKanban() }
        }
    }

    func resumeGuiLane() {
        overlayCoordinator?.releaseHumanOverride()
        backgroundPresenceWatcher.writeHumanOverride(active: false, reason: nil)
        client.request("kanban.resumeGui") { [weak self] _ in
            Task { @MainActor in self?.refreshKanban() }
        }
    }

    func reconcileOrchestration() {
        client.request("orchestration.reconcile") { [weak self] _ in
            Task { @MainActor in
                self?.refreshKanban()
                self?.refreshBlackboard()
            }
        }
    }

    func refreshAll() {
        refreshModel()
        refreshBots()
        refreshProjects()
        refreshDirectSessions()
        refreshKanban()
        refreshBlackboard()
        refreshAutopilot()
        refreshFirewall()
    }

    func refreshModel() {
        guard client.isReady else { return }
        client.request("models.list") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result, let selection = WorkspaceModelSelection(data) {
                    self.updateActiveModel(selection)
                }
            }
        }
    }

    func updateActiveModel(_ selection: WorkspaceModelSelection) {
        let model = selection.model.trimmingCharacters(in: .whitespacesAndNewlines)
        let provider = selection.providerLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !model.isEmpty else { return }
        activeProviderModel = provider.isEmpty ? model : "\(provider) · \(model)"
        onStateChanged?()
    }

    func refreshBots() {
        guard client.isReady else { return }
        client.request("bots.list") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result,
                   let raw = data["bots"] as? [[String: Any]] {
                    let parsed = raw.compactMap(StudioBotProfile.init).sorted { lhs, rhs in
                        let rank: (String) -> Int = { $0 == "ceo" ? 0 : ($0 == "pm" ? 1 : ($0 == "arbiter" ? 2 : 3)) }
                        return rank(lhs.tier) < rank(rhs.tier)
                    }
                    if !parsed.isEmpty { self.bots = parsed }
                }
                self.onStateChanged?()
            }
        }
    }

    func loadThread(botId: String) {
        guard client.isReady else { return }
        client.request("bots.thread", params: ["botId": botId]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result,
                   let raw = data["messages"] as? [[String: Any]] {
                    let mapped: [StudioBotMessage] = raw.enumerated().compactMap { idx, item in
                        let role = (item["role"] as? String ?? "assistant").lowercased()
                        guard role != "system" else { return nil }
                        let content = item["content"] as? String ?? ""
                        guard !content.isEmpty else { return nil }
                        return StudioBotMessage(
                            id: "\(botId)-hist-\(idx)",
                            isUser: role == "user",
                            text: content,
                            badge: nil,
                            timestamp: Date()
                        )
                    }
                    self.threads[botId] = mapped
                    self.onStateChanged?()
                }
            }
        }
    }

    func refreshKanban() {
        guard client.isReady else { return }
        client.request("kanban.snapshot", params: ["limit": 120]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result, let snap = StudioKanbanSnapshot(data) {
                    self.kanban = snap
                    self.onStateChanged?()
                }
            }
        }
    }

    func refreshBlackboard() {
        guard client.isReady else { return }
        client.request("blackboard.snapshot") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result, let snap = StudioBlackboardSnapshot(data) {
                    self.blackboard = snap
                    self.onStateChanged?()
                }
            }
        }
    }

    func refreshAutopilot() {
        guard client.isReady else { return }
        client.request("autopilot.status") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result, let snap = StudioAutopilotSnapshot(data) {
                    self.autopilot = snap
                    self.onStateChanged?()
                }
            }
        }
    }

    func refreshFirewall() {
        guard client.isReady else { return }
        client.request("firewall.status") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result, let status = StudioFirewallStatus(data) {
                    self.firewall = status
                    self.onStateChanged?()
                }
            }
        }
    }

    func approveFirewallBypass(ticketId: String, causeOfAction: String) {
        client.request(
            "firewall.approveBypass",
            params: ["ticketId": ticketId, "causeOfAction": causeOfAction, "unfreezeBot": true]
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshFirewall()
                self?.refreshAutopilot()
                self?.refreshKanban()
            }
        }
    }

    func denyFirewallBypass(ticketId: String, causeOfAction: String) {
        client.request(
            "firewall.denyBypass",
            params: ["ticketId": ticketId, "causeOfAction": causeOfAction, "unfreezeBot": true]
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshFirewall()
                self?.refreshAutopilot()
                self?.refreshKanban()
            }
        }
    }

    func startAutopilot(objective: String) {
        let clean = objective.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        workingBotIds.insert("ceo-parent")
        appendLocalMessage(botId: "ceo-parent", isUser: true, text: clean, badge: nil)
        client.request("autopilot.start", params: ["objective": clean]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                switch result {
                case .success:
                    self.refreshAutopilot()
                    self.refreshKanban()
                case .failure(let err):
                    self.workingBotIds.remove("ceo-parent")
                    self.appendLocalMessage(botId: "ceo-parent", isUser: false, text: err.localizedDescription, badge: "Error")
                }
            }
        }
    }

    func resolveEscalation(id: String, note: String) {
        client.request("autopilot.resolveEscalation", params: ["escalationId": id, "resolutionNote": note]) { [weak self] _ in
            Task { @MainActor in
                self?.refreshAutopilot()
                self?.refreshKanban()
            }
        }
    }

    func pauseAutopilot() {
        guard let mid = autopilot.activeMission?.id else { return }
        client.request("autopilot.pause", params: ["missionId": mid]) { [weak self] _ in
            Task { @MainActor in
                self?.refreshAutopilot()
                self?.refreshKanban()
            }
        }
    }

    func resumeAutopilot() {
        guard let mid = autopilot.activeMission?.id else { return }
        client.request("autopilot.resume", params: ["missionId": mid]) { [weak self] _ in
            Task { @MainActor in
                self?.refreshAutopilot()
                self?.refreshKanban()
            }
        }
    }

    func abortAutopilot() {
        guard let mid = autopilot.activeMission?.id else { return }
        client.request("autopilot.abort", params: ["missionId": mid]) { [weak self] _ in
            Task { @MainActor in
                self?.refreshAutopilot()
                self?.refreshKanban()
            }
        }
    }

    func verifyPhaseGate(passed: Bool, evidence: String = "Verified via Studio Phase Stepper") {
        guard let mid = autopilot.activeMission?.id else { return }
        client.request(
            "autopilot.verifyPhaseGate",
            params: ["missionId": mid, "passed": passed, "evidence": evidence]
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshAutopilot()
                self?.refreshBlackboard()
                self?.refreshKanban()
            }
        }
    }

    func queueDocsSyncJob() {
        let dirtyList = blackboard.dirtyCodePaths.prefix(12).joined(separator: ", ")
        let prompt = dirtyList.isEmpty
            ? "Audit documentation and CHANGELOG.md for recent multi-bot changes, run docs-check, then call bot_coordinate(mark_docs_synced)."
            : "Sync documentation & CHANGELOG.md for changed files (\(dirtyList)), run docs-check, then call bot_coordinate(mark_docs_synced)."
        enqueueBotJob(botId: "ops-watchdog", title: "Sync Docs & CHANGELOG", prompt: prompt, requiresGui: false)
    }

    func sendBotChat(botId: String, prompt: String, conversationalOnly: Bool? = nil) {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        guard MeowAccSession.shared.canAccessBots else {
            appendLocalMessage(botId: botId, isUser: false, text: "MAJO Bots & Studio require Native ($8/mo annual · $10/mo monthly) or higher.", badge: "Native")
            return
        }
        appendLocalMessage(botId: botId, isUser: true, text: trimmed, badge: nil)
        guard client.isReady else {
            appendLocalMessage(botId: botId, isUser: false, text: "Studio runtime is still starting…", badge: "Queued")
            return
        }
        workingBotIds.insert(botId)
        onStateChanged?()
        let pureChat = conversationalOnly ?? (botId == "ceo-parent")
        client.request("bots.chat", params: [
            "botId": botId,
            "prompt": trimmed,
            "conversationalOnly": pureChat
        ]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .failure(let err) = result {
                    self.workingBotIds.remove(botId)
                    self.appendLocalMessage(botId: botId, isUser: false, text: err.localizedDescription, badge: "Error")
                }
            }
        }
    }

    func enqueueBotJob(botId: String, title: String, prompt: String, requiresGui: Bool, workspacePath: String? = nil) {
        guard MeowAccSession.shared.canAccessBots else {
            appendLocalMessage(botId: botId, isUser: false, text: "Autonomous bot jobs require Native ($8/mo annual · $10/mo monthly) or higher.", badge: "Native")
            return
        }
        let cleanPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanPrompt.isEmpty else { return }
        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? String(cleanPrompt.prefix(64))
            : title
        workingBotIds.insert(botId)
        appendLocalMessage(
            botId: botId,
            isUser: true,
            text: cleanPrompt,
            badge: requiresGui ? "Background · Mac Control" : "Background"
        )
        var params: [String: Any] = [
            "botId": botId,
            "title": cleanTitle,
            "prompt": cleanPrompt,
            "requiresGui": requiresGui
        ]
        if let workspacePath, !workspacePath.isEmpty { params["workspacePath"] = workspacePath }
        client.request("bots.enqueueJob", params: params) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                switch result {
                case .success:
                    self.refreshKanban()
                case .failure(let err):
                    self.workingBotIds.remove(botId)
                    self.appendLocalMessage(botId: botId, isUser: false, text: err.localizedDescription, badge: "Error")
                }
            }
        }
    }

    func moveKanbanCard(jobId: String, to column: StudioKanbanColumn) {
        client.request("kanban.move", params: ["jobId": jobId, "column": column.rawValue]) { [weak self] _ in
            Task { @MainActor in self?.refreshKanban() }
        }
    }

    func createBot(name: String, role: String, allowGui: Bool) {
        let id = name.lowercased().replacingOccurrences(of: " ", with: "-")
        client.request("bots.create", params: [
            "id": id,
            "name": name,
            "role": role,
            "allowGuiControl": allowGui
        ]) { [weak self] _ in
            Task { @MainActor in self?.refreshBots() }
        }
    }

    func createRoutine(botId: String, title: String, prompt: String, intervalSeconds: Int, requiresGui: Bool) {
        client.request("bots.createRoutine", params: [
            "botId": botId,
            "title": title,
            "prompt": prompt,
            "intervalMs": max(5, intervalSeconds) * 1000,
            "requiresGui": requiresGui
        ]) { [weak self] _ in
            Task { @MainActor in self?.refreshAll() }
        }
    }

    func appendLocalMessage(botId: String, isUser: Bool, text: String, badge: String?) {
        var list = threads[botId] ?? []
        list.append(StudioBotMessage(id: UUID().uuidString, isUser: isUser, text: text, badge: badge, timestamp: Date()))
        if list.count > 200 { list.removeFirst(list.count - 200) }
        threads[botId] = list
        onStateChanged?()
    }

    func appendLocalJobMessage(botId: String, text: String, badge: String?) {
        var list = jobThreads[botId] ?? []
        list.append(StudioBotMessage(id: UUID().uuidString, isUser: false, text: text, badge: badge, timestamp: Date()))
        if list.count > 200 { list.removeFirst(list.count - 200) }
        jobThreads[botId] = list
        onStateChanged?()
    }

    /// Replays missed cryptographic tenant stream envelopes and reconciles thread state (`G185`, `G186`).
    func replayAndRecoverStream(botId: String, lane: String, afterSeq: UInt64) {
        guard client.isReady else { return }
        client.request(
            "orchestration.replayStream",
            params: ["botId": botId, "lane": lane, "afterSeq": Int(afterSeq)]
        ) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result {
                    self.streamTracker.applyReplayResponse(botId: botId, lane: lane, response: data)
                    if (data["gapDetected"] as? Bool == true) || (data["chainValid"] as? Bool == false) {
                        self.loadThread(botId: botId)
                        self.refreshKanban()
                    }
                }
            }
        }
    }

    private func recoverStreamsOnReconnect() {
        streamTracker.recordReconnectRecovery()
        client.request("orchestration.streamIntegrity") { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                for cursor in self.streamTracker.activeCursors() {
                    self.replayAndRecoverStream(botId: cursor.botId, lane: cursor.lane, afterSeq: cursor.lastSeq)
                }
            }
        }
    }

    private func scheduleAutoRestart() {
        guard !isDisposed, isStarted, pendingRestartTask == nil else { return }
        guard let delay = restartPolicy.nextRestartDelay() else {
            connectionStatus = "Runtime paused after repeated crashes — click Reconcile or Restart"
            onStateChanged?()
            return
        }
        connectionStatus = "Runtime disconnected — auto-reconnecting in \(Int(delay))s…"
        onStateChanged?()
        pendingRestartTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            guard let self, !self.isDisposed, !Task.isCancelled else { return }
            self.pendingRestartTask = nil
            self.client.dispose()
            self.client = RuntimeClient()
            self.wireEvents()
            self.client.start(folder: self.studioFolder)
            self.overlayCoordinator?.rebindSharedRuntime(self.client)
        }
    }

    func wireEvents() {
        client.onBrowserAuthURL = { url in
            NSWorkspace.shared.open(url)
        }
        client.onExit = { [weak self] in
            Task { @MainActor in
                guard let self, !self.isDisposed else { return }
                self.scheduleAutoRestart()
            }
        }
        client.onConnection = { [weak self] status in
            Task { @MainActor in
                guard let self else { return }
                self.connectionStatus = status
                if self.client.isReady {
                    self.restartPolicy.recordHealthyConnect()
                    let isReconnect = self.hasConnectedOnce
                    self.hasConnectedOnce = true
                    self.refreshAll()
                    if isReconnect {
                        self.recoverStreamsOnReconnect()
                        if let activePid = self.activeProjectId {
                            self.loadProjectThread(projectId: activePid)
                        }
                        if let activeDid = self.activeDirectSessionId {
                            self.loadDirectSessionThread(sessionId: activeDid)
                        }
                    }
                    if let activeOverlay = self.overlayCoordinator, activeOverlay.isOverlayActive {
                        activeOverlay.attachOverlayHostToRuntime()
                    }
                }
                self.onStateChanged?()
            }
        }
        client.onEvent = { [weak self] event in
            Task { @MainActor in
                guard let self else { return }
                let type = event["type"] as? String ?? ""
                let payload = event["payload"] as? [String: Any] ?? [:]
                switch type {
                case "kanban.changed":
                    if let snap = StudioKanbanSnapshot(payload) {
                        self.kanban = snap
                        self.onStateChanged?()
                    }
                case "blackboard.changed":
                    if let snap = StudioBlackboardSnapshot(payload) {
                        self.blackboard = snap
                        self.onStateChanged?()
                    }
                case "locks.changed":
                    self.refreshKanban()
                    self.refreshBlackboard()
                case "models.changed":
                    if let selection = WorkspaceModelSelection(payload) {
                        self.updateActiveModel(selection)
                    }
                case "autopilot.changed":
                    if let snap = StudioAutopilotSnapshot(payload) {
                        self.autopilot = snap
                        self.refreshBots()
                        self.onStateChanged?()
                    }
                case "autopilot.escalationRaised":
                    self.workingBotIds.remove("ceo-parent")
                    if let esc = StudioAutopilotEscalation(payload) {
                        if let matchedProject = self.projects.first(where: { $0.missionId == esc.missionId }) {
                            self.workingProjectIds.remove(matchedProject.id)
                        } else {
                            self.appendLocalMessage(
                                botId: "ceo-parent",
                                isUser: false,
                                text: "Needs your input (\(esc.gateKind)): \(esc.title)\n\(esc.detail)",
                                badge: "Action Needed"
                            )
                        }
                    }
                    self.refreshAutopilot()
                case "autopilot.missionCompleted":
                    self.workingBotIds.remove("ceo-parent")
                    if let mission = StudioAutopilotMission(payload) {
                        let summary = mission.executiveSummary ?? "Task completed."
                        if let matchedProject = self.projects.first(where: { $0.missionId == mission.id }) {
                            self.workingProjectIds.remove(matchedProject.id)
                            self.refreshProjects()
                        } else {
                            self.appendLocalMessage(
                                botId: "ceo-parent",
                                isUser: false,
                                text: summary,
                                badge: "Completed"
                            )
                        }
                    }
                    self.refreshAutopilot()
                case "project.updated":
                    self.handleProjectUpdatedEvent(payload)
                case "project.threadUpdated":
                    self.handleProjectThreadUpdatedEvent(payload)
                case "project.archived":
                    self.handleProjectArchivedEvent(payload)
                case "direct.updated":
                    self.handleDirectSessionUpdatedEvent(payload)
                case "direct.threadUpdated":
                    self.handleDirectThreadUpdatedEvent(payload)
                case "direct.archived":
                    self.handleDirectSessionArchivedEvent(payload)
                case "bot.threadUpdated":
                    if let botId = payload["botId"] as? String {
                        self.handleIncomingBotThreadUpdate(botId: botId, payload: payload)
                    }
                case "bot.statusChanged":
                    self.refreshBots()
                case "overlay.humanOverrideChanged":
                    self.refreshKanban()
                default:
                    break
                }
            }
        }
    }

    func handleIncomingBotThreadUpdate(botId: String, payload: [String: Any]) {
        let verdict = streamTracker.validateIncoming(botId: botId, payload: payload)
        switch verdict {
        case .rejectCrossTenant, .dropDuplicate:
            return
        case .gapOrChainBreak(let lane, let afterSeq, _, _):
            replayAndRecoverStream(botId: botId, lane: lane, afterSeq: afterSeq)
            deliverIncomingReply(botId: botId, lane: lane, payload: payload)
        case .accept(let lane, _):
            deliverIncomingReply(botId: botId, lane: lane, payload: payload)
        }
    }

    private func deliverIncomingReply(botId: String, lane: String, payload: [String: Any]) {
        let silent = payload["silent"] as? Bool ?? false
        let isCeoCloseout = payload["isCeoCloseout"] as? Bool ?? false
        let rawOutcome = (payload["outcome"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let isErrorOutcome = rawOutcome.localizedCaseInsensitiveContains("error")
            || rawOutcome.localizedCaseInsensitiveContains("fail")
            || rawOutcome.localizedCaseInsensitiveContains("cancel")
            || rawOutcome.localizedCaseInsensitiveContains("timeout")
        let reply = (payload["reply"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if lane == "interactive" {
            workingBotIds.remove(botId)
            let display = reply.isEmpty
                ? (isErrorOutcome ? "Turn ended (\(rawOutcome))." : "No reply returned.")
                : reply
            appendLocalMessage(botId: botId, isUser: false, text: display, badge: (isErrorOutcome || reply.isEmpty) ? (rawOutcome.isEmpty ? "Error" : rawOutcome) : nil)
            if isErrorOutcome && botId == "desktop-automator" {
                overlayCoordinator?.handleExternalBotFailure(botId: botId, errorText: display)
            }
            return
        }
        guard !reply.isEmpty || isErrorOutcome else {
            if !silent {
                workingBotIds.remove(botId)
                onStateChanged?()
            }
            return
        }
        let errDetail = (payload["error"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let display = reply.isEmpty
            ? (!errDetail.isEmpty ? errDetail : "Background job ended (\(rawOutcome)).")
            : reply
        if isErrorOutcome && (botId == "desktop-automator" || lane == "gui") {
            overlayCoordinator?.handleExternalBotFailure(botId: botId, errorText: errDetail.isEmpty ? display : errDetail)
        }
        appendLocalJobMessage(botId: botId, text: display, badge: silent ? "Silent Job" : (isErrorOutcome ? rawOutcome : "Job Stream"))
        // Containment guard: mission replies owned by a Studio Project stay inside `project.threadUpdated`
        // and must NEVER bleed into MAJO's Direct Chat (`threads["ceo-parent"]`).
        let linkedProjectId = (payload["projectId"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            ?? (payload["missionId"] as? String).flatMap { mid in
                projects.first(where: { $0.missionId == mid })?.id
            }
        if linkedProjectId != nil {
            workingBotIds.remove(botId)
            return
        }
        // Deliver user-facing headless job results directly back into chat so the user never has to leave chat.
        if !silent {
            let targetBotId = isCeoCloseout ? "ceo-parent" : botId
            workingBotIds.remove(targetBotId)
            workingBotIds.remove(botId)
            let badge: String? = isCeoCloseout ? "Completed" : (isErrorOutcome ? (rawOutcome.isEmpty ? "Error" : rawOutcome) : nil)
            appendLocalMessage(botId: targetBotId, isUser: false, text: display, badge: badge)
        }
    }

    func dispose() {
        isDisposed = true
        pendingRestartTask?.cancel()
        pendingRestartTask = nil
        streamTracker.dispose()
        overlayCoordinator?.dispose()
        overlayCoordinator = nil
        client.dispose()
        onStateChanged = nil
    }
}
