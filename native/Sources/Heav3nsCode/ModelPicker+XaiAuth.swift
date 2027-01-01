// [LAYER: UI]
import AppKit
import Foundation

extension Notification.Name {
    static let xaiAccountsDidChange = Notification.Name("heav3ns.xaiAccountsDidChange")
}

extension ModelPicker {
    func broadcastXaiAccountChange(usageBadge: String? = nil) {
        var info: [AnyHashable: Any] = [:]
        if let badge = usageBadge ?? xaiUsageBadge { info["usageBadge"] = badge }
        NotificationCenter.default.post(name: .xaiAccountsDidChange, object: self, userInfo: info)
    }

    func maybeAutoRefreshXaiUsageIfStale() {
        guard connected(), !xaiSigningIn else { return }
        if let last = lastXaiUsageFetchAt, Date().timeIntervalSince(last) < 60 { return }
        lastXaiUsageFetchAt = Date()
        request("xai.usage", [:]) { [weak self] result in
            guard let self, case .success(let payload) = result,
                  let badge = payload["badge"] as? String else { return }
            self.xaiUsageBadge = badge
            self.xaiStatusLabel.stringValue = badge
            self.broadcastXaiAccountChange(usageBadge: badge)
        }
    }
    func attachBrowserAuthObserver(to client: RuntimeClient) {
        if let token = browserObserverToken {
            observedClient?.removeObservers(token)
            browserObserverToken = nil
        }
        observedClient = client
        browserObserverToken = client.addObservers(onBrowserAuthURL: { [weak self] url in
            self?.handleIncomingXaiBrowserURL(url)
        })
    }

    func loadXaiAccountStatus() {
        guard connected() else { return }
        request("xai.accounts", [:]) { [weak self] result in
            guard let self else { return }
            if case .success(let payload) = result, let list = ChatGPTAccountList(payload) {
                self.applyXaiAccountSnapshot(list)
                if list.active != nil { self.maybeAutoRefreshXaiUsageIfStale() }
            }
        }
    }

    func applyXaiAccountSnapshot(_ list: ChatGPTAccountList) {
        if list.active != nil {
            let usageSuffix = xaiUsageBadge.map { " · \($0)" } ?? " · 16 native xAI tools ready"
            xaiStatusLabel.stringValue = "Signed in: \(list.summary())\(usageSuffix)"
            xaiSignInButton.title = xaiSigningIn ? "Cancel Sign-In" : "Add Account"
            xaiUsageButton.isHidden = false
            xaiSignOutButton.isHidden = false
            keyConfigured = true
            keySaved = true
        } else {
            xaiUsageBadge = nil
            xaiStatusLabel.stringValue = xaiSigningIn
                ? "Finish Grok sign-in in your browser (or click Open Browser / Copy Link)."
                : "Sign in with SuperGrok / xAI, use Device Code, or import ~/.grok/auth.json."
            xaiSignInButton.title = xaiSigningIn ? "Cancel Sign-In" : "Sign in with Grok…"
            xaiUsageButton.isHidden = true
            xaiSignOutButton.isHidden = true
        }
        syncXaiBrowserFallbackButtons()
        updateReadinessPill()
    }

    func handleIncomingXaiBrowserURL(_ url: URL) {
        guard url.host == "auth.x.ai" || url.host == "accounts.x.ai" else { return }
        pendingXaiAuthURL = url
        if pendingXaiDeviceCode == nil {
            xaiStatusLabel.stringValue = "Browser sign-in ready — finish in your browser, or click Open Browser / Copy Link."
        }
        syncXaiBrowserFallbackButtons()
    }

    func syncXaiBrowserFallbackButtons() {
        let showFallback = xaiSigningIn && pendingXaiAuthURL != nil
        xaiOpenBrowserButton.isHidden = !showFallback
        xaiCopyLinkButton.isHidden = !showFallback
        xaiPasteRedirectButton.isHidden = !(showFallback && pendingXaiDeviceCode == nil)
        xaiDeviceCodeButton.isHidden = xaiSigningIn
    }

    func cancelPendingXaiSignInIfNeeded() {
        xaiDevicePollWorkItem?.cancel()
        xaiDevicePollWorkItem = nil
        pendingXaiDeviceCode = nil
        guard xaiSigningIn else { return }
        xaiSigningIn = false
        pendingXaiAuthURL = nil
        xaiSignInButton.title = "Sign in with Grok…"
        syncXaiBrowserFallbackButtons()
        if connected() {
            request("xai.cancel", [:]) { _ in }
        }
    }

    @objc func startXaiSignIn() {
        guard connected() else { return }
        if xaiSigningIn {
            xaiSigningIn = false
            pendingXaiAuthURL = nil
            xaiStatusLabel.stringValue = "Cancelled xAI Grok sign-in."
            xaiSignInButton.title = "Sign in with Grok…"
            syncXaiBrowserFallbackButtons()
            request("xai.cancel", [:]) { [weak self] result in
                if case .success(let payload) = result, let list = ChatGPTAccountList(payload) {
                    self?.applyXaiAccountSnapshot(list)
                }
            }
            return
        }
        xaiSigningIn = true
        pendingXaiAuthURL = nil
        xaiStatusLabel.stringValue = "Opening xAI Grok sign-in in your browser…"
        xaiSignInButton.title = "Cancel Sign-In"
        syncXaiBrowserFallbackButtons()
        request("xai.signIn", [:]) { [weak self] result in
            guard let self else { return }
            self.xaiSigningIn = false
            self.pendingXaiAuthURL = nil
            self.syncXaiBrowserFallbackButtons()
            switch result {
            case .success(let payload):
                if let list = ChatGPTAccountList(payload) { self.applyXaiAccountSnapshot(list) }
                self.broadcastXaiAccountChange()
                self.load()
            case .failure(let error):
                self.xaiStatusLabel.stringValue = error.localizedDescription
                self.xaiSignInButton.title = "Sign in with Grok…"
            }
        }
    }

    @objc func openPendingXaiBrowser() {
        guard let url = pendingXaiAuthURL else { return }
        if !NSWorkspace.shared.open(url) {
            xaiStatusLabel.stringValue = "Browser could not open — click Copy Link and paste into Chrome/Safari."
        }
    }

    @objc func copyPendingXaiLink() {
        guard let url = pendingXaiAuthURL else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(url.absoluteString, forType: .string)
        xaiStatusLabel.stringValue = "Copied xAI sign-in URL — paste it into your browser to complete sign-in."
    }

    @objc func pasteXaiRedirectURL() {
        guard connected(), xaiSigningIn else { return }
        let alert = NSAlert()
        alert.messageText = "Complete xAI Sign-In via Redirect URL"
        alert.informativeText = "If localhost callback was blocked, paste the full redirect URL from your browser address bar (must include both ?code=... and &state=...)."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 380, height: 24))
        field.placeholderString = "http://127.0.0.1:56121/callback?code=...&state=..."
        alert.accessoryView = field
        alert.addButton(withTitle: "Complete Sign-In")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let raw = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        completeXaiRedirectURL(raw)
    }

    func completeXaiRedirectURL(_ redirectURL: String) {
        guard connected() else { return }
        xaiStatusLabel.stringValue = "Verifying pasted xAI callback URL…"
        request("xai.completeRedirect", ["redirectUrl": redirectURL]) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let payload):
                self.xaiSigningIn = false
                self.pendingXaiAuthURL = nil
                self.pendingXaiDeviceCode = nil
                self.syncXaiBrowserFallbackButtons()
                if let list = ChatGPTAccountList(payload) { self.applyXaiAccountSnapshot(list) }
                self.broadcastXaiAccountChange()
                self.load()
            case .failure(let error):
                self.xaiStatusLabel.stringValue = error.localizedDescription
            }
        }
    }

    @objc func importXaiGrokCli() {
        guard connected() else { return }
        xaiStatusLabel.stringValue = "Importing ~/.grok/auth.json…"
        request("xai.importGrokCli", [:]) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let payload):
                if let list = ChatGPTAccountList(payload) { self.applyXaiAccountSnapshot(list) }
                self.broadcastXaiAccountChange()
                self.load()
            case .failure(let error):
                self.xaiStatusLabel.stringValue = error.localizedDescription
            }
        }
    }

    @objc func signOutXaiAccount() {
        guard connected() else { return }
        xaiUsageBadge = nil
        request("xai.signOut", ["all": false]) { [weak self] result in
            guard let self else { return }
            if case .success(let payload) = result, let list = ChatGPTAccountList(payload) {
                self.applyXaiAccountSnapshot(list)
                if list.active != nil { self.maybeAutoRefreshXaiUsageIfStale() }
            }
            self.load()
        }
    }

    @objc func checkXaiUsage() {
        guard connected() else { return }
        xaiStatusLabel.stringValue = "Checking xAI OAuth subscription usage…"
        request("xai.usage", [:]) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let payload):
                let badge = (payload["badge"] as? String) ?? "xAI usage available"
                self.xaiUsageBadge = badge
                self.lastXaiUsageFetchAt = Date()
                self.xaiStatusLabel.stringValue = badge
                self.broadcastXaiAccountChange(usageBadge: badge)
            case .failure(let error):
                self.xaiStatusLabel.stringValue = error.localizedDescription
            }
        }
    }

    @objc func startXaiDeviceSignIn() {
        guard connected() else { return }
        xaiDevicePollWorkItem?.cancel()
        xaiDevicePollWorkItem = nil
        xaiSigningIn = true
        pendingXaiAuthURL = nil
        pendingXaiDeviceCode = nil
        xaiSignInButton.title = "Cancel Sign-In"
        xaiStatusLabel.stringValue = "Requesting xAI device code…"
        syncXaiBrowserFallbackButtons()
        request("xai.deviceStart", [:]) { [weak self] result in
            guard let self, self.xaiSigningIn else { return }
            switch result {
            case .success(let payload):
                guard let deviceCode = payload["deviceCode"] as? String,
                      let userCode = payload["userCode"] as? String,
                      let uri = payload["verificationUri"] as? String,
                      let url = URL(string: uri) else {
                    self.xaiSigningIn = false
                    self.xaiStatusLabel.stringValue = "xAI device sign-in returned an incomplete challenge."
                    self.xaiSignInButton.title = "Sign in with Grok…"
                    self.syncXaiBrowserFallbackButtons()
                    return
                }
                let interval = max(3, (payload["intervalSeconds"] as? Int) ?? 5)
                self.pendingXaiDeviceCode = deviceCode
                self.pendingXaiAuthURL = url
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(userCode, forType: .string)
                self.xaiStatusLabel.stringValue = "Device code \(userCode) (copied) — approve at \(uri)"
                self.syncXaiBrowserFallbackButtons()
                self.scheduleXaiDevicePoll(deviceCode: deviceCode, intervalSeconds: interval)
            case .failure(let error):
                self.xaiSigningIn = false
                self.xaiStatusLabel.stringValue = error.localizedDescription
                self.xaiSignInButton.title = "Sign in with Grok…"
                self.syncXaiBrowserFallbackButtons()
            }
        }
    }

    func scheduleXaiDevicePoll(deviceCode: String, intervalSeconds: Int) {
        xaiDevicePollWorkItem?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.xaiSigningIn, self.pendingXaiDeviceCode == deviceCode, self.connected() else { return }
            self.request("xai.devicePoll", ["deviceCode": deviceCode]) { [weak self] res in
                guard let self, self.xaiSigningIn, self.pendingXaiDeviceCode == deviceCode else { return }
                switch res {
                case .success(let payload):
                    let status = (payload["status"] as? String) ?? ""
                    if status == "approved" {
                        self.xaiSigningIn = false
                        self.pendingXaiDeviceCode = nil
                        self.pendingXaiAuthURL = nil
                        self.syncXaiBrowserFallbackButtons()
                        if let list = ChatGPTAccountList(payload) { self.applyXaiAccountSnapshot(list) }
                        self.load()
                    } else if status == "pending" || status == "slow_down" {
                        let nextIv = max(intervalSeconds, (payload["intervalSeconds"] as? Int) ?? (status == "slow_down" ? intervalSeconds + 5 : intervalSeconds))
                        self.scheduleXaiDevicePoll(deviceCode: deviceCode, intervalSeconds: nextIv)
                    } else {
                        self.xaiSigningIn = false
                        self.pendingXaiDeviceCode = nil
                        self.pendingXaiAuthURL = nil
                        self.xaiStatusLabel.stringValue = (payload["error"] as? String) ?? "xAI device sign-in did not complete."
                        self.xaiSignInButton.title = "Sign in with Grok…"
                        self.syncXaiBrowserFallbackButtons()
                    }
                case .failure(let error):
                    self.xaiSigningIn = false
                    self.pendingXaiDeviceCode = nil
                    self.pendingXaiAuthURL = nil
                    self.xaiStatusLabel.stringValue = error.localizedDescription
                    self.xaiSignInButton.title = "Sign in with Grok…"
                    self.syncXaiBrowserFallbackButtons()
                }
            }
        }
        xaiDevicePollWorkItem = work
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(intervalSeconds), execute: work)
    }
}
