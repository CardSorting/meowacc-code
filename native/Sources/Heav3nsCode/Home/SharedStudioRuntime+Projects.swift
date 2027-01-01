// [LAYER: UI]
import AppKit
import Foundation

extension SharedStudioRuntime {
    var activeProject: StudioProjectRecord? {
        guard let activeProjectId else { return nil }
        return projects.first { $0.id == activeProjectId }
    }

    func refreshProjects() {
        guard client.isReady else { return }
        client.request("projects.list") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result {
                    if let lbl = data["locationLabel"] as? String, !lbl.isEmpty {
                        self.deliverablesLocationLabel = lbl
                    }
                    if let rawCounts = data["fileCounts"] as? [String: Any] {
                        var parsedCounts = [String: Int]()
                        for (k, v) in rawCounts {
                            if let n = v as? Int { parsedCounts[k] = max(0, n) }
                        }
                        self.projectFileCounts = parsedCounts
                    }
                    if let rawRecentMap = data["recentFiles"] as? [String: Any] {
                        var parsedRecent = [String: [StudioDeliverableFile]]()
                        for (k, v) in rawRecentMap {
                            if let arr = v as? [[String: Any]] {
                                parsedRecent[k] = arr.compactMap(StudioDeliverableFile.init)
                            }
                        }
                        self.projectRecentFiles = parsedRecent
                    }
                    if let raw = data["projects"] as? [[String: Any]] {
                        self.projects = raw.compactMap(StudioProjectRecord.init)
                        if let activeId = self.activeProjectId,
                           !self.projects.contains(where: { $0.id == activeId }) {
                            self.activeProjectId = nil
                        }
                    }
                }
                self.onStateChanged?()
            }
        }
    }

    func loadProjectThread(projectId: String) {
        guard client.isReady else { return }
        client.request("projects.thread", params: ["projectId": projectId]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result {
                    if let rawProj = data["project"] as? [String: Any],
                       let parsed = StudioProjectRecord(rawProj) {
                        self.upsertProjectRecord(parsed)
                    }
                    if let fc = data["fileCount"] as? Int {
                        self.projectFileCounts[projectId] = max(0, fc)
                    }
                    if let rawFiles = data["recentFiles"] as? [[String: Any]] {
                        self.projectRecentFiles[projectId] = rawFiles.compactMap(StudioDeliverableFile.init)
                    }
                    if let raw = data["messages"] as? [[String: Any]] {
                        let mapped: [StudioBotMessage] = raw.enumerated().compactMap { idx, item in
                            let role = (item["role"] as? String ?? "assistant").lowercased()
                            guard role != "system" else { return nil }
                            let content = item["content"] as? String ?? ""
                            guard !content.isEmpty else { return nil }
                            return StudioBotMessage(
                                id: "proj-\(projectId)-\(idx)-\(content.hashValue)",
                                isUser: role == "user",
                                text: content,
                                badge: nil,
                                timestamp: Date()
                            )
                        }
                        if !mapped.isEmpty {
                            self.projectThreads[projectId] = mapped
                        }
                    }
                    self.onStateChanged?()
                }
            }
        }
    }

    func selectDirectChat() {
        activeProjectId = nil
        projectDraftMode = false
        onStateChanged?()
    }

    func selectProject(_ projectId: String) {
        activeProjectId = projectId
        projectDraftMode = false
        loadProjectThread(projectId: projectId)
        onStateChanged?()
    }

    func enterNewProjectDraft() {
        activeProjectId = nil
        projectDraftMode = true
        isCreatingProjectSession = false
        queuedProjectDraftPrompts.removeAll()
        onStateChanged?()
    }

    /// Pure conversational Direct Chat — like ChatGPT with full native single-agent internal tools,
    /// touchless multi-session persistence, and ZERO task formation, Auto-Pilot, or swarming.
    func sendDirectChat(prompt: String) {
        guard MeowAccSession.shared.canAccessBots else { return }
        sendDirectSessionMessage(prompt: prompt)
    }

    /// Sends a message inside the active Project (or creates a new contained Project when
    /// in Team Builder onboarding draft mode).
    func sendProjectMessage(prompt: String) {
        guard MeowAccSession.shared.canAccessProjects else { return }
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        sendProjectChat(
            projectId: activeProjectId,
            prompt: trimmed,
            explicitProject: true,
            autoPromote: false,
            fallbackAutopilot: false
        )
    }

    func sendProjectChat(
        projectId: String?,
        prompt: String,
        explicitProject: Bool,
        autoPromote: Bool,
        fallbackAutopilot: Bool
    ) {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        if let pid = projectId {
            appendProjectMessage(projectId: pid, isUser: true, text: trimmed, badge: nil)
            guard client.isReady else {
                appendProjectMessage(projectId: pid, isUser: false, text: "Studio runtime is still starting…", badge: "Queued")
                return
            }
            workingProjectIds.insert(pid)
            onStateChanged?()
        } else if explicitProject {
            // Double-submit creation barrier: queue rapid follow-up prompts while Turn-1 project
            // creation is in flight so double-hitting ⌘↩ NEVER creates two duplicate Projects!
            if isCreatingProjectSession {
                if queuedProjectDraftPrompts.count < 4 {
                    queuedProjectDraftPrompts.append(trimmed)
                }
                return
            }
            pendingDraftProjectPrompt = trimmed
            guard client.isReady else {
                appendLocalMessage(botId: "ceo-parent", isUser: true, text: trimmed, badge: "Project")
                appendLocalMessage(botId: "ceo-parent", isUser: false, text: "Studio runtime is still starting…", badge: "Queued")
                pendingDraftProjectPrompt = nil
                return
            }
            isCreatingProjectSession = true
            onStateChanged?()
        } else {
            pendingDraftProjectPrompt = trimmed
        }

        var params: [String: Any] = [
            "prompt": trimmed,
            "explicitProject": explicitProject,
            "autoPromote": autoPromote
        ]
        if let pid = projectId { params["projectId"] = pid }

        client.request("projects.chat", params: params) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                switch result {
                case .success(let data):
                    let promoted = data["promoted"] as? Bool ?? true
                    if !promoted {
                        self.pendingDraftProjectPrompt = nil
                        if fallbackAutopilot {
                            self.startAutopilot(objective: trimmed)
                        } else {
                            self.sendBotChat(botId: "ceo-parent", prompt: trimmed)
                        }
                        return
                    }
                    if let rawProj = data["project"] as? [String: Any],
                       let parsed = StudioProjectRecord(rawProj) {
                        self.upsertProjectRecord(parsed)
                        let launched = data["launched"] as? Bool ?? false
                        if projectId == nil {
                            self.isCreatingProjectSession = false
                            self.activeProjectId = parsed.id
                            self.projectDraftMode = false
                            self.consumePendingDraftPrompt(for: parsed.id, fallbackPrompt: trimmed, autoPromoted: parsed.autoPromoted)
                            let queued = self.queuedProjectDraftPrompts
                            self.queuedProjectDraftPrompts.removeAll()
                            for nextPrompt in queued {
                                self.sendProjectChat(
                                    projectId: parsed.id,
                                    prompt: nextPrompt,
                                    explicitProject: true,
                                    autoPromote: false,
                                    fallbackAutopilot: false
                                )
                            }
                        }
                        if !launched {
                            self.workingProjectIds.insert(parsed.id)
                        } else {
                            self.workingProjectIds.remove(parsed.id)
                        }
                        self.sweepProjectMemoryCaches()
                        self.onStateChanged?()
                    } else if projectId == nil {
                        self.isCreatingProjectSession = false
                        self.queuedProjectDraftPrompts.removeAll()
                    }
                case .failure(let err):
                    self.pendingDraftProjectPrompt = nil
                    if projectId == nil {
                        self.isCreatingProjectSession = false
                        self.queuedProjectDraftPrompts.removeAll()
                    }
                    if let pid = projectId {
                        self.workingProjectIds.remove(pid)
                        self.appendProjectMessage(projectId: pid, isUser: false, text: err.localizedDescription, badge: "Error")
                    } else if !explicitProject {
                        if fallbackAutopilot {
                            self.startAutopilot(objective: trimmed)
                        } else {
                            self.sendBotChat(botId: "ceo-parent", prompt: trimmed)
                        }
                    } else {
                        self.appendLocalMessage(botId: "ceo-parent", isUser: false, text: err.localizedDescription, badge: "Error")
                    }
                }
            }
        }
    }

    func launchProject(projectId: String) {
        guard MeowAccSession.shared.canAccessProjects else { return }
        guard client.isReady else { return }
        workingProjectIds.insert(projectId)
        onStateChanged?()
        client.request("projects.launch", params: ["projectId": projectId]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                self.workingProjectIds.remove(projectId)
                switch result {
                case .success(let data):
                    if let rawProj = data["project"] as? [String: Any],
                       let parsed = StudioProjectRecord(rawProj) {
                        self.upsertProjectRecord(parsed)
                    }
                    self.refreshAutopilot()
                    self.refreshKanban()
                case .failure(let err):
                    self.appendProjectMessage(projectId: projectId, isUser: false, text: err.localizedDescription, badge: "Error")
                }
                self.onStateChanged?()
            }
        }
    }

    func abortProject(projectId: String) {
        guard client.isReady else { return }
        client.request("projects.abort", params: ["projectId": projectId]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                self.workingProjectIds.remove(projectId)
                if case .success(let data) = result,
                   let rawProj = data["project"] as? [String: Any],
                   let parsed = StudioProjectRecord(rawProj) {
                    self.upsertProjectRecord(parsed)
                } else {
                    self.refreshProjects()
                }
                self.refreshAutopilot()
                self.refreshKanban()
                self.onStateChanged?()
            }
        }
    }

    func renameProject(projectId: String, title: String) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, client.isReady else { return }
        client.request("projects.rename", params: ["projectId": projectId, "title": trimmed]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result,
                   let rawProj = data["project"] as? [String: Any],
                   let parsed = StudioProjectRecord(rawProj) {
                    self.upsertProjectRecord(parsed)
                    if let fc = data["fileCount"] as? Int {
                        self.projectFileCounts[parsed.id] = max(0, fc)
                    }
                    self.onStateChanged?()
                }
            }
        }
    }

    func reconcileProject(projectId: String) {
        guard client.isReady else { return }
        client.request("projects.reconcile", params: ["projectId": projectId]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result,
                   let report = data["report"] as? [String: Any] {
                    let overrides = report["userOverridesDetected"] as? Int ?? 0
                    let stale = report["staleArtifactsReopened"] as? Int ?? 0
                    let verified = report["verifiedArtifactsCount"] as? Int ?? 0
                    let note: String
                    if overrides > 0 || stale > 0 {
                        var parts: [String] = []
                        if overrides > 0 {
                            parts.append("\(overrides) manual edit\(overrides == 1 ? "" : "s") preserved")
                        }
                        if stale > 0 {
                            parts.append("\(stale) removed file\(stale == 1 ? "" : "s") reopened")
                        }
                        note = "Synced project folder — \(parts.joined(separator: ", "))."
                    } else {
                        note = verified > 0
                            ? "Project folder is up to date (\(verified) verified file\(verified == 1 ? "" : "s"))."
                            : "Project folder is up to date."
                    }
                    self.appendProjectMessage(projectId: projectId, isUser: false, text: note, badge: "Synced")
                    self.loadProjectThread(projectId: projectId)
                    self.onStateChanged?()
                }
            }
        }
    }

    func archiveProject(projectId: String) {
        guard client.isReady else { return }
        client.request("projects.archive", params: ["projectId": projectId]) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.evictProjectState(projectId)
                self.onStateChanged?()
            }
        }
    }

    func evictProjectState(_ projectId: String) {
        projects.removeAll { $0.id == projectId }
        projectThreads.removeValue(forKey: projectId)
        projectFileCounts.removeValue(forKey: projectId)
        projectRecentFiles.removeValue(forKey: projectId)
        workingProjectIds.remove(projectId)
        if activeProjectId == projectId {
            activeProjectId = nil
        }
    }

    func sweepProjectMemoryCaches(maxCachedThreads: Int = 64) {
        let validIds = Set(projects.map(\.id))
        for key in Array(projectThreads.keys) where !validIds.contains(key) && key != activeProjectId {
            projectThreads.removeValue(forKey: key)
        }
        for key in Array(projectFileCounts.keys) where !validIds.contains(key) {
            projectFileCounts.removeValue(forKey: key)
        }
        for key in Array(projectRecentFiles.keys) where !validIds.contains(key) {
            projectRecentFiles.removeValue(forKey: key)
        }
        if projectThreads.count > maxCachedThreads {
            let keep = Set(projects.prefix(maxCachedThreads).map(\.id))
            for key in Array(projectThreads.keys) where !keep.contains(key) && key != activeProjectId {
                projectThreads.removeValue(forKey: key)
            }
        }
    }

    func openProjectFolder(projectId: String) {
        guard let proj = projects.first(where: { $0.id == projectId }),
              !proj.workspacePath.isEmpty else { return }
        let url = URL(fileURLWithPath: proj.workspacePath, isDirectory: true)
        NSWorkspace.shared.open(url)
    }

    func appendProjectMessage(projectId: String, isUser: Bool, text: String, badge: String?) {
        var list = projectThreads[projectId] ?? []
        list.append(StudioBotMessage(
            id: UUID().uuidString,
            isUser: isUser,
            text: text,
            badge: badge,
            timestamp: Date()
        ))
        if list.count > 200 { list.removeFirst(list.count - 200) }
        projectThreads[projectId] = list
        onStateChanged?()
    }

    func upsertProjectRecord(_ record: StudioProjectRecord) {
        if let idx = projects.firstIndex(where: { $0.id == record.id }) {
            projects[idx] = record
        } else {
            projects.insert(record, at: 0)
        }
        projects.sort { $0.updatedAtMs > $1.updatedAtMs }
    }

    func consumePendingDraftPrompt(for projectId: String, fallbackPrompt: String? = nil, autoPromoted: Bool) {
        let text = pendingDraftProjectPrompt ?? fallbackPrompt
        pendingDraftProjectPrompt = nil
        guard let text, !text.isEmpty else { return }
        let existing = projectThreads[projectId] ?? []
        if existing.first(where: { $0.isUser && $0.text == text }) != nil {
            return
        }
        appendProjectMessage(
            projectId: projectId,
            isUser: true,
            text: text,
            badge: autoPromoted ? "Auto-Project" : nil
        )
    }

    func handleProjectUpdatedEvent(_ payload: [String: Any]) {
        guard let rawProj = payload["project"] as? [String: Any],
              let parsed = StudioProjectRecord(rawProj) else { return }
        upsertProjectRecord(parsed)
        if let fc = payload["fileCount"] as? Int {
            projectFileCounts[parsed.id] = max(0, fc)
        }
        if let rawFiles = payload["recentFiles"] as? [[String: Any]] {
            projectRecentFiles[parsed.id] = rawFiles.compactMap(StudioDeliverableFile.init)
        }
        if payload["created"] as? Bool == true {
            activeProjectId = parsed.id
            projectDraftMode = false
            consumePendingDraftPrompt(for: parsed.id, autoPromoted: parsed.autoPromoted)
        }
        onStateChanged?()
    }

    func handleProjectThreadUpdatedEvent(_ payload: [String: Any]) {
        guard let pid = payload["projectId"] as? String else { return }
        workingProjectIds.remove(pid)
        if let fc = payload["fileCount"] as? Int {
            projectFileCounts[pid] = max(0, fc)
        }
        if let rawFiles = payload["recentFiles"] as? [[String: Any]] {
            projectRecentFiles[pid] = rawFiles.compactMap(StudioDeliverableFile.init)
        }
        let rawOutcome = (payload["outcome"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let isErrorOutcome = rawOutcome.localizedCaseInsensitiveContains("error")
            || rawOutcome.localizedCaseInsensitiveContains("fail")
            || rawOutcome.localizedCaseInsensitiveContains("cancel")
            || rawOutcome.localizedCaseInsensitiveContains("timeout")
        let reply = (payload["reply"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let display = reply.isEmpty
            ? (isErrorOutcome ? "Turn ended (\(rawOutcome))." : "No reply returned.")
            : reply
        let badge = (payload["badge"] as? String) ?? (isErrorOutcome ? rawOutcome : nil)
        appendProjectMessage(projectId: pid, isUser: false, text: display, badge: badge)
    }

    func handleProjectArchivedEvent(_ payload: [String: Any]) {
        guard let pid = payload["projectId"] as? String else { return }
        evictProjectState(pid)
        onStateChanged?()
    }
}
