// [LAYER: INFRASTRUCTURE]
import XCTest
import AppKit
@testable import Heav3nsCode

final class JourneyTests: XCTestCase {
    func testAccountFailureRetiresItsBurstBeforeFailureCallbackReconnects() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        var repository = URL(fileURLWithPath: #filePath)
        for _ in 0..<4 { repository.deleteLastPathComponent() }
        let node = repository.appendingPathComponent("build/HEAV3NS-CODE.app/Contents/Resources/runtime/node")
        guard FileManager.default.isExecutableFile(atPath: node.path) else { throw XCTSkip("Build the desktop app first") }
        let peer = root.appendingPathComponent("account.cjs")
        try """
        require('node:readline').createInterface({input:process.stdin}).on('line', line => {
          const r=JSON.parse(line);
          const frames=r.method==='signIn' ? [
            {v:1,event:'browser',url:'https://example.invalid/oauth/authorize'},
            {v:1,event:'browser',url:'https://auth.openai.com/oauth/authorize?state=stale'}
          ] : [{v:1,id:r.id,result:{saved:false}}];
          process.stdout.write(frames.map(JSON.stringify).join('\\n')+'\\n');
        }).on('close',()=>process.exit(0));
        """.write(to: peer, atomically: true, encoding: .utf8)
        let client = AccountClient(node: node, cli: peer)
        defer { client.stop() }
        let recovered = expectation(description: "new account channel survives old failure")
        client.onBrowser = { _ in XCTFail("A stale browser request escaped the failed channel") }
        client.request("signIn") { result in
            guard case .failure = result else { XCTFail("Unsafe sign-in succeeded"); recovered.fulfill(); return }
            client.request("status") { result in
                guard case .success = result else { XCTFail("Reentrant reconnect was closed by the old channel"); recovered.fulfill(); return }
                recovered.fulfill()
            }
        }
        wait(for: [recovered], timeout: 3)
    }
    @MainActor
    func testOperationalLandingRequiresAuthAndLegalConsentBeforeProjects() throws {
        _ = NSApplication.shared
        defer { MeowAccSession.shared.resetForTests() }
        let suite = "LauncherTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        func views(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(views) }

        // 1. Signed-out launch MUST land on the onboarding wizard, fill the window, and block project access
        let gated = LauncherWindow(library: ProjectLibrary(defaults: defaults), defaults: defaults, initialMeowStatus: .signedOut)
        defer { gated.window?.close() }
        XCTAssertFalse(gated.isOperationalAccessUnlocked)
        let gateWindow = try XCTUnwrap(gated.window)
        let gateRoot = try XCTUnwrap(gateWindow.contentView)
        let gateViews = views(gateRoot)
        let gateButtons = gateViews.compactMap { $0 as? NSButton }
        XCTAssertNil(gateButtons.first { $0.title == "Open existing workspace…" })
        let gate = try XCTUnwrap(gateViews.compactMap { $0 as? OperationalGateView }.first)
        XCTAssertTrue(gate === gateRoot, "The onboarding wizard is the window's content view")
        XCTAssertTrue(gateRoot.translatesAutoresizingMaskIntoConstraints, "Content view must track the window size instead of shrinking the window to its fitting size")
        XCTAssertEqual(gateRoot.frame.size, gateWindow.contentRect(forFrameRect: gateWindow.frame).size, "Onboarding must fill the whole window")
        XCTAssertEqual(gate.step, .welcome)
        XCTAssertNil(gateViews.first { $0.identifier?.rawValue == "gate.endpoint" }, "Launcher must not expose a server URL input")
        XCTAssertNil(gateButtons.first { $0.title.localizedCaseInsensitiveContains("server") || $0.attributedTitle.string.localizedCaseInsensitiveContains("server") }, "Launcher must not expose server settings")
        let primary = try XCTUnwrap(gateButtons.first { $0.identifier?.rawValue == "gate.primary" })
        XCTAssertEqual(primary.title, "Get Started")
        let checkboxes = gateButtons.filter { $0.title.contains("v2026.12") }
        XCTAssertEqual(checkboxes.count, 3, "Terms, Privacy, and Structural Telemetry checkboxes must all be presented")
        XCTAssertTrue(checkboxes.allSatisfy { $0.isHiddenOrHasHiddenAncestor }, "Agreements live on their own step instead of appearing all at once")

        // 2. Authenticated + consented status unlocks Operational Home and project controls
        let unlockedStatus = MeowAccStatus(
            authenticated: true,
            legalAccepted: true,
            endpointURL: "http://127.0.0.1:8080",
            displayName: "Ada Lovelace",
            orgId: "org_test",
            orgName: "Northstar Studio",
            planTier: "studio",
            costCenterCode: "GL-6420-AI",
            seatHandle: "ada-core",
            seatRole: "owner",
            seatStatus: "active",
            monthlyBudgetCapUSD: 300,
            currentMonthSpendUSD: 42.5,
            capBreached: false,
            telemetryOptIn: true,
            legalConsent: MeowAccLegalConsent(["termsVersion": "2026.12", "privacyVersion": "2026.12", "telemetryPolicyVersion": "2026.12", "acceptedAt": "2026-12-11T00:00:00Z"]),
            workspaces: []
        )
        let launcher = LauncherWindow(library: ProjectLibrary(defaults: defaults), defaults: defaults, initialMeowStatus: unlockedStatus)
        defer { launcher.window?.close() }
        XCTAssertTrue(launcher.isOperationalAccessUnlocked)
        let buttons = views(try XCTUnwrap(launcher.window?.contentView)).compactMap { $0 as? NSButton }
        XCTAssertNotNil(buttons.first { $0.title == "Open existing workspace…" })
        XCTAssertNotNil(buttons.first { $0.title == "Intelligence Ops" })
        XCTAssertFalse(try XCTUnwrap(buttons.first { $0.title == "Open selected" }).isEnabled)
    }

    @MainActor
    func testOnboardingWizardSignInAdvancesOneStepAtATimeAndRequiresAllAgreements() throws {
        _ = NSApplication.shared
        let gate = OperationalGateView(defaultEndpoint: "https://meowacc.com")
        func views(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(views) }
        func control<T: NSView>(_ id: String, as type: T.Type = T.self) throws -> T {
            try XCTUnwrap(views(gate).compactMap { $0 as? T }.first { $0.identifier?.rawValue == id }, id)
        }
        let primary: NSButton = try control("gate.primary")
        let back: NSButton = try control("gate.back")

        // Welcome
        XCTAssertEqual(gate.step, .welcome)
        XCTAssertTrue(back.isHidden)
        XCTAssertTrue(primary.isEnabled)
        primary.performClick(nil)

        // Agreements: all three required, one step at a time
        XCTAssertEqual(gate.step, .agreements)
        XCTAssertEqual(primary.title, "Agree & Continue")
        XCTAssertFalse(primary.isEnabled)
        let consents = try (0..<3).map { try control("gate.consent.\($0)", as: NSButton.self) }
        XCTAssertTrue(consents.allSatisfy { !$0.isHiddenOrHasHiddenAncestor })
        consents[0].performClick(nil); consents[1].performClick(nil)
        XCTAssertFalse(primary.isEnabled, "Two of three agreements must not unlock the wizard")
        consents[2].performClick(nil)
        XCTAssertTrue(primary.isEnabled)
        primary.performClick(nil)

        // Account
        XCTAssertEqual(gate.step, .account)
        XCTAssertEqual(primary.title, "Sign In")
        XCTAssertFalse(primary.isEnabled)
        let email: NSTextField = try control("gate.email")
        let password: NSTextField = try control("gate.password")
        let displayName: NSTextField = try control("gate.displayName")
        XCTAssertTrue(displayName.isHiddenOrHasHiddenAncestor, "Sign-in asks only for email and password")
        email.stringValue = "ada@northstar.dev"
        password.stringValue = "short"
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: password)
        XCTAssertFalse(primary.isEnabled)
        password.stringValue = "StrongPassword#2026"
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: password)
        XCTAssertTrue(primary.isEnabled)

        var submitted: OperationalGateView.CredentialsSubmission?
        gate.onSubmitCredentials = { submitted = $0 }
        primary.performClick(nil)
        let sub = try XCTUnwrap(submitted)
        XCTAssertEqual(sub.mode, "login")
        XCTAssertEqual(sub.endpoint, "https://meowacc.com")
        XCTAssertEqual(sub.email, "ada@northstar.dev")
        XCTAssertNil(sub.tier)
        XCTAssertTrue(sub.acceptTerms && sub.acceptPrivacy && sub.acceptTelemetry)

        // Errors keep the user on the account step; Back preserves consent
        gate.setBusy(true, message: "Verifying…")
        XCTAssertFalse(primary.isEnabled)
        gate.setError("Invalid email or password.")
        XCTAssertEqual(gate.step, .account)
        XCTAssertTrue(primary.isEnabled)
        back.performClick(nil)
        XCTAssertEqual(gate.step, .agreements)
        XCTAssertTrue(primary.isEnabled, "Going back must not discard accepted agreements")
    }

    @MainActor
    func testOnboardingWizardCreateAccountAddsWorkspaceStepAndBrowserLinkCanCancel() throws {
        _ = NSApplication.shared
        let gate = OperationalGateView(defaultEndpoint: "https://meowacc.com")
        func views(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(views) }
        func control<T: NSView>(_ id: String, as type: T.Type = T.self) throws -> T {
            try XCTUnwrap(views(gate).compactMap { $0 as? T }.first { $0.identifier?.rawValue == id }, id)
        }
        let primary: NSButton = try control("gate.primary")
        let back: NSButton = try control("gate.back")
        primary.performClick(nil)
        for i in 0..<3 { try control("gate.consent.\(i)", as: NSButton.self).performClick(nil) }
        primary.performClick(nil)
        XCTAssertEqual(gate.step, .account)

        // Switch to Create Account: name field appears and a Workspace step is added
        let mode: NSSegmentedControl = try control("gate.mode")
        mode.selectedSegment = 1
        mode.sendAction(mode.action, to: mode.target)
        XCTAssertEqual(gate.authMode, .createAccount)
        XCTAssertEqual(primary.title, "Continue")
        let displayName: NSTextField = try control("gate.displayName")
        XCTAssertFalse(displayName.isHiddenOrHasHiddenAncestor)
        let email: NSTextField = try control("gate.email")
        let password: NSTextField = try control("gate.password")
        email.stringValue = "grace@northstar.dev"
        password.stringValue = "StrongPassword#2026"
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: password)
        XCTAssertFalse(primary.isEnabled, "New accounts need a name")
        displayName.stringValue = "Grace Hopper"
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: displayName)
        XCTAssertTrue(primary.isEnabled)
        primary.performClick(nil)

        // Workspace step: Open Access onboarding (no plan paywall cards; CTA creates account directly)
        XCTAssertEqual(gate.step, .workspace)
        XCTAssertEqual(primary.title, "Create Account")
        XCTAssertTrue(gate.planCards.isEmpty)
        XCTAssertEqual(gate.selectedTier, "native")
        let workspace: NSTextField = try control("gate.workspaceName")
        workspace.stringValue = "Northstar Studio"
        var submitted: OperationalGateView.CredentialsSubmission?
        gate.onSubmitCredentials = { submitted = $0 }
        primary.performClick(nil)
        let sub = try XCTUnwrap(submitted)
        XCTAssertEqual(sub.mode, "signup")
        XCTAssertEqual(sub.displayName, "Grace Hopper")
        XCTAssertEqual(sub.workspaceName, "Northstar Studio")
        XCTAssertEqual(sub.tier, "native")

        // Google OAuth and Browser device link: dedicated waiting step that can be cancelled back to Account
        back.performClick(nil)
        XCTAssertEqual(gate.step, .account)
        var googleEndpoint: String?
        gate.onStartGoogleSignIn = { googleEndpoint = $0 }
        try control("gate.google", as: NSButton.self).performClick(nil)
        XCTAssertEqual(googleEndpoint, "https://meowacc.com")
        gate.setDeviceCodeWaiting("MEOW-G00G", provider: "google")
        XCTAssertEqual(gate.step, .browser)
        back.performClick(nil)
        XCTAssertEqual(gate.step, .account)

        var linkedEndpoint: String?
        var cancelled = false
        gate.onStartBrowserDeviceLink = { linkedEndpoint = $0 }
        gate.onCancelDeviceLink = { cancelled = true }
        try control("gate.browser", as: NSButton.self).performClick(nil)
        XCTAssertEqual(linkedEndpoint, "https://meowacc.com")
        gate.setDeviceCodeWaiting("ABCD-1234")
        XCTAssertEqual(gate.step, .browser)
        XCTAssertTrue(primary.isHidden)
        XCTAssertEqual(back.title, "Cancel")
        XCTAssertTrue(back.isEnabled)
        back.performClick(nil)
        XCTAssertTrue(cancelled)
        XCTAssertEqual(gate.step, .account)

        // Expired device codes return to Account with an error
        gate.setDeviceCodeWaiting("WXYZ-9876")
        gate.setError("Device authorization code expired.")
        XCTAssertEqual(gate.step, .account)

        // Password visibility toggle keeps secure & plain password synchronized and email typo suggestion applies cleanly
        let toggle: NSButton = try control("gate.password.toggle")
        toggle.performClick(nil)
        let plainPw: NSTextField = try control("gate.password.plain")
        XCTAssertFalse(plainPw.isHidden)
        XCTAssertEqual(plainPw.stringValue, "StrongPassword#2026")
        plainPw.stringValue = "UpdatedPass#2026"
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: plainPw)
        toggle.performClick(nil)
        XCTAssertEqual(password.stringValue, "UpdatedPass#2026")

        email.stringValue = "grace@gmial.com"
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: email)
        let suggestionBtn: NSButton = try control("gate.email.suggestion")
        XCTAssertFalse(suggestionBtn.isHidden)
        suggestionBtn.performClick(nil)
        XCTAssertEqual(email.stringValue, "grace@gmail.com")
        XCTAssertFalse(OperationalGateView.isValidEmail("a@b"))
        XCTAssertTrue(OperationalGateView.isValidEmail("grace@gmail.com"))
    }

    func testAccountPipeCancelsBrowserFlowAndCanRestartWithoutOpeningABrowser() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        var repository = URL(fileURLWithPath: #filePath)
        for _ in 0..<4 { repository.deleteLastPathComponent() }
        let node = repository.appendingPathComponent("build/HEAV3NS-CODE.app/Contents/Resources/runtime/node")
        guard FileManager.default.isExecutableFile(atPath: node.path) else { throw XCTSkip("Build the desktop app first") }
        let peer = root.appendingPathComponent("account.cjs")
        try """
        let pending;
        const reply = (value) => process.stdout.write(JSON.stringify({v:1,...value})+'\\n');
        require('node:readline').createInterface({input:process.stdin}).on('line', line => {
          const r = JSON.parse(line);
          if (r.method === 'status') reply({id:r.id,result:{saved:false}});
          if (r.method === 'signIn') { pending=r.id; reply({event:'browser',url:'https://auth.openai.com/oauth/authorize?state=fixture'}); }
          if (r.method === 'cancel') { reply({id:r.id,result:{cancelling:true}}); reply({id:pending,error:'Sign-in cancelled.'}); }
        }).on('close',()=>process.exit(0));
        """.write(to: peer, atomically: true, encoding: .utf8)
        let client = AccountClient(node: node, cli: peer)
        defer { client.stop() }
        let cancelled = expectation(description: "cancel completes the original sign-in request")
        client.onBrowser = { url in XCTAssertEqual(url.host, "auth.openai.com"); client.request("cancel") { _ in } }
        client.request("signIn") { result in
            if case .failure(let error) = result { XCTAssertTrue(error.localizedDescription.contains("cancelled")) } else { XCTFail("Expected cancellation") }
            cancelled.fulfill()
        }
        wait(for: [cancelled], timeout: 3)
        client.stop()
        let restarted = expectation(description: "a new pipe can read status after cancellation")
        client.request("status") { result in
            if case .success(let status) = result { XCTAssertEqual(status["saved"] as? Bool, false) } else { XCTFail("Status failed") }
            restarted.fulfill()
        }
        wait(for: [restarted], timeout: 3)
    }
    func testProjectLibraryCanonicalizesPinsFiltersAndPersistsWithoutDeletingFolders() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let alias = root.appendingPathComponent("alias")
        try FileManager.default.createSymbolicLink(at: alias, withDestinationURL: root)
        let suite = "JourneyTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let library = ProjectLibrary(defaults: defaults)
        library.opened(root); library.opened(alias)
        XCTAssertEqual(library.projects.count, 1)
        let path = root.resolvingSymlinksInPath().path
        library.togglePin(path)
        XCTAssertEqual(ProjectLibrary(defaults: defaults).matching(root.lastPathComponent, pinnedOnly: true).count, 1)
        library.remove(path)
        XCTAssertTrue(library.projects.isEmpty)
        XCTAssertTrue(FileManager.default.fileExists(atPath: root.path))
    }
    func testDraftsForOtherConversationsSurviveAnEmptyActiveDraftAndReopen() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let store = WorkspaceDraftStore(folder: root, root: root.appendingPathComponent("drafts"))
        try store.save(text: "", submission: nil, conversation: "second", conversations: ["first": "Keep this 🌱", "second": ""])
        let saved = try XCTUnwrap(store.load())
        XCTAssertEqual(saved.conversation, "second"); XCTAssertEqual(saved.conversations?["first"], "Keep this 🌱")
        XCTAssertEqual(saved.text, ""); XCTAssertNil(saved.submission)
    }
    func testAuthorizationBrowserRestrictsHostSchemeAndEndpoint() {
        XCTAssertNotNil(AccountClient.authorizationURL("https://auth.openai.com/oauth/authorize?state=fixture"))
        XCTAssertNotNil(AccountClient.authorizationURL("https://meowacc.com/auth/device?code=MEOW-123456"))
        XCTAssertNotNil(AccountClient.authorizationURL("https://meowacc.com/api/auth/google/start?mode=login&return_to=%2Fauth%2Fdevice%3Fcode%3DMEOW-123456"))
        XCTAssertNotNil(AccountClient.authorizationURL("https://meowacc.com/harnesses/trends"))
        XCTAssertNotNil(AccountClient.authorizationURL("https://meowacc.com/harnesses/trends/frontier?lang=ja"))
        XCTAssertNotNil(AccountClient.authorizationURL("http://127.0.0.1:8080/api/auth/google/start?mode=login"))
        for url in [
            "http://auth.openai.com/oauth/authorize",
            "https://auth.openai.com.evil.test/oauth/authorize",
            "https://evil.test@auth.openai.com/oauth/authorize",
            "file:///etc/passwd",
            "https://auth.openai.com:1234/oauth/authorize",
            "https://auth.openai.com/logout",
            "http://meowacc.com/api/auth/google/start",
            "https://meowacc.com.evil.test/api/auth/google/start",
            "https://meowacc.com:8443/api/auth/google/start",
            "https://meowacc.com/api/auth/logout",
            "https://meowacc.com/harnesses/trends/unknown-slug",
        ] {
            XCTAssertNil(AccountClient.authorizationURL(url), url)
        }
    }
    func testOutlineSelectsActualDeclarationRangesAndKeepsItsPageBoundary() {
        let source = "// struct Ignored {}\npublic final class WorkspaceWindow {\n    private func render() {}\n}\n"
        let declarations = CodeOutline.declarations(in: source, path: "WorkspaceWindow.swift")
        XCTAssertEqual(declarations.count, 2)
        XCTAssertEqual(declarations.map { (source as NSString).substring(with: $0.range) }, ["WorkspaceWindow", "render"])
        XCTAssertTrue(CodeOutline.declarations(in: source, path: "README.md").isEmpty)
    }
}
