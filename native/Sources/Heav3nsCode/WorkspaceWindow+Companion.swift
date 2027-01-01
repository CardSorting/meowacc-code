// [LAYER: UI]
import AppKit
import Foundation

extension WorkspaceWindow {
    var companionWorkspaceID: String { folder.standardizedFileURL.path }

    func setupCompanionEcosystem() {
        companionStrip.onReviewApproval = { [weak self] in
            self?.showApprovalReview()
        }
        companionStrip.onOpenCheckpoints = { [weak self] in
            self?.showCheckpoints()
        }
        companionStrip.onOpenChess = { [weak self] in
            self?.openCenterChess()
        }
        companionStrip.onOpenWorkstations = { [weak self] in
            self?.showMultiAgentWorkstations()
        }
        companionStrip.onSelectAttentionMode = { [weak self] mode in
            self?.setAttentionMode(mode)
        }
        companionStrip.onTogglePauseMotion = { [weak self] in
            self?.toggleCompanionMotionPause()
        }
        centerChessView.onCloseToChat = { [weak self] in
            self?.closeCenterChess()
        }
        centerChessView.onReviewApproval = { [weak self] in
            self?.closeCenterChess()
            self?.showApprovalReview()
        }
        companionPrefsObserver = NotificationCenter.default.addObserver(
            forName: .companionPreferencesDidChange,
            object: CompanionPreferencesStore.shared,
            queue: .main
        ) { [weak self] _ in
            self?.syncCompanionTelemetry()
        }
        companionRegistryObserver = NotificationCenter.default.addObserver(
            forName: .companionWorkstationsDidChange,
            object: WorkspaceCompanionRegistry.shared,
            queue: .main
        ) { [weak self] _ in
            self?.refreshCompanionStripPresentation()
        }
        syncCompanionTelemetry()
    }

    func teardownCompanionEcosystem() {
        WorkspaceCompanionRegistry.shared.unregister(workspaceID: companionWorkspaceID)
        if let companionPrefsObserver {
            NotificationCenter.default.removeObserver(companionPrefsObserver)
            self.companionPrefsObserver = nil
        }
        if let companionRegistryObserver {
            NotificationCenter.default.removeObserver(companionRegistryObserver)
            self.companionRegistryObserver = nil
        }
        companionStrip.dispose()
    }

    /// Subordinate, read-only projection from verified runtime telemetry to the companion ecosystem.
    /// Failure-contained: presentation updates never block or alter execution behavior.
    func syncCompanionTelemetry() {
        let snapshot = ExecutionTelemetryProjector.project(
            workspaceID: companionWorkspaceID,
            workspaceName: folder.lastPathComponent,
            runs: runs,
            connected: client.isReady,
            pendingSubmission: pendingRequest != nil,
            cancelRequested: cancelRequested,
            uncertainSubmission: uncertainSubmission != nil,
            hasApprovalRequest: currentApproval != nil
        )
        lastTelemetrySnapshot = snapshot

        WorkspaceCompanionRegistry.shared.registerOrUpdate(
            WorkspaceCompanionEntry(
                workspaceID: companionWorkspaceID,
                workspaceName: folder.lastPathComponent,
                folderPath: folder.path,
                snapshot: snapshot,
                updatedAt: Date(),
                onFocus: { [weak self] in
                    self?.showWindow(nil)
                    self?.window?.makeKeyAndOrderFront(nil)
                },
                onStop: { [weak self] in
                    self?.stop()
                },
                onReviewApproval: { [weak self] in
                    self?.showWindow(nil)
                    self?.showApprovalReview()
                }
            )
        )
        refreshCompanionStripPresentation()
    }

    func refreshCompanionStripPresentation() {
        let snapshot = lastTelemetrySnapshot ?? .idle(
            workspaceID: companionWorkspaceID,
            workspaceName: folder.lastPathComponent,
            connected: client.isReady
        )
        let prefs = CompanionPreferencesStore.shared.preferences
        let activeCount = max(1, WorkspaceCompanionRegistry.shared.allEntries.count)
        companionStrip.setConversationTitle(chatTitle.stringValue)
        companionStrip.setCheckpointsEnabled(checkpointsButton.isEnabled)
        companionStrip.setLiveStatusDetail(chatState.stringValue)
        companionStrip.update(
            workspaceID: companionWorkspaceID,
            snapshot: snapshot,
            preferences: prefs,
            activeWorkspacesCount: activeCount
        )
        let companionID = prefs.companionID(for: companionWorkspaceID)
        centerChessView.updateCompanionAndTelemetry(profile: companionID.profile, snapshot: snapshot)
    }

    @objc func openCenterChess() {
        commitVoiceDictationImmediately()
        centerChessOpen = true
        centerInspectorOpen = false
        isContextMaximized = false
        showingInspector = true
        surfaces.selectedSegment = 0
        refreshCompanionStripPresentation()
        adapt()
        window?.makeFirstResponder(centerChessView.boardCanvas)
    }

    @objc func closeCenterChess() {
        guard centerChessOpen else { return }
        centerChessOpen = false
        adapt()
        window?.makeFirstResponder(composer)
    }

    @objc func toggleCenterChess() {
        if centerChessOpen { closeCenterChess() } else { openCenterChess() }
    }

    @objc func showCompanionWardrobe() {
        companionStrip.toggleQuickPopover()
    }

    @objc func showMultiAgentWorkstations() {
        showCompanionAtelier(tab: .workstations)
    }

    @objc func showAttentionErgonomics() {
        companionStrip.toggleQuickPopover()
    }

    func showCompanionAtelier(tab: CompanionAtelierWindow.Tab) {
        CompanionAtelierWindow.shared.present(
            tab: tab,
            workspaceID: companionWorkspaceID,
            workspaceName: folder.lastPathComponent,
            onReturn: { [weak self] in
                self?.showWindow(nil)
                self?.window?.makeKeyAndOrderFront(nil)
            }
        )
    }

    func setAttentionMode(_ mode: AttentionMode) {
        CompanionPreferencesStore.shared.update { $0.attentionMode = mode }
    }

    @objc func toggleCompanionMotionPause() {
        CompanionPreferencesStore.shared.update { $0.animationsPaused.toggle() }
    }
}
