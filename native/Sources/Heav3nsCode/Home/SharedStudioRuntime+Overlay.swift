// [LAYER: UI]
import AppKit
import Foundation

extension SharedStudioRuntime {
    func ensureOverlayCoordinator() -> OverlayCoordinator {
        if let existing = overlayCoordinator { return existing }
        ensureStarted()
        let coord = OverlayCoordinator(sharedRuntime: client)
        coord.onOverlayActivationChanged = { [weak self] _ in
            Task { @MainActor in self?.onStateChanged?() }
        }
        coord.onRequestRuntimeRestart = { [weak self] in
            Task { @MainActor in self?.forceRestartRuntime() }
        }
        coord.startExternalPresenceMonitoring()
        overlayCoordinator = coord
        return coord
    }

    func forceRestartRuntime() {
        guard !isDisposed else { return }
        pendingRestartTask?.cancel()
        pendingRestartTask = nil
        restartPolicy.recordHealthyConnect()
        connectionStatus = "Restarting Studio runtime…"
        client.dispose()
        client = RuntimeClient()
        isStarted = true
        wireEvents()
        client.start(folder: studioFolder)
        overlayCoordinator?.rebindSharedRuntime(client)
        onStateChanged?()
    }

    func activateOverlay(showPanel: Bool = true) {
        let coord = ensureOverlayCoordinator()
        coord.activateOverlay(showPanel: showPanel)
        onStateChanged?()
    }

    func deactivateOverlay() {
        overlayCoordinator?.deactivateOverlay()
        onStateChanged?()
    }

    func toggleWindowOverlay() {
        guard MeowAccSession.shared.canAccessOverlay else {
            presentOverlayUpgradeAlert(feature: "Window Overlay")
            return
        }
        let coord = ensureOverlayCoordinator()
        if coord.isOverlayActive && coord.panelWindow.panel.isVisible {
            coord.setWindowOverlayVisible(false)
        } else {
            coord.setWindowOverlayVisible(true)
        }
        onStateChanged?()
    }

    func toggleHandsFreeVoice() {
        guard MeowAccSession.shared.canAccessOverlay else {
            presentOverlayUpgradeAlert(feature: "Hands-Free Voice Overlay")
            return
        }
        let coord = ensureOverlayCoordinator()
        let next = coord.state.voiceState == .idle
        coord.setHandsFreeActive(next)
        onStateChanged?()
    }

    private func presentOverlayUpgradeAlert(feature: String) {
        let alert = NSAlert()
        alert.messageText = "\(feature) is unavailable on Finance seats"
        alert.informativeText = "Finance seats are read-only for budgeting and statements. Ask your workspace owner to change your role to Engineer or Lead to unlock Overlay."
        alert.addButton(withTitle: "OK")
        _ = alert.runModal()
    }
}
