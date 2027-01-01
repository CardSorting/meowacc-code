// [LAYER: UI]
import AppKit
import Foundation

extension WorkspaceWindow {
    var canShowWorkspaceHygiene: Bool {
        client.isReady && client.capabilities.contains("workspace-hygiene-v1") && !switchingConversation && !closing
    }

    @objc func showWorkspaceHygiene() {
        guard canShowWorkspaceHygiene else { return }
        inspect(.workspaceHygiene)
    }

    func inspectWorkspaceHygiene() {
        prepareInspection(title: "Workspace Hygiene & Auto-Sweeper", file: nil, contextSummary: true)
        inspection.font = .systemFont(ofSize: 14)
        guard canShowWorkspaceHygiene else {
            inspectionFailed(BridgeError.message("Workspace hygiene is unavailable. Reconnect to a supported runtime."), initial: true)
            return
        }
        let generation = inspectionGeneration
        let source = client
        source.request("hygiene.audit", params: [:]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing, self.inspectionGeneration == generation else { return }
            switch result {
            case .success(let data):
                self.renderWorkspaceHygienePayload(data)
            case .failure(let error):
                self.inspectionFailed(error, initial: true)
            }
        }
    }

    @objc func runWorkspaceHygieneSweepNow() {
        runWorkspaceHygieneSweep(force: true)
    }

    func runWorkspaceHygieneSweep(force: Bool = false) {
        guard canShowWorkspaceHygiene else {
            showNotice("Connect to MEOWACC before running a workspace cache sweep.")
            return
        }
        guard !hasWork else {
            showNotice("Wait for active work to finish before sweeping workspace build caches.")
            return
        }
        showNotice("Sweeping stale build caches and checking .git health…")
        let source = client
        source.request("hygiene.sweep", params: ["force": force]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                if let details = WorkspaceHygieneDetails(data) {
                    self.showNotice(details.noticeSummary(automatic: false) ?? details.report.summary)
                    if case .workspaceHygiene = self.inspectionHistory.current {
                        self.renderWorkspaceHygienePayload(data)
                    }
                } else {
                    self.showNotice("Workspace hygiene sweep completed.")
                }
                self.refreshNavigation()
            case .failure(let error):
                self.showNotice("Workspace sweep failed: \(error.localizedDescription)")
            }
        }
    }

    @objc func toggleWorkspaceHygieneSchedule() {
        guard canShowWorkspaceHygiene else { return }
        let source = client
        source.request("hygiene.status", params: [:]) { [weak self, weak source] statusResult in
            guard let self, let source, self.client === source, !self.closing else { return }
            let currentlyEnabled: Bool
            if case .success(let data) = statusResult {
                currentlyEnabled = data["enabled"] as? Bool ?? true
            } else {
                currentlyEnabled = true
            }
            let nextEnabled = !currentlyEnabled
            source.request("hygiene.configure", params: ["enabled": nextEnabled, "persist": true]) { [weak self, weak source] result in
                guard let self, let source, self.client === source, !self.closing else { return }
                switch result {
                case .success:
                    self.showNotice(nextEnabled ? "Workspace Auto-Sweeper enabled (default 6h schedule)." : "Workspace Auto-Sweeper paused.")
                    if case .workspaceHygiene = self.inspectionHistory.current {
                        self.inspectWorkspaceHygiene()
                    }
                case .failure(let error):
                    self.showNotice("Could not update Auto-Sweeper schedule: \(error.localizedDescription)")
                }
            }
        }
    }

    func handleHygieneUpdatedEvent(_ payload: [String: Any]) {
        let automatic = payload["automatic"] as? Bool ?? false
        if let details = WorkspaceHygieneDetails(payload) {
            if let notice = details.noticeSummary(automatic: automatic) {
                showNotice(notice)
            }
            if case .workspaceHygiene = inspectionHistory.current {
                renderWorkspaceHygienePayload(payload)
            }
        }
    }

    func performWorkspaceHygieneAction(at index: Int) {
        switch index {
        case 0: runWorkspaceHygieneSweep(force: false)
        case 1: runWorkspaceHygieneSweep(force: true)
        case 2: toggleWorkspaceHygieneSchedule()
        case 3: inspectWorkspaceHygiene()
        default: break
        }
    }

    private func renderWorkspaceHygienePayload(_ data: [String: Any]) {
        guard let details = WorkspaceHygieneDetails(data) else {
            if let text = data["text"] as? String {
                inspection.string = text
                inspection.scrollToBeginningOfDocument(nil)
                pageLabel.stringValue = "Workspace Hygiene · Reload to update"
                return
            }
            inspectionFailed(BridgeError.message("The workspace hygiene report could not be read. Use Reload to try again."), initial: true)
            return
        }
        inspection.textStorage?.setAttributedString(details.attributedText)
        inspection.scrollToBeginningOfDocument(nil)
        pageLabel.stringValue = details.observed
        pageLabel.toolTip = details.observed
        relatedEvidence.removeAllItems()
        relatedEvidence.addItems(withTitles: ["Hygiene Actions…"] + details.inlineActionTitles)
        relatedEvidence.setAccessibilityLabel("Workspace Hygiene Actions")
        relatedEvidence.toolTip = "Sweep stale build caches, run a deep forced sweep, or pause/enable the Auto-Sweeper schedule"
        relatedEvidence.isHidden = false
    }
}
