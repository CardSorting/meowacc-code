// [LAYER: UI]
import AppKit
import Foundation

extension SharedStudioRuntime {
    var activeDirectSession: StudioDirectChatSession? {
        guard let activeDirectSessionId else { return nil }
        return directSessions.first { $0.id == activeDirectSessionId }
    }

    func refreshDirectSessions() {
        guard client.isReady else { return }
        client.request("direct.list") { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result {
                    if let ws = data["workspacePath"] as? String, !ws.isEmpty {
                        self.directChatWorkspacePath = ws
                    }
                    if let fc = data["fileCount"] as? Int {
                        self.directChatFileCount = max(0, fc)
                    }
                    if let rawFiles = data["recentFiles"] as? [[String: Any]] {
                        self.directChatRecentFiles = rawFiles.compactMap(StudioDeliverableFile.init)
                    }
                    if let lbl = data["locationLabel"] as? String, !lbl.isEmpty {
                        self.deliverablesLocationLabel = lbl
                    }
                    if let raw = data["sessions"] as? [[String: Any]] {
                        self.directSessions = raw.compactMap(StudioDirectChatSession.init)
                        if let activeId = self.activeDirectSessionId,
                           !self.directSessions.contains(where: { $0.id == activeId }) {
                            self.activeDirectSessionId = nil
                        }
                    }
                }
                self.onStateChanged?()
            }
        }
    }

    func loadDirectSessionThread(sessionId: String) {
        guard client.isReady else { return }
        client.request("direct.thread", params: ["sessionId": sessionId]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result {
                    if let rawSess = data["session"] as? [String: Any],
                       let parsed = StudioDirectChatSession(rawSess) {
                        self.upsertDirectSession(parsed)
                    }
                    if let fc = data["fileCount"] as? Int {
                        self.directChatFileCount = max(0, fc)
                    }
                    if let rawFiles = data["recentFiles"] as? [[String: Any]] {
                        self.directChatRecentFiles = rawFiles.compactMap(StudioDeliverableFile.init)
                    }
                    if let raw = data["messages"] as? [[String: Any]] {
                        let mapped: [StudioBotMessage] = raw.enumerated().compactMap { idx, item in
                            let role = (item["role"] as? String ?? "assistant").lowercased()
                            guard role != "system" else { return nil }
                            let content = item["content"] as? String ?? ""
                            guard !content.isEmpty else { return nil }
                            return StudioBotMessage(
                                id: "direct-\(sessionId)-\(idx)-\(content.hashValue)",
                                isUser: role == "user",
                                text: content,
                                badge: nil,
                                timestamp: Date()
                            )
                        }
                        if !mapped.isEmpty {
                            self.directThreads[sessionId] = mapped
                        }
                    }
                    self.onStateChanged?()
                }
            }
        }
    }

    func startNewDirectChat() {
        activeProjectId = nil
        projectDraftMode = false
        activeDirectSessionId = nil
        isCreatingDirectSession = false
        queuedDirectDraftPrompts.removeAll()
        onStateChanged?()
    }

    func selectDirectSession(_ sessionId: String) {
        activeProjectId = nil
        projectDraftMode = false
        activeDirectSessionId = sessionId
        loadDirectSessionThread(sessionId: sessionId)
        onStateChanged?()
    }

    /// Touchless Direct Chat send: creates an auto-titled session automatically on Turn 1,
    /// equips MAJO with all 33/33 single-agent native internal tools (Computer Use, Browser Use,
    /// Vision/Spatial, workspace skills/code/audit), and NEVER triggers task formation or swarming.
    func sendDirectSessionMessage(prompt: String) {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let targetSessionId = activeDirectSessionId
        if let sid = targetSessionId {
            appendDirectMessage(sessionId: sid, isUser: true, text: trimmed, badge: nil)
            guard client.isReady else {
                appendDirectMessage(sessionId: sid, isUser: false, text: "Studio runtime is still starting…", badge: "Queued")
                return
            }
            workingDirectSessionIds.insert(sid)
            onStateChanged?()
        } else {
            // Double-submit creation barrier: if a Turn-1 session creation RPC is already in flight,
            // queue the follow-up message (bounded to 4) so rapid ⌘↩ presses NEVER spawn duplicate sessions!
            if isCreatingDirectSession {
                if queuedDirectDraftPrompts.count < 4 {
                    queuedDirectDraftPrompts.append(trimmed)
                }
                return
            }
            pendingDraftDirectPrompt = trimmed
            guard client.isReady else {
                pendingDraftDirectPrompt = nil
                appendLocalMessage(botId: "ceo-parent", isUser: true, text: trimmed, badge: nil)
                appendLocalMessage(botId: "ceo-parent", isUser: false, text: "Studio runtime is still starting…", badge: "Queued")
                return
            }
            isCreatingDirectSession = true
            onStateChanged?()
        }

        var params: [String: Any] = ["prompt": trimmed]
        if let sid = targetSessionId { params["sessionId"] = sid }
        client.request("direct.chat", params: params) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                switch result {
                case .success(let data):
                    if let rawSess = data["session"] as? [String: Any],
                       let parsed = StudioDirectChatSession(rawSess) {
                        self.upsertDirectSession(parsed)
                        if targetSessionId == nil {
                            self.isCreatingDirectSession = false
                            self.activeDirectSessionId = parsed.id
                            self.consumePendingDraftDirectPrompt(for: parsed.id, fallbackPrompt: trimmed)
                            let queued = self.queuedDirectDraftPrompts
                            self.queuedDirectDraftPrompts.removeAll()
                            for nextPrompt in queued {
                                self.sendDirectSessionMessage(prompt: nextPrompt)
                            }
                        }
                        self.workingDirectSessionIds.insert(parsed.id)
                        self.sweepDirectSessionMemoryCaches()
                        self.onStateChanged?()
                    } else if targetSessionId == nil {
                        self.isCreatingDirectSession = false
                        self.queuedDirectDraftPrompts.removeAll()
                    }
                case .failure(let err):
                    self.pendingDraftDirectPrompt = nil
                    if targetSessionId == nil {
                        self.isCreatingDirectSession = false
                        self.queuedDirectDraftPrompts.removeAll()
                    }
                    if let sid = targetSessionId {
                        self.workingDirectSessionIds.remove(sid)
                        self.appendDirectMessage(sessionId: sid, isUser: false, text: err.localizedDescription, badge: "Error")
                    } else {
                        self.appendLocalMessage(botId: "ceo-parent", isUser: false, text: err.localizedDescription, badge: "Error")
                    }
                }
            }
        }
    }

    func renameDirectSession(sessionId: String, title: String) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, client.isReady else { return }
        client.request("direct.rename", params: ["sessionId": sessionId, "title": trimmed]) { [weak self] result in
            Task { @MainActor in
                guard let self else { return }
                if case .success(let data) = result,
                   let rawSess = data["session"] as? [String: Any],
                   let parsed = StudioDirectChatSession(rawSess) {
                    self.upsertDirectSession(parsed)
                    self.onStateChanged?()
                }
            }
        }
    }

    func archiveDirectSession(sessionId: String) {
        guard client.isReady else { return }
        client.request("direct.archive", params: ["sessionId": sessionId]) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.evictDirectSessionState(sessionId)
                self.onStateChanged?()
            }
        }
    }

    func evictDirectSessionState(_ sessionId: String) {
        directSessions.removeAll { $0.id == sessionId }
        directThreads.removeValue(forKey: sessionId)
        workingDirectSessionIds.remove(sessionId)
        if activeDirectSessionId == sessionId {
            activeDirectSessionId = nil
        }
    }

    func sweepDirectSessionMemoryCaches(maxCachedThreads: Int = 64) {
        let validIds = Set(directSessions.map(\.id))
        for key in Array(directThreads.keys) where !validIds.contains(key) && key != activeDirectSessionId {
            directThreads.removeValue(forKey: key)
        }
        if directThreads.count > maxCachedThreads {
            let keep = Set(directSessions.prefix(maxCachedThreads).map(\.id))
            for key in Array(directThreads.keys) where !keep.contains(key) && key != activeDirectSessionId {
                directThreads.removeValue(forKey: key)
            }
        }
    }

    func openDirectChatFolder() {
        let targetPath = resolvedDirectChatFolderPath()
        let url = URL(fileURLWithPath: targetPath, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        NSWorkspace.shared.open(url)
    }

    func resolvedDirectChatFolderPath() -> String {
        if !directChatWorkspacePath.isEmpty {
            return directChatWorkspacePath
        }
        let home = FileManager.default.homeDirectoryForCurrentUser
        let desktopDirect = home.appendingPathComponent("Desktop/MAJO/Direct Chat", isDirectory: true)
        let homeDirect = home.appendingPathComponent("MAJO/Direct Chat", isDirectory: true)
        if (try? FileManager.default.createDirectory(at: desktopDirect, withIntermediateDirectories: true)) != nil {
            return desktopDirect.path
        }
        try? FileManager.default.createDirectory(at: homeDirect, withIntermediateDirectories: true)
        return homeDirect.path
    }

    func openDeliverableFile(path: String) {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        NSWorkspace.shared.open(URL(fileURLWithPath: trimmed))
    }

    func copyFolderPathToClipboard(_ path: String) {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(trimmed, forType: .string)
    }

    func appendDirectMessage(sessionId: String, isUser: Bool, text: String, badge: String?) {
        var list = directThreads[sessionId] ?? []
        list.append(StudioBotMessage(
            id: UUID().uuidString,
            isUser: isUser,
            text: text,
            badge: badge,
            timestamp: Date()
        ))
        if list.count > 200 { list.removeFirst(list.count - 200) }
        directThreads[sessionId] = list
        onStateChanged?()
    }

    func upsertDirectSession(_ record: StudioDirectChatSession) {
        if let idx = directSessions.firstIndex(where: { $0.id == record.id }) {
            directSessions[idx] = record
        } else {
            directSessions.insert(record, at: 0)
        }
        directSessions.sort { $0.updatedAtMs > $1.updatedAtMs }
    }

    func consumePendingDraftDirectPrompt(for sessionId: String, fallbackPrompt: String? = nil) {
        let text = pendingDraftDirectPrompt ?? fallbackPrompt
        pendingDraftDirectPrompt = nil
        guard let text, !text.isEmpty else { return }
        let existing = directThreads[sessionId] ?? []
        if existing.first(where: { $0.isUser && $0.text == text }) != nil {
            return
        }
        appendDirectMessage(sessionId: sessionId, isUser: true, text: text, badge: nil)
    }

    func handleDirectSessionUpdatedEvent(_ payload: [String: Any]) {
        guard let rawSess = payload["session"] as? [String: Any],
              let parsed = StudioDirectChatSession(rawSess) else { return }
        upsertDirectSession(parsed)
        if !parsed.workspacePath.isEmpty {
            directChatWorkspacePath = parsed.workspacePath
        }
        if payload["created"] as? Bool == true && activeProjectId == nil && !projectDraftMode {
            activeDirectSessionId = parsed.id
            consumePendingDraftDirectPrompt(for: parsed.id)
        }
        onStateChanged?()
    }

    func handleDirectThreadUpdatedEvent(_ payload: [String: Any]) {
        guard let sid = payload["sessionId"] as? String else { return }
        workingDirectSessionIds.remove(sid)
        if let fc = payload["fileCount"] as? Int {
            directChatFileCount = max(0, fc)
        }
        if let rawFiles = payload["recentFiles"] as? [[String: Any]] {
            directChatRecentFiles = rawFiles.compactMap(StudioDeliverableFile.init)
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
        let badge: String? = (isErrorOutcome || reply.isEmpty) ? (rawOutcome.isEmpty ? "Error" : rawOutcome) : nil
        appendDirectMessage(sessionId: sid, isUser: false, text: display, badge: badge)
    }

    func handleDirectSessionArchivedEvent(_ payload: [String: Any]) {
        guard let sid = payload["sessionId"] as? String else { return }
        evictDirectSessionState(sid)
        onStateChanged?()
    }
}
