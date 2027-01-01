// [LAYER: UI]
import AppKit

final class LauncherWindow: NSWindowController, NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate, NSWindowDelegate {
    var onOpenFolder: (() -> Void)?
    var onCreateProject: (() -> Void)?
    var onOpenProject: ((URL) -> Void)?
    var onAuthUnlocked: (() -> Void)?
    var canChangeAccount: () -> Bool = { true }
    var isOperationalAccessUnlocked: Bool { probe?.launcherPass == true || meowStatus.isOperationalAccessUnlocked }
    private let library: ProjectLibrary
    private let defaults: UserDefaults
    private let account: AccountClient
    private var meowStatus: MeowAccStatus = .signedOut
    private var meowStatusChecked = false
    private var meowStatusChecking = false
    private var gateView: OperationalGateView?
    private var devicePollTimer: Timer?
    private var pendingDeviceCode: String?
    private var pendingDeviceEndpoint: String?
    private let teamSwitcher = NSPopUpButton()
    private var connected = false
    private var accountList: ChatGPTAccountList?
    private var waiting = false
    private var cancelling = false
    private var browserURL: URL?
    private var accountMessage = ""
    private var accountPage = false
    private var accountStatusLoaded = false
    private var disconnecting = false
    private var accountsObserver: NSObjectProtocol?
    private var meowSessionObserver: NSObjectProtocol?
    private var pinnedOnly = false
    private var entries = [WorkspaceProject]()
    private var projectActivity = [String: ProjectActivity]()
    private var activityScan: ProjectActivityScan?
    private var lastDateRefresh = Date.distantPast
    private var showingProjects = false
    private var sort: ProjectSort
    private let sortPicker = NSPopUpButton()
    private let datesStatus = JourneyStyle.label("", size: 11, secondary: true)
    private var refreshDatesButton: NSButton?
    private let search = NSSearchField()
    private let table = KeyboardListView()
    private var projectActions = [NSButton]()
    private let empty = JourneyStyle.label("", size: 14, secondary: true)
    private var content = NSView()
    var studioHome: StudioHomeContainerView?
    private var opsCardHost: NSView?
    private(set) var studioHomeBuildCount = 0
    private var studioModelPicker: ModelPicker?
    private var appearanceLockedByProbe = false
    private let probe = IntegrationProbe()
    var isShowingStudioHome: Bool { showingProjects && !accountPage && studioHome != nil }

    init(
        library: ProjectLibrary,
        defaults: UserDefaults = .standard,
        initialMeowStatus: MeowAccStatus? = nil,
        accountClient: AccountClient? = nil
    ) {
        self.library = library; self.defaults = defaults; self.account = accountClient ?? AccountClient()
        if accountClient == nil { MeowAccSession.shared.attachAccountClient(self.account) }
        if let initialMeowStatus {
            self.meowStatus = initialMeowStatus
            self.meowStatusChecked = true
            MeowAccSession.shared.update(initialMeowStatus)
        }
        sort = ProjectSort(rawValue: defaults.string(forKey: "projectLibrary.sort") ?? "") ?? .recentlyOpened
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1260, height: 760), styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = "MEOWACC"; window.minSize = NSSize(width: 720, height: 480); window.isReleasedWhenClosed = false
        super.init(window: window); window.delegate = self; JourneyStyle.fitWindow(window, center: true)
        search.placeholderString = "Find a project"; search.delegate = self; search.setAccessibilityLabel("Find a project")
        search.target = self; search.action = #selector(searchPerformed)
        table.addTableColumn(NSTableColumn(identifier: .init("project"))); table.headerView = nil
        table.dataSource = self; table.delegate = self; table.rowHeight = 96; table.style = .fullWidth
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.target = self; table.doubleAction = #selector(openSelected)
        table.onActivate = { [weak self] in self?.openSelected() }
        table.onCancel = { [weak self] in self?.focusSearch() }
        table.contextMenuForRow = { [weak self] row in
            guard let self, self.entries.indices.contains(row) else { return nil }
            return self.projectMenu(self.entries[row])
        }
        table.setAccessibilityLabel("Saved projects. Select a project, then choose Open.")
        account.onBrowser = { [weak self] url in
            guard let self else { return }; self.browserURL = url
            if !NSWorkspace.shared.open(url) { self.accountMessage = "The browser could not open. Use Open Browser to try again." }
            if self.accountPage { self.showSignIn() }
        }
        accountsObserver = NotificationCenter.default.addObserver(forName: ChatGPTAccountsWindow.didChange, object: nil, queue: .main) { [weak self] note in
            guard let self, note.object as AnyObject? !== self else { return }
            self.accountStatusLoaded = false
            if self.accountPage && !self.waiting { self.showSignIn() }
        }
        meowSessionObserver = NotificationCenter.default.addObserver(forName: MeowAccSession.didChange, object: nil, queue: nil) { [weak self] _ in
            let apply: @MainActor () -> Void = { [weak self] in
                guard let self else { return }
                let next = MeowAccSession.shared.status
                guard next != self.meowStatus else { return }
                self.meowStatus = next
                if !self.isOperationalAccessUnlocked {
                    self.showOperationalGate()
                } else if self.accountPage {
                    self.renderSignIn()
                } else if self.showingProjects {
                    self.refreshMeowMembershipInPlace()
                }
            }
            if Thread.isMainThread {
                MainActor.assumeIsolated(apply)
            } else {
                Task { @MainActor in apply() }
            }
        }
        if probe?.launcherPass == true {
            showProjects()
            probe?.connected(self)
        } else if initialMeowStatus != nil {
            if meowStatus.isOperationalAccessUnlocked { showProjects() }
            else { showOperationalGate() }
        } else {
            showWelcome(checking: true)
            checkMeowAccStatus(syncRemote: false)
        }
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }
    func present(account: Bool = false) {
        if meowStatusChecking {
            if let window { JourneyStyle.fitWindow(window, center: false) }
            window?.makeKeyAndOrderFront(nil)
            return
        }
        if !isOperationalAccessUnlocked {
            accountPage = false
            if !meowStatusChecked {
                showWelcome(checking: true)
                checkMeowAccStatus(syncRemote: false)
            } else {
                showOperationalGate()
            }
        } else {
            accountPage = account
            if account { showSignIn() } else if probe?.launcherPass != true { showProjects() }
        }
        if let window { JourneyStyle.fitWindow(window, center: false) }
        window?.makeKeyAndOrderFront(nil)
    }
    func suspend() {
        activityScan?.cancel(); activityScan = nil
        stopDevicePolling()
        account.stop()
        if waiting { accountMessage = "Sign-in was cancelled when the workspace opened. You can connect again after closing your workspaces." }
        waiting = false; disconnecting = false; accountStatusLoaded = false; browserURL = nil; window?.orderOut(nil)
    }
    func refresh() {
        if meowStatusChecking { return }
        if !isOperationalAccessUnlocked { showOperationalGate(); return }
        if !accountPage { refreshMeowMembershipInPlace() }
    }
    private func checkMeowAccStatus(syncRemote: Bool) {
        meowStatusChecked = true
        meowStatusChecking = true
        account.request("meowaccStatus", params: ["sync": syncRemote]) { [weak self] result in
            guard let self else { return }
            self.meowStatusChecking = false
            switch result {
            case .success(let data):
                self.meowStatus = MeowAccStatus(data)
            case .failure:
                if !self.meowStatus.isOperationalAccessUnlocked {
                    self.meowStatus = .signedOut
                }
            }
            MeowAccSession.shared.update(self.meowStatus)
            if self.meowStatus.isOperationalAccessUnlocked {
                self.gateView = nil
                self.onAuthUnlocked?()
                if !self.accountPage { self.showProjects() }
                if !syncRemote {
                    MeowAccSession.shared.refreshEntitlementNow()
                }
            } else {
                self.showOperationalGate()
                if self.meowStatus.authenticated && self.meowStatus.seatStatus?.lowercased() == "suspended" {
                    self.gateView?.setError("Your workspace seat is currently suspended in MEOW/ACC. Sign in to an active team or ask your workspace owner to reactivate your seat.")
                }
            }
        }
    }
    func showOperationalGate() {
        showingProjects = false; accountPage = false; activityScan?.cancel(); activityScan = nil
        studioHome?.dispose(); studioHome = nil; opsCardHost = nil
        let gate = OperationalGateView(defaultEndpoint: meowStatus.endpointURL)
        gate.onSubmitCredentials = { [weak self] sub in self?.submitMeowCredentials(sub) }
        gate.onStartGoogleSignIn = { [weak self] endpoint in self?.startMeowDeviceLink(endpoint: endpoint, provider: "google") }
        gate.onStartBrowserDeviceLink = { [weak self] endpoint in self?.startMeowDeviceLink(endpoint: endpoint, provider: nil) }
        gate.onCancelDeviceLink = { [weak self] in self?.stopDevicePolling() }
        gateView = gate
        install(gate)
    }
    private func submitMeowCredentials(_ sub: OperationalGateView.CredentialsSubmission) {
        stopDevicePolling()
        gateView?.setBusy(true, message: sub.mode == "signup" ? "Creating MEOW/ACC account & recording agreements…" : "Verifying MEOW/ACC credentials & team seat…")
        var params: [String: Any] = [
            "mode": sub.mode,
            "endpoint": sub.endpoint,
            "email": sub.email,
            "password": sub.password,
            "acceptTerms": sub.acceptTerms,
            "acceptPrivacy": sub.acceptPrivacy,
            "acceptTelemetry": sub.acceptTelemetry,
        ]
        if let name = sub.displayName, !name.isEmpty { params["displayName"] = name }
        if let ws = sub.workspaceName, !ws.isEmpty { params["workspaceName"] = ws }
        if let tier = sub.tier, !tier.isEmpty { params["tier"] = tier }
        account.request("meowaccSignIn", params: params) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let data):
                self.meowStatus = MeowAccStatus(data)
                MeowAccSession.shared.update(self.meowStatus)
                if self.meowStatus.isOperationalAccessUnlocked {
                    self.defaults.set(true, forKey: "journeyWelcomeCompleted")
                    self.gateView = nil
                    self.showProjects()
                    self.onAuthUnlocked?()
                } else {
                    self.gateView?.setError("Account verified, but workspace seat or legal agreements are incomplete.")
                }
            case .failure(let error):
                self.gateView?.setError(error.localizedDescription)
            }
        }
    }
    private func startMeowDeviceLink(endpoint: String, provider: String? = nil) {
        stopDevicePolling()
        gateView?.setBusy(true, message: provider == "google" ? "Opening Google sign-in via MEOW/ACC…" : "Requesting device verification code from MEOW/ACC…")
        var params: [String: Any] = ["endpoint": endpoint]
        if let provider, !provider.isEmpty { params["provider"] = provider }
        account.request("meowaccDeviceStart", params: params) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let data):
                guard let deviceCode = data["deviceCode"] as? String,
                      let userCode = data["userCode"] as? String else {
                    self.gateView?.setError("MEOW/ACC returned an invalid device authorization payload.")
                    return
                }
                self.pendingDeviceCode = deviceCode
                self.pendingDeviceEndpoint = (data["endpointUrl"] as? String) ?? endpoint
                let resolvedProvider = (data["authProvider"] as? String) ?? provider
                let verificationURL = (data["verificationUri"] as? String).flatMap { AccountClient.authorizationURL($0) }
                self.gateView?.setDeviceCodeWaiting(userCode, provider: resolvedProvider, verificationURL: verificationURL)
                self.devicePollTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
                    self?.pollMeowDeviceLink()
                }
            case .failure(let error):
                self.gateView?.setError(error.localizedDescription)
            }
        }
    }
    private func pollMeowDeviceLink() {
        guard let code = pendingDeviceCode, let endpoint = pendingDeviceEndpoint else { stopDevicePolling(); return }
        account.request("meowaccDevicePoll", params: ["endpoint": endpoint, "deviceCode": code]) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let data):
                let status = data["status"] as? String ?? "pending"
                if status == "approved", let summary = data["summary"] as? [String: Any] {
                    self.stopDevicePolling()
                    self.meowStatus = MeowAccStatus(summary)
                    MeowAccSession.shared.update(self.meowStatus)
                    if self.meowStatus.isOperationalAccessUnlocked {
                        self.defaults.set(true, forKey: "journeyWelcomeCompleted")
                        self.gateView = nil
                        self.showProjects()
                        self.onAuthUnlocked?()
                    }
                } else if status == "expired" {
                    self.stopDevicePolling()
                    self.gateView?.setError("Device authorization code expired. Click Authorize in Browser to try again.")
                }
            case .failure:
                break
            }
        }
    }
    private func stopDevicePolling() {
        devicePollTimer?.invalidate()
        devicePollTimer = nil
        pendingDeviceCode = nil
        pendingDeviceEndpoint = nil
    }
    @objc private func switchMeowWorkspacePicked() {
        let idx = teamSwitcher.indexOfSelectedItem
        guard meowStatus.workspaces.indices.contains(idx) else { return }
        let target = meowStatus.workspaces[idx]
        guard target.orgId != meowStatus.orgId else { return }
        account.request("meowaccSwitchOrg", params: ["orgId": target.orgId]) { [weak self] result in
            guard let self else { return }
            if case .success(let data) = result {
                self.meowStatus = MeowAccStatus(data)
                MeowAccSession.shared.update(self.meowStatus)
                if self.showingProjects { self.showProjects() }
            }
        }
    }
    private func signOutMeowAcc() {
        guard canChangeAccount() else {
            let alert = NSAlert()
            alert.messageText = "Close open workspaces first"
            alert.informativeText = "Close your active workspace windows before signing out of MEOW/ACC."
            alert.addButton(withTitle: "OK")
            if let window { alert.beginSheetModal(for: window) }
            return
        }
        account.request("meowaccSignOut") { [weak self] _ in
            guard let self else { return }
            self.meowStatus = .signedOut
            MeowAccSession.shared.update(.signedOut)
            self.showOperationalGate()
        }
    }
    private func install(_ view: NSView) { content = view; window?.contentView = view }
    private func centered(_ views: [NSView]) {
        let scroll = NSScrollView(); scroll.hasVerticalScroller = true; scroll.autohidesScrollers = true; scroll.drawsBackground = false
        let root = NSView(); root.translatesAutoresizingMaskIntoConstraints = false
        let stack = JourneyStyle.stack(views, spacing: 20)
        root.addSubview(stack)
        scroll.documentView = root
        let preferredWidth = stack.widthAnchor.constraint(equalToConstant: 490)
        preferredWidth.priority = .defaultHigh
        let centerY = stack.centerYAnchor.constraint(equalTo: root.centerYAnchor)
        centerY.priority = .defaultLow
        NSLayoutConstraint.activate([
            root.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
            root.heightAnchor.constraint(greaterThanOrEqualTo: scroll.contentView.heightAnchor),
            stack.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            centerY,
            preferredWidth,
            stack.widthAnchor.constraint(lessThanOrEqualTo: root.widthAnchor, constant: -48),
            stack.topAnchor.constraint(greaterThanOrEqualTo: root.topAnchor, constant: 24),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: root.bottomAnchor, constant: -24)
        ])
        for view in views { view.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true }
        install(scroll)
    }
    private func showWelcome(checking: Bool = false) {
        showingProjects = false; activityScan?.cancel(); activityScan = nil
        let mark = NSImageView()
        mark.image = (checking ? BrandAssets.codingMascot : BrandAssets.welcomeMascot) ?? BrandAssets.appIcon ?? NSImage(systemSymbolName: "bubble.left.and.bubble.right", accessibilityDescription: nil)
        mark.setAccessibilityElement(false)
        mark.heightAnchor.constraint(equalToConstant: 108).isActive = true; mark.imageScaling = .scaleProportionallyUpOrDown
        if checking {
            let progress = NSProgressIndicator(); progress.style = .spinning; progress.startAnimation(nil)
            centered([mark, JourneyStyle.label("MEOWACC", size: 30, weight: .semibold), JourneyStyle.label("Preparing your workspace…", size: 15, secondary: true), progress]); return
        }
        let start = JourneyButton("Get started", symbol: "arrow.right") { [weak self] in self?.finishWelcome() }
        start.keyEquivalent = "\r"; start.bezelColor = .controlAccentColor
        centered([mark, JourneyStyle.label("Build through conversation.", size: 32, weight: .semibold), JourneyStyle.label("Tell MEOWACC what you want to make. Stay close to the work, from the first idea to the final review.", size: 16, secondary: true), JourneyStyle.rule(), JourneyStyle.label("Open a project without signing in. Choose your model and provider in the workspace whenever you’re ready.", size: 15), start])
    }
    func showSignIn() {
        showingProjects = false; activityScan?.cancel(); activityScan = nil
        accountPage = true
        if !accountStatusLoaded && probe?.launcherPass != true {
            accountStatusLoaded = true
            account.request("status") { [weak self] result in
                guard let self else { return }
                if case .success(let data) = result {
                    self.accountList = ChatGPTAccountList(data)
                    self.connected = data["saved"] as? Bool == true || (self.accountList?.accounts.isEmpty == false)
                }
                if case .failure(let error) = result { self.accountMessage = error.localizedDescription; self.accountStatusLoaded = false }
                if self.accountPage { self.renderSignIn() }
            }
        }
        renderSignIn()
    }
    private func renderSignIn() {
        var views: [NSView] = []
        if meowStatus.authenticated {
            views.append(LauncherMembershipBar.buildAccountSettingsCard(
                status: meowStatus,
                canSignOut: canChangeAccount(),
                onOpenBilling: { [weak self] in self?.openMeowBilling() },
                onRefreshEntitlement: { MeowAccSession.shared.refreshEntitlementNow() },
                onSignOut: { [weak self] in self?.signOutMeowAcc() }
            ))
            views.append(JourneyStyle.rule())
        }
        views.append(JourneyStyle.label(waiting ? "Continue in your browser." : connected ? "Your ChatGPT connection" : "Connect ChatGPT (optional)", size: 30, weight: .semibold))
        let detail = waiting ? "Complete the sign-in in your browser, then return here. You can cancel and try again at any time." : connected ? (accountList?.summary() ?? "ChatGPT is connected on this Mac.") + " Add more accounts to switch when one reaches its usage limit; model access is checked when you start work." : "ChatGPT is one way to connect. You can also use your existing MEOWACC API key, compatible endpoint, or Claude Code setup. Choose your provider inside a workspace."
        views.append(JourneyStyle.label(detail, size: 15, secondary: true))
        if !accountMessage.isEmpty { let notice = JourneyStyle.label(accountMessage, size: 13); notice.isSelectable = true; views.append(notice) }
        if waiting {
            let progress = NSProgressIndicator(); progress.style = .spinning; progress.startAnimation(nil); views.append(progress)
            if let browserURL {
                let openBrowser = JourneyButton("Open Browser", symbol: "arrow.up.right.square") { NSWorkspace.shared.open(browserURL) }
                let copyLink = JourneyButton("Copy Sign-In Link", symbol: "doc.on.doc") { [weak self] in
                    NSPasteboard.general.clearContents(); NSPasteboard.general.setString(browserURL.absoluteString, forType: .string)
                    self?.accountMessage = "Sign-in link copied. Paste it into any browser or profile to continue."; self?.renderSignIn()
                }
                views.append(JourneyStyle.stack([openBrowser, copyLink, NSView()], vertical: false, spacing: 8))
            }
            let cancel = JourneyButton(cancelling ? "Cancelling…" : "Cancel sign-in") { [weak self] in self?.cancelSignIn() }
            cancel.isEnabled = !cancelling
            views.append(cancel)
        } else {
            // Adding or switching accounts is safe while workspaces are open: they pick the active account up on their next request.
            let signIn = JourneyButton(connected ? "Add another account…" : "Sign in with ChatGPT", symbol: connected ? "plus" : "person.crop.circle") { [weak self] in self?.signIn() }
            signIn.isEnabled = !disconnecting; signIn.bezelColor = connected ? nil : .controlAccentColor
            if connected {
                let manage = JourneyButton("Manage accounts…", symbol: "person.2") { ChatGPTAccountsWindow.shared.present() }
                manage.bezelColor = .controlAccentColor; manage.isEnabled = !disconnecting; views.append(manage)
            }
            views.append(signIn)
            if connected {
                let disconnect = JourneyButton("Sign out of all accounts") { [weak self] in self?.disconnect() }; disconnect.isEnabled = canChangeAccount() && !disconnecting; views.append(disconnect)
                if !canChangeAccount() { views.append(JourneyStyle.label("Close your workspace windows before signing out of every account.", size: 12, secondary: true)) }
            }
        }
        let returnTitle = isOperationalAccessUnlocked ? "Back to MEOWACC Studio" : "Continue to projects"
        let cont = JourneyButton(returnTitle, symbol: isOperationalAccessUnlocked ? "arrow.left" : "folder") { [weak self] in self?.finishWelcome() }
        cont.keyEquivalent = "\u{1b}"
        if !waiting && !connected { cont.keyEquivalent = "\r" }
        views.append(cont)
        centered(views)
    }
    private func signIn() {
        guard !waiting, !disconnecting else { return }
        waiting = true; cancelling = false; browserURL = nil; accountMessage = ""; showSignIn()
        account.request("signIn") { [weak self] result in
            guard let self else { return }; self.waiting = false; self.cancelling = false; self.browserURL = nil
            switch result {
            case .success(let data):
                self.accountList = ChatGPTAccountList(data)
                self.connected = data["saved"] as? Bool == true || (self.accountList?.accounts.isEmpty == false)
                self.accountMessage = data["accessChecked"] as? Bool == true && (data["modelCount"] as? Int ?? 0) > 0 ? "Connected. Available models were retrieved." : "Sign-in saved. Model access could not be confirmed; check your account or try connecting again."
                NotificationCenter.default.post(name: ChatGPTAccountsWindow.didChange, object: self)
            case .failure(let error): self.accountMessage = error.localizedDescription
            }
            if self.accountPage { self.renderSignIn() }
        }
    }
    private func cancelSignIn() {
        guard !cancelling else { return }
        cancelling = true; accountMessage = "Cancelling sign-in…"; showSignIn()
        account.request("cancel") { _ in }
    }
    private func disconnect() {
        guard canChangeAccount(), !waiting, !disconnecting else { return }
        disconnecting = true; accountMessage = "Disconnecting…"; renderSignIn()
        account.request("signOut") { [weak self] result in
            guard let self else { return }
            self.disconnecting = false
            switch result {
            case .success(let data):
                self.accountList = ChatGPTAccountList(data)
                self.connected = false; self.accountMessage = "The saved connection was removed from this Mac."
                NotificationCenter.default.post(name: ChatGPTAccountsWindow.didChange, object: self)
            case .failure(let error): self.accountMessage = error.localizedDescription
            }
            if self.accountPage { self.renderSignIn() }
        }
    }
    private func finishWelcome() {
        if waiting { account.stop(); waiting = false; browserURL = nil; accountStatusLoaded = false }
        if !isOperationalAccessUnlocked { showOperationalGate(); return }
        defaults.set(true, forKey: "journeyWelcomeCompleted"); showProjects()
    }
    private func showProjects() {
        guard isOperationalAccessUnlocked else { showOperationalGate(); return }
        accountPage = false; showingProjects = true
        let perms = meowStatus.effectivePermissions
        syncTeamSwitcherItems()
        let host = NSView(); host.translatesAutoresizingMaskIntoConstraints = false
        opsCardHost = host
        LauncherMembershipBar.install(makeMembershipCard(), in: host)

        let title = JourneyStyle.label(pinnedOnly ? "Pinned projects" : "Operational Home", size: 30, weight: .semibold)
        let create = StudioTheme.warmCTAButton("New Project…", symbol: "plus") { [weak self] in self?.onCreateProject?() }
        let open = JourneyButton("Open existing workspace…", symbol: "folder.badge.plus") { [weak self] in self?.onOpenFolder?() }
        let playChess = JourneyButton("Meow/ACC Chess", symbol: "checkerboard.rectangle") {
            StandaloneChessWindow.shared.present()
        }
        playChess.toolTip = "Open Meow/ACC Chess standalone — play vs 6 Nekomimi companions, puzzles, or local 2P (⇧⌘J)"
        let actions = JourneyStyle.stack([create, open, playChess, NSView()], vertical: false)
        sortPicker.removeAllItems(); sortPicker.addItems(withTitles: ProjectSort.allCases.map(\.title))
        sortPicker.selectItem(at: ProjectSort.allCases.firstIndex(of: sort) ?? 0)
        sortPicker.target = self; sortPicker.action = #selector(sortChanged)
        sortPicker.setAccessibilityLabel("Sort projects")
        let toolbar = JourneyStyle.stack([search, JourneyStyle.label("Sort by", size: 12, secondary: true), sortPicker], vertical: false, spacing: 8)
        search.setContentHuggingPriority(.init(1), for: .horizontal)
        search.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let refresh = JourneyButton("Refresh", symbol: "arrow.clockwise") { [weak self] in self?.scanDates() }
        refresh.toolTip = "Refresh project creation and modification dates. Dependency, version-control, and build folders are excluded."
        refreshDatesButton = refresh
        datesStatus.maximumNumberOfLines = 1; datesStatus.lineBreakMode = .byTruncatingTail
        datesStatus.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        datesStatus.setContentHuggingPriority(.init(1), for: .horizontal)
        let dateToolbar = JourneyStyle.stack([datesStatus, refresh], vertical: false)
        let scroll = NSScrollView(); scroll.documentView = table; scroll.hasVerticalScroller = true
        scroll.drawsBackground = false; scroll.automaticallyAdjustsContentInsets = false
        scroll.contentInsets = NSEdgeInsets(top: 0, left: 0, bottom: 12, right: 0)
        scroll.setContentHuggingPriority(.init(1), for: .vertical)
        let openSelected = JourneyButton("Open selected", symbol: "arrow.right") { [weak self] in self?.openSelected() }
        let pin = JourneyButton("Pin", symbol: "pin") { [weak self] in self?.pinSelected() }
        let more = JourneyButton("More…", symbol: "ellipsis") { [weak self] in self?.showProjectMenu() }
        more.toolTip = "Show in Finder, copy the path, or remove the selected project from this list."
        projectActions = [openSelected, pin, more]
        let footer = JourneyStyle.stack(projectActions, vertical: false)
        let main = JourneyStyle.stack([title, host, actions, toolbar, dateToolbar, JourneyStyle.rule(), empty, scroll, footer], spacing: 12)
        main.edgeInsets = NSEdgeInsets(top: 24, left: 32, bottom: 20, right: 32)
        for view in main.arrangedSubviews { view.widthAnchor.constraint(equalTo: main.widthAnchor, constant: -64).isActive = true }
        main.setContentHuggingPriority(.init(1), for: .horizontal)

        if !appearanceLockedByProbe {
            window?.appearance = NSAppearance(named: .darkAqua)
            window?.backgroundColor = StudioTheme.railBackground
            window?.titlebarAppearsTransparent = true
        }
        let orgSub = LauncherMembershipBar.formattedOrgSubtitle(for: meowStatus)
        studioHome?.dispose()
        studioHomeBuildCount += 1
        let home = StudioHomeContainerView(
            runtime: .shared,
            ideHubView: main,
            orgSubtitle: orgSub,
            showSwarmRadar: perms.swarmRadarEnabled,
            startRuntimeImmediately: probe == nil && ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
        )
        home.onChooseWorkspace = { [weak self] in self?.onOpenFolder?() }
        home.onOpenModels = { [weak self] in self?.openStudioModels() }
        home.onOpenAccounts = { [weak self] in self?.showSignIn() }
        home.onOpenBilling = { [weak self] in self?.openMeowBilling() }
        home.onOpenOps = { [weak self] in
            guard let self, let url = URL(string: "\(self.meowStatus.endpointURL)/ops") else { return }
            NSWorkspace.shared.open(url)
        }
        home.onOpenSwarmRadar = { SwarmRadarWindow.shared.present() }
        home.onOpenChess = { StandaloneChessWindow.shared.present() }
        home.onOpenShortcuts = { [weak self] in self?.presentShortcutsSheet() }
        studioHome = home
        install(home); refreshProjects(); scanDates()
    }
    func openMeowBilling() {
        MeowAccSession.shared.openBillingInBrowser(overrideURL: meowStatus.resolvedUpgradeURL)
    }
    private func syncTeamSwitcherItems() {
        guard meowStatus.workspaces.count > 1 else { return }
        teamSwitcher.removeAllItems()
        for ws in meowStatus.workspaces { teamSwitcher.addItem(withTitle: "\(ws.name) (\(ws.tier.uppercased()))") }
        if let activeIdx = meowStatus.workspaces.firstIndex(where: { $0.orgId == meowStatus.orgId }) { teamSwitcher.selectItem(at: activeIdx) }
        teamSwitcher.target = self; teamSwitcher.action = #selector(switchMeowWorkspacePicked)
    }
    private func makeMembershipCard() -> NSBox {
        LauncherMembershipBar.build(status: meowStatus, teamSwitcher: teamSwitcher, onOpenBilling: { [weak self] in self?.openMeowBilling() }, onRefreshEntitlement: { MeowAccSession.shared.refreshEntitlementNow() })
    }
    private func refreshMeowMembershipInPlace() {
        guard let studioHome, let opsCardHost else { showProjects(); return }
        syncTeamSwitcherItems()
        LauncherMembershipBar.install(makeMembershipCard(), in: opsCardHost)
        studioHome.syncMembershipChrome(orgSubtitle: LauncherMembershipBar.formattedOrgSubtitle(for: meowStatus), showSwarmRadar: meowStatus.effectivePermissions.swarmRadarEnabled)
    }
    func selectStudioDestination(_ dest: HomeDestination) { studioHome?.selectDestination(dest) }
    func openStudioQuickSwitcher() { studioHome?.presentQuickSwitcher() }
    func toggleStudioSidebar() { studioHome?.toggleSidebar() }
    func focusStudioComposer() {
        studioHome?.selectDestination(.bots)
        if MeowAccSession.shared.canAccessBots { studioHome?.botChatView.focusComposer() }
    }
    func openStudioModels() {
        guard let window else { return }
        SharedStudioRuntime.shared.ensureStarted()
        if let picker = studioModelPicker {
            if picker.window?.isVisible == true { picker.window?.makeKeyAndOrderFront(nil) }
            else { picker.present(for: window) }
            return
        }
        let picker = ModelPicker(client: SharedStudioRuntime.shared.client, canApply: { true }) { selection in
            SharedStudioRuntime.shared.updateActiveModel(selection)
        }
        studioModelPicker = picker
        picker.present(for: window)
    }
    private func presentShortcutsSheet() {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = "MEOWACC Studio Keyboard Shortcuts"
        alert.informativeText = """
        Navigation
          ⌘1  MAJO Studio     ⌘3  IDE Workspaces
          ⌘4  Overlay Studio  ⌘K  Quick Switcher
          ⌘B  Toggle Sidebar  ⌘L  Focus Bot Composer

        Workspaces & Models
          ⇧⌘M  Model & Provider Picker
          ⌘O   Open IDE Folder   ⇧⌘N  New Project

        Execution & Shared Mac Control
          ⌘↩  Send / Launch MAJO   ⌥↩  Queue Background Job
          ⌥Space  Floating Overlay  ⌥V  Hands-Free Voice
          ⌃⌥Esc   Emergency Stop / Take Over Mac
        """
        alert.addButton(withTitle: "Done")
        alert.beginSheetModal(for: window)
    }
    @objc private func sortChanged() {
        guard ProjectSort.allCases.indices.contains(sortPicker.indexOfSelectedItem) else { return }
        sort = ProjectSort.allCases[sortPicker.indexOfSelectedItem]
        if probe == nil { defaults.set(sort.rawValue, forKey: "projectLibrary.sort") }; refreshProjects()
    }
    private func scanDates() {
        activityScan?.cancel(); datesStatus.stringValue = "Checking project dates…"; refreshDatesButton?.isEnabled = false
        activityScan = ProjectActivityReader.scan(library.projects) { [weak self] activity in
            guard let self, self.showingProjects else { return }
            self.activityScan = nil; self.projectActivity = activity; self.lastDateRefresh = Date()
            self.refreshDatesButton?.isEnabled = true
            let partial = activity.values.contains { $0.incomplete }
            self.datesStatus.stringValue = partial ? "Some dates are partial or unavailable." : "Project dates refreshed."
            self.datesStatus.toolTip = (partial ? "Some folders could not be fully checked. Modification dates show the latest change found. Refresh to check again. " : "")
                + "Dates include project files. Dependency, version-control, build, cache, and runtime folders are excluded."
            self.refreshProjects()
        }
    }
    func windowDidBecomeKey(_ notification: Notification) {
        if showingProjects && activityScan == nil && Date().timeIntervalSince(lastDateRefresh) > 30 { scanDates() }
    }
    private func refreshProjects() {
        let selected = selectedProject?.path
        entries = library.matching(search.stringValue, pinnedOnly: pinnedOnly, sort: sort, activity: projectActivity); table.reloadData()
        if let selected, let index = entries.firstIndex(where: { $0.path == selected }) { table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false) }
        else { table.deselectAll(nil) }
        updateProjectActions()
        empty.stringValue = !search.stringValue.isEmpty ? "No matching projects. Try another name or folder path." : pinnedOnly ? "Pin a project to keep it close." : "Create your first project with New Project, or open an existing folder."
        empty.isHidden = !entries.isEmpty
    }
    private func updateProjectActions() {
        for button in projectActions { button.isEnabled = selectedProject != nil }
        guard projectActions.count >= 2 else { return }
        projectActions[0].title = selectedProject?.exists == false ? "Locate folder…" : "Open selected"
        projectActions[1].title = selectedProject?.pinned == true ? "Unpin" : "Pin"
        for button in projectActions { button.setAccessibilityLabel(button.title) }
    }
    var canFindProjects: Bool { showingProjects && window?.attachedSheet == nil }
    func focusSearch() { guard canFindProjects else { return }; window?.makeFirstResponder(search); search.selectText(nil) }
    func tableViewSelectionDidChange(_ notification: Notification) { updateProjectActions() }
    func controlTextDidChange(_ obj: Notification) { refreshProjects() }
    @objc private func searchPerformed() { refreshProjects() }
    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard !textView.hasMarkedText() else { return false }
        if commandSelector == #selector(NSResponder.moveDown(_:)), !entries.isEmpty {
            table.selectRowIndexes(IndexSet(integer: max(0, table.selectedRow)), byExtendingSelection: false)
            window?.makeFirstResponder(table); return true
        }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)), !textView.hasMarkedText() {
            search.stringValue = ""; refreshProjects(); return true
        }
        if commandSelector == #selector(NSResponder.insertNewline(_:)), !textView.hasMarkedText(), !entries.isEmpty {
            if selectedProject == nil { table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false) }
            openSelected(); return true
        }
        return false
    }
    private var selectedProject: WorkspaceProject? { entries.indices.contains(table.selectedRow) ? entries[table.selectedRow] : nil }
    @objc private func openSelected() {
        guard let project = selectedProject else { return }
        if project.exists { onOpenProject?(URL(fileURLWithPath: project.path)) } else { locate(project) }
    }
    private func pinSelected() { if let project = selectedProject { library.togglePin(project.path); refreshProjects() } }
    func projectMenu(_ project: WorkspaceProject) -> NSMenu {
        let menu = NSMenu(); menu.autoenablesItems = false
        func add(_ title: String, _ action: Selector, enabled: Bool = true) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self; item.representedObject = project.path; item.isEnabled = enabled
        }
        add(project.exists ? "Open Project" : "Locate Folder…", #selector(openMenuProject(_:)))
        add(project.pinned ? "Unpin" : "Pin", #selector(pinMenuProject(_:)))
        menu.addItem(.separator())
        add("Show in Finder", #selector(revealMenuProject(_:)), enabled: project.exists)
        add("Copy Folder Path", #selector(copyMenuPath(_:)))
        menu.addItem(.separator())
        add("Remove from List", #selector(removeMenuProject(_:)))
        menu.items.last?.toolTip = "Removes this saved entry. Files stay on disk."
        return menu
    }
    private func menuProject(_ sender: NSMenuItem) -> WorkspaceProject? { library.projects.first { $0.path == sender.representedObject as? String } }
    private func showProjectMenu() {
        guard let project = selectedProject, let button = projectActions.last else { return }
        projectMenu(project).popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY + 4), in: button)
    }
    @objc private func openMenuProject(_ sender: NSMenuItem) {
        guard let project = menuProject(sender) else { return }
        if project.exists { onOpenProject?(URL(fileURLWithPath: project.path)) } else { locate(project) }
    }
    @objc private func pinMenuProject(_ sender: NSMenuItem) { if let project = menuProject(sender) { library.togglePin(project.path); refreshProjects() } }
    @objc private func removeMenuProject(_ sender: NSMenuItem) { if let project = menuProject(sender) { library.remove(project.path); refreshProjects() } }
    @objc private func revealMenuProject(_ sender: NSMenuItem) {
        if let project = menuProject(sender), project.exists { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: project.path)]) }
    }
    @objc private func copyMenuPath(_ sender: NSMenuItem) {
        guard let project = menuProject(sender) else { return }; NSPasteboard.general.clearContents(); NSPasteboard.general.setString(project.path, forType: .string)
    }
    private func locate(_ project: WorkspaceProject) {
        guard let window, window.attachedSheet == nil else { return }
        let panel = NSOpenPanel(); panel.title = "Locate \(project.name)"; panel.prompt = "Use This Folder"
        panel.message = "Choose this project’s current folder to update its saved location. Your pin is preserved."
        panel.canChooseFiles = false; panel.canChooseDirectories = true; panel.allowsMultipleSelection = false
        panel.beginSheetModal(for: window) { [weak self] response in
            guard let self, response == .OK, let url = panel.url else { return }
            do {
                let path = try self.library.relocate(project.path, to: url)
                self.search.stringValue = ""; self.refreshProjects()
                if let index = self.entries.firstIndex(where: { $0.path == path }) { self.table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false) }
                self.scanDates(); self.window?.makeFirstResponder(self.table)
            } catch {
                let alert = NSAlert(); alert.messageText = "Couldn’t update the project location."
                alert.informativeText = "The original entry is still saved. Check that the new folder is available and try again."
                alert.beginSheetModal(for: window)
            }
        }
    }
    func numberOfRows(in tableView: NSTableView) -> Int { entries.count }
    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard entries.indices.contains(row) else { return nil }
        let project = entries[row], cell = NSTableCellView()
        let name = JourneyStyle.label(project.name + (project.pinned ? " · Pinned" : ""), size: 15, weight: .semibold)
        name.maximumNumberOfLines = 1; name.lineBreakMode = .byTruncatingMiddle
        let path = JourneyStyle.label(project.path, size: 12, secondary: true); path.maximumNumberOfLines = 1; path.lineBreakMode = .byTruncatingMiddle
        let activity = projectActivity[project.path]
        let opened = project.lastOpened.timeIntervalSince1970 > 0 ? project.lastOpened.formatted(date: .abbreviated, time: .shortened) : "Unknown"
        let modified = activity?.modified?.formatted(date: .abbreviated, time: .shortened) ?? (activityScan == nil ? "Unavailable" : "Checking…")
        let created = activity?.created?.formatted(date: .abbreviated, time: .shortened) ?? (activityScan == nil ? "Unavailable" : "Checking…")
        let primaryDate: String
        switch sort {
        case .recentlyModified: primaryDate = "Modified \(modified)\(activity?.incomplete == true ? " · partial" : "")"
        case .newestCreated, .oldestCreated: primaryDate = "Created \(created)"
        default: primaryDate = "Opened \(opened)"
        }
        let date = JourneyStyle.label(primaryDate, size: 11, secondary: true)
        date.maximumNumberOfLines = 1; date.lineBreakMode = .byTruncatingTail
        let details = "\(project.path)\nLast opened: \(opened)\nLast modified: \(modified)\(activity?.incomplete == true ? " (partial scan)" : "")\nCreated: \(created)"
        let labels = JourneyStyle.stack([name, path, date], spacing: 4)
        let icon = NSImageView(image: NSImage(systemSymbolName: project.exists ? "folder.fill" : "folder.badge.questionmark", accessibilityDescription: nil)!)
        icon.contentTintColor = .controlAccentColor; icon.widthAnchor.constraint(equalToConstant: 30).isActive = true
        let status = JourneyStyle.label(project.exists ? "" : "Unavailable", size: 11, secondary: true)
        status.maximumNumberOfLines = 1; status.lineBreakMode = .byClipping
        status.setContentHuggingPriority(.required, for: .horizontal); status.setContentCompressionResistancePriority(.required, for: .horizontal)
        status.isHidden = project.exists
        let root = JourneyStyle.stack([icon, labels, status], vertical: false, spacing: 16)
        root.distribution = .fill
        cell.addSubview(root); JourneyStyle.pin(root, to: cell, inset: 12)
        labels.setContentHuggingPriority(.init(1), for: .horizontal)
        labels.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        for view in [name, path, date] { view.widthAnchor.constraint(equalTo: labels.widthAnchor).isActive = true; view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal) }
        cell.textField = name; cell.imageView = icon; cell.toolTip = details; cell.setAccessibilityLabel("\(project.name). \(details)")
        return cell
    }
    deinit {
        activityScan?.cancel()
        account.stop()
        if let accountsObserver { NotificationCenter.default.removeObserver(accountsObserver) }
        if let meowSessionObserver { NotificationCenter.default.removeObserver(meowSessionObserver) }
    }
    func dispose() {
        studioModelPicker?.dispose(); studioModelPicker = nil
        studioHome?.dispose(); studioHome = nil
        activityScan?.cancel(); activityScan = nil
        account.stop()
        if let accountsObserver { NotificationCenter.default.removeObserver(accountsObserver); self.accountsObserver = nil }
        if let meowSessionObserver { NotificationCenter.default.removeObserver(meowSessionObserver); self.meowSessionObserver = nil }
        onOpenFolder = nil; onCreateProject = nil; onOpenProject = nil; canChangeAccount = { true }
    }
    func windowWillClose(_ notification: Notification) { activityScan?.cancel(); activityScan = nil; account.stop(); waiting = false; cancelling = false; disconnecting = false; accountStatusLoaded = false; browserURL = nil }
    func navigateProbe(_ step: String) {
        guard probe?.launcherPass == true else { return }
        switch step {
        case "splash": showWelcome(checking: true)
        case "welcome": showWelcome()
        case "signin": connected = false; showSignIn()
        case "projects": search.stringValue = ""; showProjects()
        case "sort-modified":
            sortPicker.selectItem(at: ProjectSort.allCases.firstIndex(of: .recentlyModified) ?? 0); sortChanged()
        case "select-first":
            if !entries.isEmpty { table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false) }
        case "select-unavailable":
            if let index = entries.firstIndex(where: { !$0.exists }) {
                table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false); table.scrollRowToVisible(index)
            }
        case "new-project": onCreateProject?()
        case "dark": appearanceLockedByProbe = true; window?.appearance = NSAppearance(named: .darkAqua)
        case "light": appearanceLockedByProbe = true; window?.appearance = NSAppearance(named: .aqua)
        case "narrow-projects":
            window?.setFrame(NSRect(origin: window?.frame.origin ?? .zero, size: NSSize(width: 720, height: 480)), display: true); showProjects()
        default: break
        }
    }
}
