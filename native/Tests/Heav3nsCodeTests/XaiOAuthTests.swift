// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

final class XaiOAuthTests: XCTestCase {
    func testValidatedAuthorizationURLAllowsXaiPKCES256AndRejectsInvalid() {
        let valid = "https://auth.x.ai/oauth2/authorize?client_id=b1a00492-073a-47ea-816f-4c329264a828&redirect_uri=http%3A%2F%2F127.0.0.1%3A56121%2Fcallback&response_type=code&code_challenge=abc123&code_challenge_method=S256&state=st-1&nonce=nn-1"
        XCTAssertNotNil(RuntimeClient.validatedAuthorizationURL(valid))
        XCTAssertNotNil(AccountClient.authorizationURL(valid))

        let missingPKCE = "https://auth.x.ai/oauth2/authorize?client_id=b1a00492&response_type=code&state=st-1"
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL(missingPKCE))

        let wrongHost = "https://evil.x.ai/oauth2/authorize?response_type=code&code_challenge=abc&code_challenge_method=S256&state=st-1"
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL(wrongHost))
    }

    func testModelCatalogAndPickerRecognizeXaiAuthOAuthProvider() {
        XCTAssertTrue(WorkspaceModelSelection.providers.contains("xai-auth"))
        XCTAssertEqual(WorkspaceModelSelection.defaultAuthKind(for: "xai-auth"), .oauth)
        XCTAssertEqual(WorkspaceModelSelection.displayName(for: "xai-auth"), "xAI Grok (OAuth)")
        XCTAssertTrue(WorkspaceModelSelection.providerCategory(for: "xai-auth").contains("frontier"))
        XCTAssertNil(ModelPickerMetadata.credentialSpec(for: "xai-auth"))
        XCTAssertNotNil(ModelPickerMetadata.credentialSpec(for: "xai"))
        XCTAssertEqual(ModelPickerMetadata.fallbackModelMetadata(for: "grok-4.6")?.label, "Grok 4.6")

        _ = NSApplication.shared
        let payload: [String: Any] = [
            "provider": "xai-auth",
            "model": "grok-4.6",
            "revision": 2,
            "reasoningEffort": "high",
            "reasoningOptions": ["none", "low", "medium", "high", "xhigh"],
            "providers": [
                [
                    "id": "xai-auth",
                    "label": "xAI Grok (OAuth)",
                    "detail": "SuperGrok / Grok CLI OAuth Responses (/v1/responses)",
                    "defaultModel": "grok-4.6",
                    "category": "frontier",
                    "authKind": "oauth",
                    "configured": true,
                    "saved": true,
                    "models": ["grok-4.6", "grok-4.7", "grok-build", "grok-4.5"]
                ],
                [
                    "id": "xai",
                    "label": "xAI Grok",
                    "detail": "Grok API",
                    "defaultModel": "grok-4.7",
                    "category": "frontier",
                    "authKind": "api_key",
                    "configured": false,
                    "saved": false,
                    "models": ["grok-4.7", "grok-4.6"]
                ]
            ],
            "recent": []
        ]
        var requestedMethods = [String]()
        let picker = ModelPicker(request: { method, _, reply in
            requestedMethods.append(method)
            if method == "models.list" { reply(.success(payload)) }
            else if method == "xai.accounts" {
                reply(.success([
                    "saved": true,
                    "autoSwitch": true,
                    "accounts": [[
                        "id": "xai-1",
                        "label": "grok@example.com",
                        "planType": "supergrok",
                        "active": true,
                        "limited": false
                    ]]
                ]))
            } else {
                reply(.success(["configured": false, "saved": false]))
            }
        }, connected: { true }, supportsDiscovery: { false }, supportsCredentials: { true }, canApply: { true }, onSelection: { _ in })
        defer { picker.dispose() }
        picker.load()
        XCTAssertTrue(requestedMethods.contains("xai.accounts"))
        XCTAssertFalse(picker.xaiAccountsRow.isHidden)
        XCTAssertTrue(picker.credentialsRow.isHidden)
        XCTAssertTrue(picker.chatGPTAccountsRow.isHidden)
        XCTAssertTrue(picker.xaiStatusLabel.stringValue.contains("grok@example.com"))

        picker.providerProbe("xai")
        XCTAssertTrue(picker.xaiAccountsRow.isHidden)
        XCTAssertFalse(picker.credentialsRow.isHidden)
    }

    func testOverlayStateStoreTracksXaiOAuthIsolationAndRouteSummary() {
        let store = OverlayStateStore()
        defer { store.dispose() }
        store.setConnection(status: "Connected", connected: true)
        store.setXaiAccountList(ChatGPTAccountList([
            "autoSwitch": true,
            "accounts": [[
                "id": "xai-1",
                "label": "pilot@x.ai",
                "planType": "supergrok",
                "active": true,
                "limited": false
            ]]
        ]))
        store.setModelCatalog(provider: "xai-auth", model: "grok-4.6", options: [
            OverlayModelOption(provider: "xai-auth", providerLabel: "xAI Grok (OAuth)", model: "grok-4.6", configured: true, category: "frontier")
        ], reasoning: "high")
        XCTAssertEqual(store.activeAuthRouteSummary, "xAI Grok OAuth · grok-4.6")
        XCTAssertFalse(store.activeProviderNeedsKey)
        XCTAssertFalse(store.hasBothXaiOAuthAndApiKey)

        store.setProviderKeyStatus(OverlayProviderKeyStatus(
            provider: "xai",
            canonicalProvider: "xai",
            configured: true,
            saved: true,
            source: "vault",
            envVar: "XAI_API_KEY",
            maskedKey: "xai-…1234",
            warning: nil,
            verifyState: .verified,
            verifyDetail: "OK"
        ))
        XCTAssertTrue(store.hasBothXaiOAuthAndApiKey)
        XCTAssertEqual(store.activeAuthRouteSummary, "xAI Grok OAuth · grok-4.6")
    }

    func testOverlayQuotaClassificationWatchdogAndAlertBanner() {
        let store = OverlayStateStore()
        defer { store.dispose() }
        store.setConnection(status: "Starting runtime…", connected: false)
        XCTAssertNil(store.effectiveDisplayAlert)
        store.setRuntimeWaitSeconds(5)
        let starting = store.effectiveDisplayAlert
        XCTAssertEqual(starting?.kind, .runtimeStarting)
        XCTAssertEqual(store.pillRoleBadgeText, "STARTING")
        XCTAssertEqual(store.pillHeadline, "Starting runtime (5s)…")

        store.setConnection(status: "Connected", connected: true)
        store.setRuntimeWaitSeconds(0)
        XCTAssertNil(store.effectiveDisplayAlert)

        let options = [
            OverlayModelOption(provider: "openai", providerLabel: "OpenAI API", model: "gpt-6.3-astra", configured: true, category: "frontier"),
            OverlayModelOption(provider: "xai-auth", providerLabel: "xAI Grok (OAuth)", model: "grok-4.6", configured: true, category: "frontier")
        ]
        let quotaAlert = OverlayRuntimeAlert.classifyFailure(
            failureObj: [
                "category": "budget",
                "provider": "openai",
                "providerLabel": "OpenAI API",
                "model": "gpt-6.3-astra",
                "message": "HTTP 402: Account quota or credit balance exhausted.",
                "remediation": "Switch to xAI Grok OAuth.",
                "retryable": false
            ],
            rawError: nil,
            activeProvider: "openai",
            activeModel: "gpt-6.3-astra",
            availableModels: options,
            failedPrompt: "Click Submit"
        )
        store.setRuntimeAlert(quotaAlert)
        XCTAssertEqual(quotaAlert.kind, .quotaExhausted)
        XCTAssertEqual(quotaAlert.recommendedFallbackProvider, "xai-auth")
        XCTAssertEqual(quotaAlert.recommendedFallbackModel, "grok-4.6")
        XCTAssertEqual(store.pillRoleBadgeText, "OUT OF QUOTA")
        XCTAssertEqual(store.pillHeadline, "Out of quota on OpenAI API")

        let banner = OverlayAlertBannerView(frame: NSRect(x: 0, y: 0, width: 420, height: 80))
        defer { banner.dispose() }
        banner.apply(state: store)
        XCTAssertFalse(banner.isHidden)

        store.clearTransientFailureAlerts()
        XCTAssertNil(store.runtimeAlert)
        banner.apply(state: store)
        XCTAssertTrue(banner.isHidden)
    }

    func testRuntimeClientSupportsMultipleNonClobberingObservers() {
        let client = RuntimeClient()
        defer { client.dispose() }
        var primaryFired = false
        var secondaryFired = false
        client.onConnection = { _ in primaryFired = true }
        let token = client.addObservers(onConnection: { _ in secondaryFired = true })
        client.closeInput()
        XCTAssertTrue(primaryFired)
        XCTAssertTrue(secondaryFired)
        client.removeObservers(token)
    }

    func testRuntimeClientMulticastBrowserAuthURLAndInvalidURLNotice() {
        let client = RuntimeClient()
        defer { client.dispose() }
        var primaryURL: URL?
        var observerURL: URL?
        var blockedNotice: String?
        client.onBrowserAuthURL = { primaryURL = $0 }
        let token = client.addObservers(
            onNotice: { blockedNotice = $0 },
            onBrowserAuthURL: { observerURL = $0 }
        )
        defer { client.removeObservers(token) }

        let valid = "https://auth.x.ai/oauth2/authorize?client_id=b1a00492-073a-47ea-816f-4c329264a828&redirect_uri=http%3A%2F%2F127.0.0.1%3A56121%2Fcallback&response_type=code&code_challenge=abc123&code_challenge_method=S256&state=st-1&nonce=nn-1"
        client.receive([["v": 1, "event": "browser", "url": valid]])
        XCTAssertEqual(primaryURL?.host, "auth.x.ai")
        XCTAssertEqual(observerURL?.host, "auth.x.ai")
        XCTAssertNil(blockedNotice)

        client.receive([["v": 1, "event": "browser", "url": "https://evil.example.com/phish"]])
        XCTAssertNotNil(blockedNotice)
    }

    func testModelPickerBrowserAuthObserverRevealsFallbackButtonsAndClearsOnDismiss() {
        _ = NSApplication.shared
        let client = RuntimeClient()
        defer { client.dispose() }
        var sentCancel = false
        let picker = ModelPicker(request: { method, _, reply in
            if method == "xai.cancel" {
                sentCancel = true
                reply(.success(["saved": false, "autoSwitch": true, "accounts": []]))
            }
        }, connected: { true }, supportsDiscovery: { false }, supportsCredentials: { true }, canApply: { true }, onSelection: { _ in })
        defer { picker.dispose() }
        picker.attachBrowserAuthObserver(to: client)

        picker.startXaiSignIn()
        XCTAssertTrue(picker.xaiSigningIn)
        XCTAssertTrue(picker.xaiOpenBrowserButton.isHidden)

        let valid = "https://auth.x.ai/oauth2/authorize?client_id=b1a00492-073a-47ea-816f-4c329264a828&redirect_uri=http%3A%2F%2F127.0.0.1%3A56121%2Fcallback&response_type=code&code_challenge=abc123&code_challenge_method=S256&state=st-1&nonce=nn-1"
        client.receive([["v": 1, "event": "browser", "url": valid]])
        XCTAssertEqual(picker.pendingXaiAuthURL?.host, "auth.x.ai")
        XCTAssertFalse(picker.xaiOpenBrowserButton.isHidden)
        XCTAssertFalse(picker.xaiCopyLinkButton.isHidden)

        picker.dismiss()
        XCTAssertFalse(picker.xaiSigningIn)
        XCTAssertNil(picker.pendingXaiAuthURL)
        XCTAssertTrue(sentCancel)
    }

    func testDeviceCodeVerificationURLValidationAndModelPickerUsageAndDeviceSignIn() {
        XCTAssertNotNil(RuntimeClient.validatedAuthorizationURL("https://accounts.x.ai/device"))
        XCTAssertNotNil(AccountClient.authorizationURL("https://accounts.x.ai/device"))
        XCTAssertNil(RuntimeClient.validatedAuthorizationURL("https://accounts.x.ai/device#frag"))

        _ = NSApplication.shared
        var requested = [String]()
        let picker = ModelPicker(request: { method, _, reply in
            requested.append(method)
            if method == "xai.usage" {
                reply(.success(["badge": "xAI SuperGrok · 24.5% used · resets 2027-01-01"]))
            } else if method == "xai.deviceStart" {
                reply(.success([
                    "deviceCode": "dev_123",
                    "userCode": "GRK4-9X2P",
                    "verificationUri": "https://accounts.x.ai/device",
                    "intervalSeconds": 5
                ]))
            }
        }, connected: { true }, supportsDiscovery: { false }, supportsCredentials: { true }, canApply: { true }, onSelection: { _ in })
        defer { picker.dispose() }

        picker.checkXaiUsage()
        XCTAssertTrue(requested.contains("xai.usage"))
        XCTAssertEqual(picker.xaiUsageBadge, "xAI SuperGrok · 24.5% used · resets 2027-01-01")

        picker.startXaiDeviceSignIn()
        XCTAssertTrue(requested.contains("xai.deviceStart"))
        XCTAssertTrue(picker.xaiSigningIn)
        XCTAssertEqual(picker.pendingXaiDeviceCode, "dev_123")
        XCTAssertTrue(picker.xaiStatusLabel.stringValue.contains("GRK4-9X2P"))
        XCTAssertFalse(picker.xaiOpenBrowserButton.isHidden)
        XCTAssertFalse(picker.xaiCopyLinkButton.isHidden)

        picker.dismiss()
        XCTAssertNil(picker.pendingXaiDeviceCode)
    }

    func testOverlayXaiAuthSectionRendersUsageBadgeAndDeviceCodeButton() {
        _ = NSApplication.shared
        let store = OverlayStateStore()
        defer { store.dispose() }
        let section = OverlayXaiAuthSection()
        _ = section.buildRows()
        defer { section.dispose() }

        store.setXaiAccountList(ChatGPTAccountList([
            "autoSwitch": true,
            "accounts": [[
                "id": "xai-1",
                "label": "pilot@x.ai",
                "active": true,
                "limited": false
            ]]
        ]))
        store.setXaiUsageBadge("xAI SuperGrok · 18.0% used")
        section.apply(state: store)
        XCTAssertFalse(section.usageButton.isHidden)
        XCTAssertTrue(section.statusLabel.stringValue.contains("18.0% used"))
    }

    func testModelPickerCompleteRedirectAndCrossWindowSyncNotification() {
        _ = NSApplication.shared
        var completedRedirect: String?
        var observedBroadcastBadge: String?
        let token = NotificationCenter.default.addObserver(forName: .xaiAccountsDidChange, object: nil, queue: .main) { note in
            observedBroadcastBadge = note.userInfo?["usageBadge"] as? String
        }
        defer { NotificationCenter.default.removeObserver(token) }

        let picker = ModelPicker(request: { method, params, reply in
            if method == "xai.completeRedirect" {
                completedRedirect = params["redirectUrl"] as? String
                reply(.success([
                    "saved": true,
                    "autoSwitch": true,
                    "accounts": [[
                        "id": "xai-paste-1",
                        "label": "pasted@x.ai",
                        "active": true,
                        "limited": false
                    ]]
                ]))
            } else if method == "xai.usage" {
                reply(.success(["badge": "xAI SuperGrok · 9.0% used"]))
            }
        }, connected: { true }, supportsDiscovery: { false }, supportsCredentials: { true }, canApply: { true }, onSelection: { _ in })
        defer { picker.dispose() }

        picker.xaiSigningIn = true
        picker.completeXaiRedirectURL("http://127.0.0.1:56121/callback?code=abc&state=xyz")
        XCTAssertEqual(completedRedirect, "http://127.0.0.1:56121/callback?code=abc&state=xyz")
        XCTAssertFalse(picker.xaiSigningIn)
        XCTAssertTrue(picker.xaiStatusLabel.stringValue.contains("pasted@x.ai"))

        picker.checkXaiUsage()
        XCTAssertEqual(observedBroadcastBadge, "xAI SuperGrok · 9.0% used")
    }
}
