// [LAYER: UI]
import AppKit
import Foundation

/// Sovereign authentication & credential management extension for `OverlayCoordinator`:
/// - ChatGPT / OpenAI Codex OAuth (`openai-codex` via shared `~/.heav3ns/accounts.json`, PKCE browser sign-in, multi-account switcher & auto-failover)
/// - Claude Auth (`claude-subscription` OAuth / `claude setup-token` `sk-ant-oat01-…`, 1-click import from `~/.claude/.credentials.json` or `CLAUDE_CODE_OAUTH_TOKEN`)
/// - OpenAI API Key & Multi-Provider Vault (`openai`, `openrouter`, `anthropic`, `google`, `xai`) with live zero-token `/models` verification.
extension OverlayCoordinator {
    static let managedKeyProviders: [(id: String, label: String, placeholder: String, dashboardURL: String)] = [
        ("openai", "OpenAI API Key (GPT-6.3 Astra)", "sk-proj-… (paste OpenAI API key)", "https://platform.openai.com/api-keys"),
        ("claude-subscription", "Claude Auth (Subscription OAuth Token)", "sk-ant-oat01-… (from 'claude setup-token')", "https://claude.ai/settings"),
        ("anthropic", "Anthropic API Key (Claude)", "sk-ant-api03-… (paste Anthropic API key)", "https://console.anthropic.com/settings/keys"),
        ("gemini", "Google Gemini", "AIza… (paste Gemini API key)", "https://aistudio.google.com/apikey"),
        ("deepseek", "DeepSeek", "sk-… (paste DeepSeek API key)", "https://platform.deepseek.com/api_keys"),
        ("openrouter", "OpenRouter", "sk-or-v1-… (paste OpenRouter key)", "https://openrouter.ai/keys"),
        ("xai", "xAI (Grok)", "xai-… (paste xAI API key)", "https://console.x.ai"),
        ("groq", "Groq", "gsk_… (paste Groq API key)", "https://console.groq.com/keys"),
        ("mistral", "Mistral AI", "Paste Mistral API key", "https://console.mistral.ai/api-keys"),
        ("qwen", "Alibaba Qwen (DashScope)", "sk-… (paste DashScope API key)", "https://dashscope.console.aliyun.com/apiKey"),
        ("moonshot", "Moonshot Kimi", "sk-… (paste Moonshot API key)", "https://platform.moonshot.ai/console/api-keys"),
        ("codewhale", "Codewhale", "Paste Codewhale API key", "https://codewhale.net"),
        ("opencode", "OpenCode Zen", "Paste OpenCode API key", "https://opencode.ai/zen")
    ]

    func wireCredentialCallbacks() {
        let hud = panelWindow.hudView
        hud.onSelectKeyProvider = { [weak self] provider in
            self?.state.setSelectedKeyProvider(provider)
            self?.refreshProviderKeyStatus(provider: provider)
        }
        hud.onSaveApiKey = { [weak self] provider, rawKey in
            self?.saveProviderApiKey(provider: provider, rawKey: rawKey)
        }
        hud.onClearApiKey = { [weak self] provider in
            self?.clearProviderApiKey(provider: provider)
        }
        hud.onVerifyApiKey = { [weak self] provider, candidateKey in
            self?.verifyProviderApiKey(provider: provider, candidateKey: candidateKey)
        }
        hud.onOpenApiKeyDashboard = { [weak self] provider in
            self?.openProviderApiKeyDashboard(provider: provider)
        }
        hud.onActivateKeyProvider = { [weak self] provider in
            self?.activateApiKeyProvider(provider)
        }
        hud.onOpenApiKeySettings = { [weak self] in
            guard let self else { return }
            let active = self.state.activeProvider.lowercased()
            let keyTargets = Set(Self.managedKeyProviders.map(\.id))
            self.state.setSelectedKeyProvider(keyTargets.contains(active) ? active : "openai")
            self.state.setActiveTab(.settings)
            self.refreshAllPrimaryProviderKeys()
            DispatchQueue.main.async {
                self.panelWindow.hudView.focusApiKeyField()
            }
        }
        hud.onCodexSignIn = { [weak self] in
            guard let self else { return }
            if self.state.isCodexSigningIn {
                self.cancelCodexSignIn()
            } else {
                self.signInCodexAccount()
            }
        }
        hud.onCodexSwitchAccount = { [weak self] accountId in
            self?.switchCodexAccount(id: accountId)
        }
        hud.onCodexToggleAutoSwitch = { [weak self] enabled in
            self?.toggleCodexAutoSwitch(enabled)
        }
        hud.onCodexSignOut = { [weak self] in
            self?.signOutCodexAccount()
        }
        hud.onCodexActivate = { [weak self] in
            self?.activateCodexProvider()
        }
        hud.xaiAuthSection.onSignIn = { [weak self] in
            guard let self else { return }
            if self.state.isXaiSigningIn {
                self.cancelXaiSignIn()
            } else {
                self.signInXaiAccount()
            }
        }
        hud.xaiAuthSection.onDeviceSignIn = { [weak self] in
            self?.startXaiDeviceSignIn()
        }
        hud.xaiAuthSection.onCheckUsage = { [weak self] in
            self?.refreshXaiUsage()
        }
        hud.xaiAuthSection.onOpenBrowser = { [weak self] in
            guard let url = self?.state.xaiPendingBrowserURL else { return }
            if !NSWorkspace.shared.open(url) {
                self?.state.setXaiSignInState(inProgress: true, message: "Browser could not open — click Copy Link and paste into Chrome/Safari.")
            }
        }
        hud.xaiAuthSection.onCopyLink = { [weak self] in
            guard let url = self?.state.xaiPendingBrowserURL else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(url.absoluteString, forType: .string)
            self?.state.setXaiSignInState(inProgress: true, message: "Copied xAI sign-in URL to clipboard — paste it into your browser to finish.")
        }
        hud.xaiAuthSection.onPasteRedirectURL = { [weak self] in
            self?.promptPasteXaiRedirectURL()
        }
        if xaiAccountsObserver == nil {
            xaiAccountsObserver = NotificationCenter.default.addObserver(forName: .xaiAccountsDidChange, object: nil, queue: .main) { [weak self] note in
                guard let self, (note.object as AnyObject?) !== self else { return }
                if let badge = note.userInfo?["usageBadge"] as? String {
                    self.state.setXaiUsageBadge(badge)
                }
                self.refreshXaiAccounts()
                self.loadModelsCatalog()
            }
        }
        hud.xaiAuthSection.onImportCli = { [weak self] in
            self?.importXaiGrokCliAuth()
        }
        hud.xaiAuthSection.onSwitchAccount = { [weak self] accountId in
            self?.switchXaiAccount(id: accountId)
        }
        hud.xaiAuthSection.onToggleAutoSwitch = { [weak self] enabled in
            self?.toggleXaiAutoSwitch(enabled)
        }
        hud.xaiAuthSection.onSignOut = { [weak self] in
            self?.signOutXaiAccount()
        }
        hud.xaiAuthSection.onActivate = { [weak self] in
            self?.activateXaiOAuthProvider()
        }
        hud.onClaudeImportCli = { [weak self] in
            self?.importClaudeCliAuth()
        }
        hud.onClaudePasteToken = { [weak self] in
            guard let self else { return }
            self.state.setSelectedKeyProvider("claude-subscription")
            self.state.setActiveTab(.settings)
            self.refreshProviderKeyStatus(provider: "claude-subscription")
            DispatchQueue.main.async {
                self.panelWindow.hudView.focusApiKeyField()
            }
        }
        hud.onClaudeActivate = { [weak self] in
            self?.activateClaudeSubscription()
        }
    }

    func refreshAllPrimaryProviderKeys() {
        refreshCodexAccounts()
        refreshXaiAccounts()
        refreshProviderKeyStatus(provider: "openai")
        refreshProviderKeyStatus(provider: "claude-subscription")
        refreshProviderKeyStatus(provider: "anthropic")
        refreshProviderKeyStatus(provider: "xai")
        let active = state.activeProvider
        if !active.isEmpty,
           !["openai", "openai-codex", "xai", "xai-auth", "claude-subscription", "claude-subscription-directsdk-experimental", "anthropic", "scripted"].contains(active) {
            refreshProviderKeyStatus(provider: active)
        }
    }

    // MARK: - ChatGPT / OpenAI Codex OAuth (Shared ~/.heav3ns/accounts.json)

    func refreshCodexAccounts() {
        guard runtime.isReady else { return }
        runtime.request("accounts") { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setCodexAccountList(list)
            }
        }
    }

    func signInCodexAccount() {
        guard runtime.isReady, !state.isCodexSigningIn else { return }
        state.setCodexSignInState(inProgress: true, message: "Opening ChatGPT sign-in in your browser…")
        runtime.request("signIn") { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                if let list = ChatGPTAccountList(payload) {
                    self.state.setCodexAccountList(list)
                } else {
                    self.refreshCodexAccounts()
                }
                let added = (payload["account"] as? [String: Any])?["label"] as? String
                let isolatedNote = self.state.providerKeyStatuses["openai"]?.configured == true
                    ? " OpenAI API key stays saved separately."
                    : ""
                let msg = (added.map { "Signed in as \"\($0)\" (Codex OAuth active)." } ?? "Signed in with ChatGPT Codex OAuth.") + isolatedNote
                self.state.setCodexSignInState(inProgress: false, message: msg)
                self.state.recordAudit(category: "auth", message: msg)
                self.loadModelsCatalog()
                self.selectModel(provider: "openai-codex", model: "gpt-6.3-astra")
            case .failure(let err):
                self.state.setCodexSignInState(inProgress: false, message: err.localizedDescription)
            }
        }
    }

    func cancelCodexSignIn() {
        guard runtime.isReady else { return }
        state.setCodexSignInState(inProgress: false, message: "Cancelled ChatGPT sign-in.")
        runtime.request("cancel") { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setCodexAccountList(list)
            }
        }
    }

    func switchCodexAccount(id: String) {
        guard runtime.isReady, !id.isEmpty else { return }
        runtime.request("switch", params: ["account": id]) { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setCodexAccountList(list)
                self?.state.setCodexSignInState(inProgress: false, message: "Switched active Codex account.")
                self?.state.recordAudit(category: "auth", message: "Switched active ChatGPT Codex account")
            }
        }
    }

    func toggleCodexAutoSwitch(_ enabled: Bool) {
        guard runtime.isReady else { return }
        runtime.request("setAuto", params: ["enabled": enabled]) { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setCodexAccountList(list)
            }
        }
    }

    func signOutCodexAccount() {
        guard runtime.isReady else { return }
        runtime.request("signOut", params: ["all": false]) { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setCodexAccountList(list)
                self?.state.setCodexSignInState(inProgress: false, message: "Signed out of active ChatGPT account.")
                self?.state.recordAudit(category: "auth", message: "Signed out of active ChatGPT Codex account")
                self?.loadModelsCatalog()
            }
        }
    }

    func activateCodexProvider() {
        selectModel(provider: "openai-codex", model: "gpt-6.3-astra")
        state.setCodexSignInState(inProgress: false, message: "Active provider set to OpenAI Codex (gpt-6.3-astra).")
    }

    // MARK: - xAI Grok OAuth (Shared ~/.heav3ns/xai-accounts.json & ~/.grok/auth.json)

    func refreshXaiAccounts() {
        guard runtime.isReady else { return }
        runtime.request("xai.accounts") { [weak self] res in
            guard let self else { return }
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self.state.setXaiAccountList(list)
                if list.active != nil {
                    self.maybeAutoRefreshXaiUsageIfStale()
                }
            }
        }
    }

    func broadcastOverlayXaiAccountChange(usageBadge: String? = nil) {
        var info: [AnyHashable: Any] = [:]
        if let badge = usageBadge ?? state.xaiUsageBadge { info["usageBadge"] = badge }
        NotificationCenter.default.post(name: .xaiAccountsDidChange, object: self, userInfo: info)
    }

    func maybeAutoRefreshXaiUsageIfStale() {
        guard runtime.isReady, !state.isXaiSigningIn else { return }
        if let last = lastXaiUsageFetchAt, Date().timeIntervalSince(last) < 60 { return }
        lastXaiUsageFetchAt = Date()
        runtime.request("xai.usage") { [weak self] res in
            guard let self, case .success(let payload) = res,
                  let badge = payload["badge"] as? String else { return }
            self.state.setXaiUsageBadge(badge)
            self.broadcastOverlayXaiAccountChange(usageBadge: badge)
        }
    }

    func promptPasteXaiRedirectURL() {
        guard runtime.isReady, state.isXaiSigningIn else { return }
        let alert = NSAlert()
        alert.messageText = "Complete xAI Sign-In via Redirect URL"
        alert.informativeText = "Paste the full browser callback URL (must include ?code=...&state=...)."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 380, height: 24))
        field.placeholderString = "http://127.0.0.1:56121/callback?code=...&state=..."
        alert.accessoryView = field
        alert.addButton(withTitle: "Complete Sign-In")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let raw = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        state.setXaiSignInState(inProgress: true, message: "Verifying pasted xAI callback URL…")
        runtime.request("xai.completeRedirect", params: ["redirectUrl": raw]) { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                if let list = ChatGPTAccountList(payload) { self.state.setXaiAccountList(list) }
                else { self.refreshXaiAccounts() }
                let msg = "Signed in with xAI Grok OAuth via callback URL."
                self.state.setXaiSignInState(inProgress: false, message: msg)
                self.state.recordAudit(category: "auth", message: msg)
                self.broadcastOverlayXaiAccountChange()
                self.loadModelsCatalog()
                self.selectModel(provider: "xai-auth", model: "grok-4.6")
            case .failure(let err):
                self.state.setXaiSignInState(inProgress: true, message: err.localizedDescription)
            }
        }
    }

    func signInXaiAccount() {
        guard runtime.isReady, !state.isXaiSigningIn else { return }
        state.setXaiSignInState(inProgress: true, message: "Opening xAI Grok sign-in in your browser…")
        runtime.request("xai.signIn") { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                if let list = ChatGPTAccountList(payload) {
                    self.state.setXaiAccountList(list)
                } else {
                    self.refreshXaiAccounts()
                }
                let added = (payload["account"] as? [String: Any])?["label"] as? String
                let isolatedNote = self.state.providerKeyStatuses["xai"]?.configured == true
                    ? " xAI API key stays saved separately."
                    : ""
                let msg = (added.map { "Signed in as \"\($0)\" (xAI Grok OAuth active)." } ?? "Signed in with xAI Grok OAuth.") + isolatedNote
                self.state.setXaiSignInState(inProgress: false, message: msg)
                self.state.recordAudit(category: "auth", message: msg)
                self.broadcastOverlayXaiAccountChange()
                self.loadModelsCatalog()
                self.selectModel(provider: "xai-auth", model: "grok-4.6")
            case .failure(let err):
                self.state.setXaiSignInState(inProgress: false, message: err.localizedDescription)
            }
        }
    }

    func cancelXaiSignIn() {
        guard runtime.isReady else { return }
        state.setXaiSignInState(inProgress: false, message: "Cancelled xAI Grok sign-in.")
        runtime.request("xai.cancel") { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setXaiAccountList(list)
            }
        }
    }

    func importXaiGrokCliAuth() {
        guard runtime.isReady else { return }
        state.setXaiSignInState(inProgress: false, message: "Importing local ~/.grok/auth.json credentials…")
        runtime.request("xai.importGrokCli") { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                if let list = ChatGPTAccountList(payload) {
                    self.state.setXaiAccountList(list)
                } else {
                    self.refreshXaiAccounts()
                }
                let label = (payload["account"] as? [String: Any])?["label"] as? String ?? "Grok CLI"
                let msg = "Imported xAI Grok OAuth (\(label)) from ~/.grok/auth.json."
                self.state.setXaiSignInState(inProgress: false, message: msg)
                self.state.recordAudit(category: "auth", message: msg)
                self.loadModelsCatalog()
            case .failure(let err):
                self.state.setXaiSignInState(inProgress: false, message: "Import failed: \(err.localizedDescription)")
            }
        }
    }

    func switchXaiAccount(id: String) {
        guard runtime.isReady, !id.isEmpty else { return }
        runtime.request("xai.switch", params: ["account": id]) { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setXaiAccountList(list)
                self?.state.setXaiSignInState(inProgress: false, message: "Switched active xAI Grok account.")
                self?.state.recordAudit(category: "auth", message: "Switched active xAI Grok account")
            }
        }
    }

    func toggleXaiAutoSwitch(_ enabled: Bool) {
        guard runtime.isReady else { return }
        runtime.request("xai.setAuto", params: ["enabled": enabled]) { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setXaiAccountList(list)
            }
        }
    }

    func signOutXaiAccount() {
        guard runtime.isReady else { return }
        runtime.request("xai.signOut", params: ["all": false]) { [weak self] res in
            if case .success(let payload) = res, let list = ChatGPTAccountList(payload) {
                self?.state.setXaiAccountList(list)
                self?.state.setXaiSignInState(inProgress: false, message: "Signed out of active xAI Grok account.")
                self?.state.recordAudit(category: "auth", message: "Signed out of active xAI Grok account")
                self?.loadModelsCatalog()
            }
        }
    }

    func activateXaiOAuthProvider() {
        selectModel(provider: "xai-auth", model: "grok-4.6")
        state.setXaiSignInState(inProgress: false, message: "Active provider set to xAI Grok OAuth (grok-4.6).")
    }

    func refreshXaiUsage() {
        guard runtime.isReady else { return }
        state.setXaiSignInState(inProgress: false, message: "Checking xAI OAuth subscription usage…")
        runtime.request("xai.usage") { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                let badge = (payload["badge"] as? String) ?? "xAI usage available"
                self.lastXaiUsageFetchAt = Date()
                self.state.setXaiUsageBadge(badge)
                self.state.setXaiSignInState(inProgress: false, message: badge)
                self.broadcastOverlayXaiAccountChange(usageBadge: badge)
            case .failure(let err):
                self.state.setXaiSignInState(inProgress: false, message: err.localizedDescription)
            }
        }
    }

    func startXaiDeviceSignIn() {
        guard runtime.isReady, !state.isXaiSigningIn else { return }
        state.setXaiSignInState(inProgress: true, message: "Requesting xAI device authorization code…")
        runtime.request("xai.deviceStart") { [weak self] res in
            guard let self, self.state.isXaiSigningIn else { return }
            switch res {
            case .success(let payload):
                guard let deviceCode = payload["deviceCode"] as? String,
                      let userCode = payload["userCode"] as? String,
                      let uri = payload["verificationUri"] as? String,
                      let url = URL(string: uri) else {
                    self.state.setXaiSignInState(inProgress: false, message: "xAI device sign-in returned an incomplete challenge.")
                    return
                }
                let interval = max(3, (payload["intervalSeconds"] as? Int) ?? 5)
                self.state.xaiPendingDeviceCode = deviceCode
                self.state.setXaiPendingBrowserURL(url)
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(userCode, forType: .string)
                self.state.setXaiSignInState(
                    inProgress: true,
                    message: "Code \(userCode) copied — open \(uri) to approve sign-in."
                )
                self.scheduleXaiDevicePoll(deviceCode: deviceCode, intervalSeconds: interval)
            case .failure(let err):
                self.state.setXaiSignInState(inProgress: false, message: err.localizedDescription)
            }
        }
    }

    func scheduleXaiDevicePoll(deviceCode: String, intervalSeconds: Int) {
        state.xaiDevicePollWorkItem?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.state.isXaiSigningIn, self.state.xaiPendingDeviceCode == deviceCode, self.runtime.isReady else { return }
            self.runtime.request("xai.devicePoll", params: ["deviceCode": deviceCode]) { [weak self] res in
                guard let self, self.state.isXaiSigningIn, self.state.xaiPendingDeviceCode == deviceCode else { return }
                switch res {
                case .success(let payload):
                    let status = (payload["status"] as? String) ?? ""
                    if status == "approved" {
                        if let list = ChatGPTAccountList(payload) { self.state.setXaiAccountList(list) }
                        else { self.refreshXaiAccounts() }
                        let label = (payload["account"] as? [String: Any])?["label"] as? String ?? "xAI Grok"
                        let msg = "Signed in as \"\(label)\" via xAI device code."
                        self.state.setXaiSignInState(inProgress: false, message: msg)
                        self.state.recordAudit(category: "auth", message: msg)
                        self.loadModelsCatalog()
                        self.selectModel(provider: "xai-auth", model: "grok-4.6")
                    } else if status == "pending" || status == "slow_down" {
                        let nextIv = max(intervalSeconds, (payload["intervalSeconds"] as? Int) ?? (status == "slow_down" ? intervalSeconds + 5 : intervalSeconds))
                        self.scheduleXaiDevicePoll(deviceCode: deviceCode, intervalSeconds: nextIv)
                    } else {
                        let msg = (payload["error"] as? String) ?? "xAI device sign-in did not complete."
                        self.state.setXaiSignInState(inProgress: false, message: msg)
                    }
                case .failure(let err):
                    self.state.setXaiSignInState(inProgress: false, message: err.localizedDescription)
                }
            }
        }
        state.xaiDevicePollWorkItem = work
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(intervalSeconds), execute: work)
    }

    // MARK: - Claude Auth (Claude Subscription OAuth / Claude Code CLI Import)

    func importClaudeCliAuth() {
        guard runtime.isReady else { return }
        state.setClaudeAuthMessage("Importing local Claude Code credentials…")
        runtime.request("claude.importCli") { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                if (payload["imported"] as? Bool) == true {
                    var parsed = OverlayProviderKeyStatus.parse(from: payload, fallbackProvider: "claude-subscription")
                    let tier = (payload["subscriptionType"] as? String).map { " (\($0))" } ?? ""
                    let src = (payload["importSource"] as? String) == "env" ? "env" : "~/.claude/.credentials.json"
                    parsed.verifyState = .verified
                    parsed.verifyDetail = "Imported Claude OAuth token\(tier) from \(src)."
                    self.state.setProviderKeyStatus(parsed)
                    self.state.setClaudeAuthMessage("Imported Claude Auth\(tier) (\(parsed.maskedKey ?? "configured")).")
                    self.state.recordAudit(category: "auth", message: "Imported Claude OAuth token from \(src)")
                    self.loadModelsCatalog()
                } else {
                    let msg = (payload["error"] as? String) ?? "No local Claude Code credentials found."
                    self.state.setClaudeAuthMessage(msg)
                }
            case .failure(let err):
                self.state.setClaudeAuthMessage("Import failed: \(err.localizedDescription)")
            }
        }
    }

    func activateClaudeSubscription() {
        let hasSub = (state.providerKeyStatuses["claude-subscription-directsdk-experimental"]?.configured == true)
            || (state.providerKeyStatuses["claude-subscription"]?.configured == true)
        if hasSub {
            selectModel(provider: "claude-subscription-directsdk-experimental", model: "claude-sonnet-4.6")
            state.setClaudeAuthMessage("Active provider set to Claude Subscription (claude-sonnet-4.6).")
        } else {
            selectModel(provider: "anthropic", model: "claude-sonnet-5.5")
            state.setClaudeAuthMessage("Active provider set to Anthropic Claude (claude-sonnet-5.5).")
        }
    }

    // MARK: - Provider API Key Vault (OpenAI, Claude, Anthropic, OpenRouter, Gemini, xAI)

    func refreshProviderKeyStatus(provider: String) {
        guard runtime.isReady else { return }
        runtime.request("provider.status", params: ["provider": provider]) { [weak self] res in
            if case .success(let payload) = res {
                let parsed = OverlayProviderKeyStatus.parse(from: payload, fallbackProvider: provider)
                self?.state.setProviderKeyStatus(parsed)
            }
        }
    }

    func saveProviderApiKey(provider: String, rawKey: String) {
        let clean = OverlayProviderKeyStatus.sanitizeApiKeyInput(rawKey)
        guard !clean.isEmpty else {
            state.setProviderKeyVerification(
                provider: provider,
                state: .failed,
                detail: "Paste an API key or OAuth token before clicking Save."
            )
            return
        }
        guard !clean.contains(where: { $0.isWhitespace || $0.isNewline }) else {
            state.setProviderKeyVerification(
                provider: provider,
                state: .failed,
                detail: "API key cannot contain spaces or line breaks."
            )
            return
        }
        runtime.request("provider.saveKey", params: [
            "provider": provider,
            "key": clean,
            "persist": true
        ]) { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                if let errMsg = payload["error"] as? String {
                    self.state.setProviderKeyVerification(provider: provider, state: .failed, detail: errMsg)
                    return
                }
                var parsed = OverlayProviderKeyStatus.parse(from: payload, fallbackProvider: provider)
                let hint = parsed.warning
                parsed.verifyState = .verified
                let shouldAutoActivate = self.state.activeProvider == "scripted" || self.state.activeProviderNeedsKey
                if provider == "openai" && !shouldAutoActivate && self.state.activeProvider == "openai-codex" {
                    parsed.verifyDetail = hint ?? "Saved OpenAI API key separately. Active route is still ChatGPT Codex OAuth — click 'Use Provider' to switch."
                } else {
                    parsed.verifyDetail = hint ?? "Saved securely to ~/.heav3ns/config.json (chmod 600)."
                }
                self.state.setProviderKeyStatus(parsed)
                self.panelWindow.hudView.clearApiKeyInputField()
                self.state.recordAudit(category: "keys", message: "Saved \(provider) credential (\(parsed.maskedKey ?? "configured"))")
                self.loadModelsCatalog()
                if shouldAutoActivate {
                    self.activateApiKeyProvider(provider)
                }
            case .failure(let err):
                self.state.setProviderKeyVerification(
                    provider: provider,
                    state: .failed,
                    detail: "Save failed: \(err.localizedDescription)"
                )
            }
        }
    }

    func verifyProviderApiKey(provider: String, candidateKey: String?) {
        let cleanCandidate = candidateKey.map(OverlayProviderKeyStatus.sanitizeApiKeyInput)
        var params: [String: Any] = ["provider": provider]
        if let clean = cleanCandidate, !clean.isEmpty {
            params["key"] = clean
        }
        state.setProviderKeyVerification(provider: provider, state: .testing, detail: "Testing \(provider) connection…")
        runtime.request("provider.verify", params: params) { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let payload):
                let ok = (payload["ok"] as? Bool) ?? false
                let detail = (payload["detail"] as? String) ?? (ok ? "Key verified." : "Verification failed.")
                self.state.setProviderKeyVerification(
                    provider: provider,
                    state: ok ? .verified : .failed,
                    detail: detail
                )
                self.state.recordAudit(category: "keys", message: "Verified \(provider): \(ok ? "OK" : "FAILED") (\(detail))")
            case .failure(let err):
                self.state.setProviderKeyVerification(
                    provider: provider,
                    state: .failed,
                    detail: "Verification error: \(err.localizedDescription)"
                )
            }
        }
    }

    func clearProviderApiKey(provider: String) {
        runtime.request("provider.clearKey", params: [
            "provider": provider,
            "persist": true
        ]) { [weak self] res in
            guard let self else { return }
            if case .success(let payload) = res {
                var parsed = OverlayProviderKeyStatus.parse(from: payload, fallbackProvider: provider)
                parsed.verifyState = .idle
                parsed.verifyDetail = parsed.configured
                    ? "Saved key removed (environment variable \(parsed.envVar ?? "set") is still active)."
                    : "Credential removed from local vault."
                self.state.setProviderKeyStatus(parsed)
                self.panelWindow.hudView.clearApiKeyInputField()
                self.state.recordAudit(category: "keys", message: "Cleared saved \(provider) credential")
                self.loadModelsCatalog()
            }
        }
    }

    func activateApiKeyProvider(_ provider: String) {
        let lower = provider.lowercased()
        let canonicalId: String
        switch lower {
        case "google": canonicalId = "gemini"
        case "claude-subscription": canonicalId = "claude-subscription-directsdk-experimental"
        default: canonicalId = lower
        }
        let catalogModel = state.availableModels.first(where: { $0.provider == canonicalId })?.model
        let fallbackModel: String
        switch canonicalId {
        case "openai": fallbackModel = "gpt-6.3-astra"
        case "claude-subscription-directsdk-experimental": fallbackModel = "claude-sonnet-4.6"
        case "anthropic": fallbackModel = "claude-sonnet-5.5"
        case "openrouter": fallbackModel = "anthropic/claude-sonnet-5.5"
        case "gemini": fallbackModel = "gemini-4-carbon"
        case "deepseek": fallbackModel = "deepseek-v4-pro"
        case "xai": fallbackModel = "grok-4.7"
        default: fallbackModel = state.activeModel
        }
        let targetModel = catalogModel ?? fallbackModel
        selectModel(provider: canonicalId, model: targetModel)
        state.setProviderKeyVerification(
            provider: canonicalId,
            state: .verified,
            detail: "Active route switched to \(WorkspaceModelSelection.displayName(for: canonicalId)) (\(targetModel))."
        )
        state.recordAudit(category: "auth", message: "Switched active auth route to \(canonicalId) (\(targetModel))")
    }

    func openProviderApiKeyDashboard(provider: String) {
        let canonical = provider.lowercased() == "google" ? "gemini" : provider.lowercased()
        let raw = Self.managedKeyProviders.first(where: { $0.id == canonical })?.dashboardURL
            ?? ModelPickerMetadata.credentialSpec(for: canonical)?.keyPortal
            ?? "https://platform.openai.com/api-keys"
        if let url = WorkspaceModelSelection.validatedPortalURL(raw) {
            NSWorkspace.shared.open(url)
        }
    }
}
