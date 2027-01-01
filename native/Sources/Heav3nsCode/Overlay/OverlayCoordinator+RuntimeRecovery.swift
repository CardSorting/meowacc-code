// [LAYER: UI]
import AppKit
import Foundation

/// Runtime startup watchdog, reconnect/restart orchestration, and 1-click quota/failover recovery
/// for `OverlayCoordinator`. Keeps the Overlay from sitting silently in `"Starting runtime…"` or
/// swallowing quota/provider errors during Computer Use runs.
extension OverlayCoordinator {
    func wireRuntimeObservers() {
        if let existing = runtimeObserverToken {
            runtime.removeObservers(existing)
            runtimeObserverToken = nil
        }
        if ownsRuntime {
            runtime.onBrowserAuthURL = { url in
                NSWorkspace.shared.open(url)
            }
        }
        runtimeObserverToken = runtime.addObservers(
            onConnection: { [weak self] msg in
                guard let self else { return }
                self.state.setConnection(status: msg, connected: self.runtime.isReady)
                if self.runtime.isReady {
                    self.syncRuntimeStateOnActivation()
                } else if let failure = self.runtime.lastFailureMessage, !failure.isEmpty {
                    self.stopRuntimeStartupWatchdog()
                    self.presentRuntimeDisconnectAlert(message: failure)
                }
            },
            onEvent: { [weak self] event in
                self?.handleRuntimeEvent(event)
            },
            onExit: { [weak self] in
                guard let self else { return }
                if self.ownsRuntime {
                    self.stopRuntimeStartupWatchdog()
                    let msg = self.runtime.lastFailureMessage ?? "HEAV3NS runtime process exited unexpectedly."
                    self.presentRuntimeDisconnectAlert(message: msg)
                }
            },
            onNotice: { [weak self] notice in
                self?.state.recordAudit(category: "runtime", message: notice)
            },
            onBrowserAuthURL: { [weak self] url in
                guard let self else { return }
                if url.host == "auth.x.ai" || url.host == "accounts.x.ai" {
                    self.state.setXaiPendingBrowserURL(url)
                    if self.state.xaiPendingDeviceCode == nil {
                        self.state.setXaiSignInState(
                            inProgress: true,
                            message: "Finish signing in with xAI Grok in your browser (or click Open Browser / Copy Link)."
                        )
                    }
                    self.state.recordAudit(category: "auth", message: "Opened xAI Grok OAuth URL in browser")
                } else {
                    self.state.setCodexSignInState(
                        inProgress: true,
                        message: "Finish signing in with ChatGPT in your browser…"
                    )
                    self.state.recordAudit(category: "auth", message: "Opened ChatGPT Codex OAuth authorization URL in browser")
                }
            }
        )
    }

    func wireAlertBannerCallbacks() {
        let banner = panelWindow.hudView.alertBanner
        banner.onRestartRuntime = { [weak self] in self?.restartOverlayRuntime() }
        banner.onSwitchFallback = { [weak self] in self?.switchToRecommendedFallbackAndRetry() }
        banner.onOpenSettings = { [weak self] in
            guard let self else { return }
            self.state.setExpanded(true)
            self.state.setActiveTab(.settings)
            self.refreshAllPrimaryProviderKeys()
        }
        banner.onRetryLastPrompt = { [weak self] in self?.retryLastFailedPrompt() }
        banner.onCopyDiagnostics = { [weak self] in self?.copyRuntimeDiagnosticsToClipboard() }
        banner.onDismiss = { [weak self] in self?.state.setRuntimeAlert(nil) }
    }

    func syncRuntimeStateOnActivation() {
        if runtime.isReady {
            stopRuntimeStartupWatchdog()
            state.setRuntimeWaitSeconds(0)
            state.setConnection(status: "Connected", connected: true)
            if state.runtimeAlert?.kind == .runtimeStarting || state.runtimeAlert?.kind == .runtimeDisconnected {
                state.setRuntimeAlert(nil)
            }
            if isOverlayActive {
                attachOverlayHostToRuntime()
            }
            loadModelsCatalog()
            refreshAllPrimaryProviderKeys()
            refreshStorageStatus()
            refreshQueueOverview()
            observeScreenNow(syncToRuntime: true)
            return
        }

        if let failure = runtime.lastFailureMessage, !failure.isEmpty {
            stopRuntimeStartupWatchdog()
            presentRuntimeDisconnectAlert(message: failure)
        } else {
            state.setConnection(status: runtime.lastConnectionMessage, connected: false)
            startRuntimeStartupWatchdog()
        }
    }

    func startRuntimeStartupWatchdog() {
        guard NSClassFromString("XCTestCase") == nil else { return }
        if runtimeStartupTimer != nil { return }
        runtimeStartupStartedAt = Date()
        state.setRuntimeWaitSeconds(0)
        runtimeStartupTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            guard let self else { return }
            if self.runtime.isReady {
                self.stopRuntimeStartupWatchdog()
                self.syncRuntimeStateOnActivation()
                return
            }
            if let failure = self.runtime.lastFailureMessage, !failure.isEmpty {
                self.stopRuntimeStartupWatchdog()
                self.presentRuntimeDisconnectAlert(message: failure)
                return
            }
            let elapsed = max(0, Int(Date().timeIntervalSince(self.runtimeStartupStartedAt ?? Date())))
            self.state.setRuntimeWaitSeconds(elapsed)
            if elapsed >= 4 {
                self.state.setConnection(status: "Starting runtime (\(elapsed)s)…", connected: false)
            }
        }
    }

    func stopRuntimeStartupWatchdog() {
        runtimeStartupTimer?.invalidate()
        runtimeStartupTimer = nil
        runtimeStartupStartedAt = nil
    }

    func presentRuntimeDisconnectAlert(message: String) {
        let clean = RuntimeClient.redactSensitiveText(message)
        state.setAgentRunning(false)
        state.setConnection(status: clean, connected: false)
        let diag = runtime.lastDiagnosticTail.trimmingCharacters(in: .whitespacesAndNewlines)
        let detail = diag.isEmpty || clean.contains(diag.prefix(32))
            ? clean
            : "\(clean) (\(String(diag.suffix(180))))"
        state.setRuntimeAlert(OverlayRuntimeAlert(
            kind: .runtimeDisconnected,
            severity: .error,
            title: "Runtime Disconnected",
            detail: detail,
            remediation: "Click Restart Runtime to relaunch heav3ns-micro, or Copy Diagnostics to inspect why the bridge exited.",
            providerId: nil,
            providerLabel: nil,
            modelId: nil,
            recommendedFallbackProvider: nil,
            recommendedFallbackLabel: nil,
            recommendedFallbackModel: nil,
            failedPrompt: nil,
            canRetry: false
        ))
        state.recordAudit(category: "runtime", message: "Runtime disconnected: \(clean)")
    }

    func rebindSharedRuntime(_ newRuntime: RuntimeClient) {
        if let token = runtimeObserverToken {
            runtime.removeObservers(token)
            runtimeObserverToken = nil
        }
        runtime = newRuntime
        wireRuntimeObservers()
        if isOverlayActive {
            syncRuntimeStateOnActivation()
        }
    }

    func restartOverlayRuntime() {
        stopRuntimeStartupWatchdog()
        state.setAgentRunning(false)
        state.setRuntimeAlert(nil)
        state.setRuntimeWaitSeconds(0)
        state.setConnection(status: "Restarting runtime…", connected: false)

        if ownsRuntime {
            if let token = runtimeObserverToken {
                runtime.removeObservers(token)
                runtimeObserverToken = nil
            }
            runtime.onDesktopExec = nil
            runtime.onBrowserAuthURL = nil
            runtime.dispose()
            let fresh = RuntimeClient(binaryOverride: standaloneBinaryOverride)
            runtime = fresh
            wireRuntimeObservers()
            startRuntimeStartupWatchdog()
            fresh.start()
        } else {
            onRequestRuntimeRestart?()
            startRuntimeStartupWatchdog()
        }
    }

    func switchToRecommendedFallbackAndRetry() {
        guard let alert = state.runtimeAlert,
              let targetProvider = alert.recommendedFallbackProvider,
              let targetModel = alert.recommendedFallbackModel else {
            state.setActiveTab(.settings)
            return
        }
        let promptToRetry = alert.failedPrompt
        let label = alert.recommendedFallbackLabel ?? targetProvider
        state.setRuntimeAlert(nil)
        state.appendTranscript(
            isUser: false,
            text: "Switching to \(label) (\(targetModel))…"
        )
        runtime.request("models.select", params: [
            "provider": targetProvider,
            "model": targetModel,
            "reasoningEffort": state.reasoningEffort
        ]) { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                self.applyModelsCatalogPayload(payload)
                self.refreshProviderKeyStatus(provider: targetProvider)
                if let prompt = promptToRetry, !prompt.isEmpty {
                    self.submitInstruction(prompt)
                }
            case .failure(let err):
                self.state.setRuntimeAlert(OverlayRuntimeAlert.classifyFailure(
                    failureObj: nil,
                    rawError: "Failed switching to \(label): \(err.localizedDescription)",
                    activeProvider: targetProvider,
                    activeModel: targetModel,
                    availableModels: self.state.availableModels,
                    failedPrompt: promptToRetry
                ))
            }
        }
    }

    func retryLastFailedPrompt() {
        guard let prompt = state.runtimeAlert?.failedPrompt ?? state.lastSubmittedPrompt,
              !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        state.setRuntimeAlert(nil)
        submitInstruction(prompt)
    }

    func copyRuntimeDiagnosticsToClipboard() {
        let diag = [
            "Connection Status: \(state.connectionStatus)",
            "Runtime Ready: \(runtime.isReady)",
            "Owns Runtime: \(ownsRuntime)",
            "Last Failure: \(runtime.lastFailureMessage ?? "none")",
            "Stderr Tail: \(runtime.lastDiagnosticTail.isEmpty ? "none" : String(runtime.lastDiagnosticTail.suffix(600)))",
            "",
            state.formattedAuditTrace()
        ].joined(separator: "\n")
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(diag, forType: .string)
        state.appendTranscript(isUser: false, text: "Copied runtime diagnostics & audit trace to clipboard.")
    }

    func handleExternalBotFailure(botId: String, errorText: String) {
        let clean = RuntimeClient.redactSensitiveText(errorText)
        let alert = OverlayRuntimeAlert.classifyFailure(
            failureObj: nil,
            rawError: "[\(botId)] \(clean)",
            activeProvider: state.activeProvider,
            activeModel: state.activeModel,
            availableModels: state.availableModels,
            failedPrompt: nil
        )
        state.setRuntimeAlert(alert)
        state.recordAudit(category: "error", message: "Bot \(botId) failed: \(clean)")
        if !state.isExpanded && isOverlayActive {
            panelWindow.apply(state: state)
        }
    }
}
