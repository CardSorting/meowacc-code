// [LAYER: UI]
import AppKit

/// Modeless two-pane Master–Detail Model & Provider settings panel (System Settings / Cursor / Raycast ergonomics).
/// Left pane: live searchable, status-badged `ProviderListView` (All / Ready / Frontier / Local / Gateways).
/// Right pane: selected provider status, contextual credentials (with reveal/paste/portal), recent chips, and searchable `ModelChoiceList`.
final class ModelPicker: NSWindowController, NSWindowDelegate, NSTextFieldDelegate {
    let request: (String, [String: Any], @escaping (Result<[String: Any], Error>) -> Void) -> Void
    let connected: () -> Bool
    private let supportsDiscovery: () -> Bool
    private let supportsCredentials: () -> Bool
    private let canApply: () -> Bool
    private let onSelection: (WorkspaceModelSelection) -> Void

    // Master pane
    let providerList = ProviderListView(frame: .zero)

    // Detail pane header & status
    let providerHeading = JourneyStyle.label("Model & Provider", size: 17, weight: .semibold)
    let readinessPillLabel = NSTextField(labelWithString: "")
    let readinessPillBox = NSView()
    let detail = JourneyStyle.label("", size: 12, secondary: true)
    let status = JourneyStyle.label("Loading current selection…", size: 12)
    let recentRow = NSStackView()

    // Contextual credential / auth rows
    let apiKey = NSSecureTextField()
    let apiKeyPlain = NSTextField()
    let revealKey = NSButton()
    let pasteKey = NSButton(title: "Paste", target: nil, action: nil)
    let saveKey = NSButton(title: "Save Key", target: nil, action: nil)
    let removeKey = NSButton(title: "Remove Key", target: nil, action: nil)
    let openPortal = NSButton(title: "Get Key ↗", target: nil, action: nil)
    let keyStatus = JourneyStyle.label("", size: 11, secondary: true)
    let credentialsRow = NSStackView()
    private var isKeyRevealed = false
    private var keyPending = false
    var keySaved = false
    var keyConfigured = false

    let appleIntelligenceStatus = JourneyStyle.label("", size: 11, secondary: true)
    let openAppleIntelligence = NSButton(title: "Open Apple Intelligence Settings…", target: nil, action: nil)
    let appleIntelligenceRow = NSStackView()
    let openChatGPTAccounts = NSButton(title: "Manage ChatGPT accounts…", target: nil, action: nil)
    let chatGPTAccountsRow = NSStackView()
    let xaiStatusLabel = JourneyStyle.label("Uses your SuperGrok / Grok CLI OAuth account.", size: 11.5, secondary: true)
    let xaiSignInButton = NSButton(title: "Sign in with Grok…", target: nil, action: nil)
    let xaiDeviceCodeButton = NSButton(title: "Device Code…", target: nil, action: nil)
    let xaiOpenBrowserButton = NSButton(title: "Open Browser", target: nil, action: nil)
    let xaiCopyLinkButton = NSButton(title: "Copy Link", target: nil, action: nil)
    let xaiPasteRedirectButton = NSButton(title: "Paste URL…", target: nil, action: nil)
    let xaiUsageButton = NSButton(title: "Usage", target: nil, action: nil)
    let xaiImportButton = NSButton(title: "Import ~/.grok", target: nil, action: nil)
    let xaiSignOutButton = NSButton(title: "Sign Out", target: nil, action: nil)
    let xaiAccountsRow = NSStackView()
    var xaiSigningIn = false
    var pendingXaiAuthURL: URL?
    var pendingXaiDeviceCode: String?
    var xaiDevicePollWorkItem: DispatchWorkItem?
    var xaiUsageBadge: String?
    var lastXaiUsageFetchAt: Date?
    weak var observedClient: RuntimeClient?
    var browserObserverToken: UUID?
    private var accountsObserver: NSObjectProtocol?
    private var xaiAccountsObserver: NSObjectProtocol?

    // Model list & custom entry
    let model = NSTextField()
    let modelChoice = ModelChoiceList(frame: .zero)
    let customRow = NSStackView()
    let apply = NSButton(title: "Switch Model", target: nil, action: nil)
    let reload = NSButton(title: "Refresh", target: nil, action: nil)
    let availability = JourneyStyle.label("", size: 11, secondary: true)
    let catalogStatus = JourneyStyle.label("", size: 11, secondary: true)
    let modelInformation = JourneyStyle.label("", size: 11, secondary: true)

    // State
    private var providers = [WorkspaceModelCatalog.Provider]()
    private var recentSelections = [WorkspaceModelSelection]()
    private var suggestions = [String]()
    var customMode = false
    private var customProviders = Set<String>()
    private var forceDiscovery = false
    private var failure: String?
    private var reconciled = false
    private var blocked: String?
    private var preserveDraft = false
    private var selection: WorkspaceModelSelection?
    private var remembered = [String: String]()
    private var displayedProvider: String?
    private var pending = false
    private var dismissed = false
    private var loadID = UUID()
    private var resetRevision = false
    private weak var previousResponder: NSResponder?
    private var focusModelAfterLoad = false
    private var discoveries = [String: WorkspaceModelDiscovery]()
    private var discoveryRequests = [String: UUID]()

    convenience init(client: RuntimeClient, canApply: @escaping () -> Bool, onSelection: @escaping (WorkspaceModelSelection) -> Void) {
        self.init(
            request: { method, params, completion in client.request(method, params: params, completion: completion) },
            connected: { client.isReady },
            supportsDiscovery: { client.capabilities.contains("model-discovery-v1") },
            supportsCredentials: { client.capabilities.contains("openrouter-credentials-v1") || client.capabilities.contains("multi-provider-parity-v1") },
            canApply: canApply,
            onSelection: onSelection
        )
        attachBrowserAuthObserver(to: client)
    }

    init(
        request: @escaping (String, [String: Any], @escaping (Result<[String: Any], Error>) -> Void) -> Void,
        connected: @escaping () -> Bool,
        supportsDiscovery: @escaping () -> Bool = { false },
        supportsCredentials: @escaping () -> Bool = { false },
        canApply: @escaping () -> Bool,
        onSelection: @escaping (WorkspaceModelSelection) -> Void
    ) {
        self.supportsCredentials = supportsCredentials
        self.request = request; self.connected = connected; self.supportsDiscovery = supportsDiscovery
        self.canApply = canApply; self.onSelection = onSelection

        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 860, height: 600),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered,
            defer: false
        )
        panel.title = "Model & Provider"
        panel.minSize = NSSize(width: 680, height: 500)
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        super.init(window: panel)
        panel.delegate = self

        configureCredentialControls()
        configureProviderAndModelControls()
        buildTwoPaneLayout(in: panel)

        accountsObserver = NotificationCenter.default.addObserver(forName: ChatGPTAccountsWindow.didChange, object: nil, queue: .main) { [weak self] _ in
            guard let self, self.window?.isVisible == true else { return }
            self.load()
        }
        xaiAccountsObserver = NotificationCenter.default.addObserver(forName: .xaiAccountsDidChange, object: nil, queue: .main) { [weak self] note in
            guard let self, (note.object as AnyObject?) !== self else { return }
            if let badge = note.userInfo?["usageBadge"] as? String { self.xaiUsageBadge = badge }
            if self.window?.isVisible == true { self.loadXaiAccountStatus(); self.load() }
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    func present(for parent: NSWindow) {
        guard let window else { return }
        dismissed = false
        previousResponder = parent.firstResponder
        focusModelAfterLoad = true
        forceDiscovery = true
        parent.addChildWindow(window, ordered: .above)
        syncPresentation(recenter: true)
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(modelChoice.search)
        load()
    }

    func syncPresentation(recenter: Bool = false) {
        guard let window, let parent = window.parent else { return }
        window.appearance = parent.appearance
        if recenter {
            let visible = parent.screen?.visibleFrame ?? parent.frame
            let x = min(max(parent.frame.midX - window.frame.width / 2, visible.minX), visible.maxX - window.frame.width)
            let y = min(max(parent.frame.midY - window.frame.height / 2, visible.minY), visible.maxY - window.frame.height)
            window.setFrameOrigin(NSPoint(x: x, y: y))
        }
    }

    private var currentKeyDraft: String {
        (isKeyRevealed ? apiKeyPlain.stringValue : apiKey.stringValue).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func clearKeyDraft() {
        apiKey.stringValue = ""
        apiKeyPlain.stringValue = ""
        setKeyRevealed(false)
    }

    private func setKeyRevealed(_ revealed: Bool) {
        let draft = isKeyRevealed ? apiKeyPlain.stringValue : apiKey.stringValue
        isKeyRevealed = revealed
        apiKey.stringValue = draft
        apiKeyPlain.stringValue = draft
        apiKey.isHidden = revealed
        apiKeyPlain.isHidden = !revealed
        revealKey.image = NSImage(
            systemSymbolName: revealed ? "eye.slash" : "eye",
            accessibilityDescription: revealed ? "Hide API key" : "Show API key"
        )
    }

    @objc func toggleKeyReveal() {
        setKeyRevealed(!isKeyRevealed)
        window?.makeFirstResponder(isKeyRevealed ? apiKeyPlain : apiKey)
    }

    @objc func pasteKeyFromClipboard() {
        guard let raw = NSPasteboard.general.string(forType: .string) else { return }
        let clean = WorkspaceModelSelection.sanitizeApiKeyInput(raw)
        apiKey.stringValue = clean
        apiKeyPlain.stringValue = clean
        refreshAvailability()
        window?.makeFirstResponder(isKeyRevealed ? apiKeyPlain : apiKey)
    }

    @objc func openKeyPortal() {
        guard let id = displayedProvider else { return }
        let catalogPortal = providers.first(where: { $0.id == id })?.portalUrl
        let specPortal = ModelPickerMetadata.credentialSpec(for: id)?.keyPortal
        guard let url = WorkspaceModelSelection.validatedPortalURL(catalogPortal ?? specPortal) else { return }
        NSWorkspace.shared.open(url)
    }

    private var draftModel: String { model.stringValue.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var dirty: Bool { guard let selection else { return false }; return displayedProvider != selection.provider || draftModel != selection.model }
    private var validation: String? {
        if displayedProvider == "openrouter" && !draftModel.contains("/") { return "Enter an OpenRouter model ID, such as anthropic/claude-sonnet-4.5." }
        guard WorkspaceModelSelection.validModel(draftModel) else { return "Enter a model ID of up to 200 characters, without spaces." }
        if (displayedProvider == "openai-codex" || displayedProvider == "nous" || displayedProvider == "apple-playground") && draftModel.lowercased().hasPrefix("claude-") {
            return "Choose Claude Code for a native Claude model, or enter a compatible model ID."
        }
        return nil
    }

    @objc func showChatGPTAccounts() { ChatGPTAccountsWindow.shared.present() }
    @objc func showAppleIntelligenceSettings() { OnDevicePlaygroundService.shared.openAppleIntelligenceSettings() }

    func updateReadinessPill() {
        guard let id = displayedProvider, let item = providers.first(where: { $0.id == id }) else {
            readinessPillBox.isHidden = true; return
        }
        let isActive = selection?.provider == id
        let text: String
        let tint: NSColor
        if isActive {
            text = "Active"; tint = .controlAccentColor
        } else if item.isLocal {
            text = "Local · Zero-Key"; tint = .systemGreen
        } else if keyConfigured || item.configured {
            text = "Ready"; tint = .systemGreen
        } else if item.authKind == .oauth {
            text = "Sign-In"; tint = .secondaryLabelColor
        } else {
            text = "Key Needed"; tint = .systemOrange
        }
        readinessPillLabel.stringValue = text
        readinessPillLabel.textColor = tint
        readinessPillBox.layer?.backgroundColor = tint.withAlphaComponent(0.14).cgColor
        readinessPillBox.isHidden = false
    }

    func refreshAvailability() {
        syncPresentation()
        let editable = !dismissed && !pending && !keyPending && selection != nil
        let spec = ModelPickerMetadata.credentialSpec(for: displayedProvider ?? "")
        let hasCredentials = spec != nil
        credentialsRow.isHidden = !hasCredentials || !supportsCredentials()

        let portalURL = displayedProvider.flatMap { id in
            WorkspaceModelSelection.validatedPortalURL(providers.first(where: { $0.id == id })?.portalUrl ?? spec?.keyPortal)
        }
        openPortal.isHidden = portalURL == nil

        let isApplePlayground = displayedProvider == "apple-playground"
        appleIntelligenceRow.isHidden = !isApplePlayground
        chatGPTAccountsRow.isHidden = displayedProvider != "openai-codex"
        xaiAccountsRow.isHidden = displayedProvider != "xai-auth"
        xaiSignInButton.isEnabled = connected() && editable
        xaiDeviceCodeButton.isEnabled = connected() && editable
        xaiUsageButton.isEnabled = connected() && editable
        xaiImportButton.isEnabled = connected() && editable
        xaiSignOutButton.isEnabled = connected() && editable
        if isApplePlayground {
            let localStatus = OnDevicePlaygroundService.shared.localTextModelStatus()
            appleIntelligenceStatus.stringValue = OnDevicePlaygroundService.shared.statusSummary()
            openAppleIntelligence.isHidden = localStatus == "ready"
        }

        let keyEditable = connected() && editable && canApply()
        apiKey.isEnabled = keyEditable
        apiKeyPlain.isEnabled = keyEditable
        revealKey.isEnabled = keyEditable
        pasteKey.isEnabled = keyEditable
        saveKey.isEnabled = keyEditable && !currentKeyDraft.isEmpty
        removeKey.isEnabled = keyEditable && keySaved
        openPortal.isEnabled = editable

        providerList.setEnabled(editable)
        model.isEnabled = editable
        modelChoice.setAvailability(
            browse: editable,
            canSwitch: editable && connected() && reconciled && blocked == nil && canApply(),
            customVisible: customMode
        )
        customRow.isHidden = !customMode
        reload.isEnabled = connected() && !pending && !keyPending && discoveryRequests[displayedProvider ?? ""] == nil
        apply.isEnabled = connected() && editable && reconciled && blocked == nil && canApply() && dirty && validation == nil
        apply.toolTip = "Switch to this exact model ID for future instructions"
        availability.stringValue = !connected()
            ? "Disconnected. Your edit is preserved. Reconnect the workspace to check the saved choice."
            : !canApply() ? "Finish or stop active and queued work before switching." : ""
        availability.isHidden = availability.stringValue.isEmpty
        updateReadinessPill()
        refreshDiscoveryPresentation()
        if pending { return }
        status.stringValue = blocked ?? failure ?? (customMode ? validation : nil)
            ?? selection.map { "Current: \($0.providerLabel) · \($0.model)" }
            ?? "Refresh to read the current selection."
        status.toolTip = status.stringValue
    }

    @objc func load() {
        guard !pending, connected() else { return }
        preserveDraft = dirty
        if let displayedProvider { remembered[displayedProvider] = model.stringValue }
        let token = UUID(); loadID = token; pending = true; reconciled = false; failure = nil
        status.stringValue = "Loading current selection…"; refreshAvailability()
        request("models.list", [:]) { [weak self] result in
            guard let self, self.loadID == token else { return }
            self.pending = false
            switch result {
            case .success(let data): self.install(data, preserve: self.preserveDraft)
            case .failure(let error): self.failure = error.localizedDescription + " Your model edit is preserved. Choose Refresh to try again."
            }
            self.refreshAvailability()
            if self.focusModelAfterLoad, self.reconciled, self.window?.isKeyWindow == true {
                self.window?.makeFirstResponder(self.customMode ? self.model : self.modelChoice.search)
            }
            self.focusModelAfterLoad = false
        }
    }

    private func install(_ data: [String: Any], preserve: Bool = false) {
        guard let catalog = WorkspaceModelCatalog(data), resetRevision || selection == nil || catalog.selection.revision >= selection!.revision else {
            reconciled = false; failure = "Model settings were incomplete or outdated. Your edit is preserved. Choose Refresh to try again."; return
        }
        let draftProvider = preserve ? displayedProvider : nil
        blocked = catalog.blocked
        selection = catalog.selection; providers = catalog.providers; recentSelections = catalog.recent
        reconciled = true; resetRevision = false; failure = nil
        for item in catalog.recent where remembered[item.provider] == nil { remembered[item.provider] = item.model }
        if !preserve { remembered[catalog.selection.provider] = catalog.selection.model }
        rebuildRecentRow()
        let target = draftProvider ?? catalog.selection.provider
        providerList.update(providers: providers, activeProviderID: catalog.selection.provider, preferring: target)
        let resolvedTarget = providerList.visibleProviders.first(where: { $0.id == target })?.id
            ?? providerList.visibleProviders.first?.id
            ?? catalog.selection.provider
        displayedProvider = nil
        selectProvider(id: resolvedTarget)
        onSelection(catalog.selection)
    }

    private func rebuildRecentRow() {
        recentRow.arrangedSubviews.forEach { recentRow.removeArrangedSubview($0); $0.removeFromSuperview() }
        let quick = recentSelections.filter { $0.provider != selection?.provider || $0.model != selection?.model }.prefix(3)
        guard !quick.isEmpty else { recentRow.isHidden = true; return }
        recentRow.addArrangedSubview(JourneyStyle.label("Recent:", size: 11, secondary: true))
        for (idx, item) in quick.enumerated() {
            let btn = NSButton(title: "\(item.providerLabel) · \(item.model)", target: self, action: #selector(selectRecentChip(_:)))
            btn.bezelStyle = .inline; btn.tag = idx; btn.font = .systemFont(ofSize: 11)
            btn.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
            recentRow.addArrangedSubview(btn)
        }
        recentRow.addArrangedSubview(NSView())
        recentRow.isHidden = false
    }

    @objc private func selectRecentChip(_ sender: NSButton) {
        let quick = Array(recentSelections.filter { $0.provider != selection?.provider || $0.model != selection?.model }.prefix(3))
        guard quick.indices.contains(sender.tag), connected(), reconciled, blocked == nil, canApply() else { return }
        let chosen = quick[sender.tag]
        providerList.selectProvider(id: chosen.provider, resetFilterIfHidden: true)
        selectProvider(id: chosen.provider)
        model.stringValue = chosen.model
        if validation == nil && dirty { save() }
    }

    func selectProvider(id: String) {
        if let displayedProvider { remembered[displayedProvider] = model.stringValue }
        guard let item = providers.first(where: { $0.id == id }) else { return }
        let changedProvider = displayedProvider != item.id
        if changedProvider { clearKeyDraft() }
        displayedProvider = item.id
        keySaved = item.saved
        keyConfigured = item.configured
        providerHeading.stringValue = item.label
        detail.stringValue = item.detail; detail.toolTip = item.detail
        if let spec = ModelPickerMetadata.credentialSpec(for: item.id) {
            apiKey.placeholderString = spec.placeholder
            apiKeyPlain.placeholderString = spec.placeholder
            apiKey.setAccessibilityLabel(item.id == "opencode" ? "OpenCode API key" : spec.placeholder)
            if changedProvider || forceDiscovery { loadKeyStatus() }
        }
        if item.id == "xai-auth" && (changedProvider || forceDiscovery) {
            loadXaiAccountStatus()
        }
        model.stringValue = remembered[item.id] ?? ""
        populateModels()
        customMode = customProviders.contains(item.id) || (!model.stringValue.isEmpty && !suggestions.contains(model.stringValue))
        refreshAvailability(); discoverModels(refresh: forceDiscovery); forceDiscovery = false
    }

    private func populateModels() {
        guard let id = displayedProvider, let item = providers.first(where: { $0.id == id }) else { return }
        let draft = model.stringValue
        suggestions = []
        let current = selection?.provider == id ? [selection!.model] : []
        let defaultCandidate = item.defaultModel.map { [$0] } ?? []
        let recentForProvider = recentSelections.filter { $0.provider == id }.map(\.model)
        let liveModels = discoveries[id]?.models.map(\.id) ?? []
        let orderedCandidates = current + defaultCandidate + recentForProvider + liveModels + item.models
        for candidate in orderedCandidates where !suggestions.contains(candidate) { suggestions.append(candidate) }
        var meta = [String: (label: String, detail: String)]()
        if let models = discoveries[id]?.models {
            for m in models { meta[m.id] = (label: m.label, detail: m.detail) }
        }
        for s in suggestions {
            if meta[s] == nil, let fallback = ModelPickerMetadata.fallbackModelMetadata(for: s) {
                meta[s] = fallback
            }
        }
        modelChoice.update(
            models: suggestions,
            current: selection?.provider == id ? selection?.model : nil,
            context: id,
            metadata: meta,
            defaultModel: item.defaultModel,
            recent: Set(recentForProvider)
        )
        model.stringValue = draft
    }

    func chooseCustom() {
        guard !dismissed, !pending else { return }
        if let displayedProvider { customProviders.insert(displayedProvider) }
        if model.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           !modelChoice.currentSearchQuery.isEmpty {
            model.stringValue = modelChoice.currentSearchQuery
        }
        customMode = true; refreshAvailability(); window?.makeFirstResponder(model)
    }

    func chooseModel(_ id: String) {
        guard !dismissed, !pending, connected(), reconciled, blocked == nil, canApply(), suggestions.contains(id) else { return }
        if let displayedProvider { customProviders.remove(displayedProvider) }
        customMode = false; model.stringValue = id
        if validation != nil { customMode = true; refreshAvailability(); return }
        if !dirty { dismiss(); return }
        save()
    }

    private func refreshDiscoveryPresentation() {
        guard let id = displayedProvider else { catalogStatus.stringValue = ""; modelInformation.stringValue = ""; return }
        let discovery = discoveries[id]
        if discoveryRequests[id] != nil { catalogStatus.stringValue = "Loading models from this connection…" }
        else if let discovery { catalogStatus.stringValue = discovery.summary }
        else { catalogStatus.stringValue = supportsDiscovery() ? "Refresh to load models from this connection." : "Provider discovery requires a newer runtime. Enter an exact model ID." }
        catalogStatus.toolTip = discovery?.message ?? catalogStatus.stringValue
        if discovery?.models.contains(where: { $0.id == draftModel }) == true {
            modelInformation.stringValue = "Press Return or choose Switch Model to use this ID."
        } else {
            modelInformation.stringValue = draftModel.isEmpty
                ? "Choose a model above, or use Other model ID."
                : discovery?.state == "ready"
                    ? "This ID is not in the latest list. Choose a listed model or keep this exact custom ID."
                    : "Current, recent, or custom ID · Access is checked when you send."
        }
        modelInformation.isHidden = !customMode
        modelInformation.toolTip = modelInformation.stringValue
        if let discovery, ["stale", "empty", "unavailable"].contains(discovery.state) {
            modelInformation.stringValue = discovery.message; modelInformation.isHidden = false; modelInformation.toolTip = discovery.message
        }
    }

    @objc func refreshProviderModels() { guard !pending else { return }; forceDiscovery = true; load() }

    private func discoverModels(refresh: Bool = false) {
        guard connected(), supportsDiscovery(), let id = displayedProvider, discoveryRequests[id] == nil else { return }
        let token = UUID(); discoveryRequests[id] = token; refreshAvailability()
        request("models.discover", ["provider": id, "refresh": refresh]) { [weak self] result in
            guard let self, self.discoveryRequests[id] == token else { return }
            self.discoveryRequests[id] = nil
            if case .success(let data) = result, let discovery = WorkspaceModelDiscovery(data), discovery.provider == id {
                self.discoveries[id] = discovery
            } else {
                let previous = self.discoveries[id]
                var data: [String: Any] = [
                    "provider": id,
                    "models": previous?.models.map { ["id": $0.id, "label": $0.label, "detail": $0.detail] } ?? [],
                    "state": previous?.models.isEmpty == false ? "stale" : "unavailable",
                    "source": previous?.source ?? "Provider discovery",
                    "message": "Could not load models. Check the connection and choose Refresh. Your edit is preserved."
                ]
                if let checkedAt = previous?.checkedAt { data["checkedAt"] = checkedAt.timeIntervalSince1970 * 1000 }
                self.discoveries[id] = WorkspaceModelDiscovery(data)
            }
            guard self.displayedProvider == id else { return }
            self.populateModels(); self.refreshAvailability()
        }
    }

    private func loadKeyStatus() {
        guard supportsCredentials(), connected(), !keyPending, let id = displayedProvider, let spec = ModelPickerMetadata.credentialSpec(for: id) else { return }
        keyStatus.stringValue = "Checking saved key…"
        let token = loadID
        request("\(spec.rpcPrefix).status", [:]) { [weak self] result in
            guard let self, self.loadID == token, !self.dismissed, self.displayedProvider == id else { return }
            self.installKeyStatus(result, for: id)
        }
    }

    private func installKeyStatus(_ result: Result<[String: Any], Error>, for providerID: String) {
        let isCurrent = displayedProvider == providerID
        switch result {
        case .success(let data):
            let saved = data["saved"] as? Bool == true
            let configured = (data["configured"] as? Bool == true) || saved
            if let idx = providers.firstIndex(where: { $0.id == providerID }) {
                providers[idx].configured = configured
                providers[idx].saved = saved
            }
            providerList.updateProviderReadiness(id: providerID, configured: configured, saved: saved)
            guard isCurrent else { return }
            keySaved = saved
            keyConfigured = configured
            let maskedSuffix = (data["maskedKey"] as? String).flatMap { $0.isEmpty ? nil : " (\($0))" } ?? ""
            if providerID == "opencode" {
                keyStatus.stringValue = keySaved ? "API key saved\(maskedSuffix). Access is checked when you send."
                    : keyConfigured ? "Using OPENCODE_API_KEY or OpenCode session."
                    : "Add your OpenCode API key or access token to send instructions."
            } else if let spec = ModelPickerMetadata.credentialSpec(for: providerID) {
                keyStatus.stringValue = keySaved ? "API key saved\(maskedSuffix). Access is checked when you send."
                    : keyConfigured ? "Using \(spec.envVar) from the environment."
                    : "Add your key from \(spec.keyPortal) to send instructions."
            }
        case .failure(let error):
            guard isCurrent else { return }
            keyStatus.stringValue = error.localizedDescription
        }
        refreshAvailability()
    }

    @objc func storeKey() {
        let value = WorkspaceModelSelection.sanitizeApiKeyInput(currentKeyDraft)
        guard !value.isEmpty else { return }
        if value.contains(where: { $0.isWhitespace || $0.isNewline }) {
            keyStatus.stringValue = "API key cannot contain spaces or line breaks."
            refreshAvailability(); return
        }
        if value.utf8.count > 4096 {
            keyStatus.stringValue = "API key exceeds 4096-byte safety limit."
            refreshAvailability(); return
        }
        updateKey(value)
    }

    @objc func clearKey() { updateKey("") }

    private func updateKey(_ value: String) {
        guard supportsCredentials(), connected(), canApply(), !pending, !keyPending, !dismissed,
              let id = displayedProvider, let spec = ModelPickerMetadata.credentialSpec(for: id) else { return }
        keyPending = true; keyStatus.stringValue = value.isEmpty ? "Removing key…" : "Saving key…"; refreshAvailability()
        let token = loadID
        request("\(spec.rpcPrefix).saveKey", ["apiKey": value, "persist": true]) { [weak self] result in
            guard let self, self.loadID == token, !self.dismissed else { return }
            self.keyPending = false
            if case .success = result { self.clearKeyDraft() }
            self.installKeyStatus(result, for: id)
            if case .success = result { self.discoverModels(refresh: true) }
        }
    }

    func keyProbe(_ value: String) {
        apiKey.stringValue = value; apiKeyPlain.stringValue = value
        storeKey()
    }

    func controlTextDidChange(_ obj: Notification) {
        if let field = obj.object as? NSTextField, field === apiKey || field === apiKeyPlain {
            if field === apiKey { apiKeyPlain.stringValue = apiKey.stringValue }
            else { apiKey.stringValue = apiKeyPlain.stringValue }
            refreshAvailability(); return
        }
        if let displayedProvider { customProviders.insert(displayedProvider) }
        customMode = true; refreshAvailability()
    }

    @objc func save() {
        guard !dismissed, !pending, connected(), reconciled, blocked == nil, canApply(), dirty, validation == nil,
              let selection, let id = displayedProvider else { return }
        let unsavedKey = WorkspaceModelSelection.sanitizeApiKeyInput(currentKeyDraft)
        let pendingSpec = (!unsavedKey.isEmpty && supportsCredentials()) ? ModelPickerMetadata.credentialSpec(for: id) : nil
        pending = true; failure = nil; status.stringValue = "Saving selection…"; refreshAvailability()
        let token = loadID
        let commitSelection = { [weak self] in
            guard let self, self.loadID == token else { return }
            self.request("models.select", ["provider": id, "model": self.draftModel, "revision": selection.revision, "persist": true]) { [weak self] result in
                guard let self, self.loadID == token else { return }
                self.pending = false
                switch result {
                case .success(let data):
                    self.install(data)
                    if self.reconciled { self.customProviders.remove(id); self.customMode = false; self.dismiss() }
                case .failure(let error):
                    self.reconciled = false
                    self.failure = "\(error.localizedDescription) Your model edit is preserved. Choose Refresh to check the current selection."
                }
                self.refreshAvailability()
            }
        }
        if let spec = pendingSpec {
            request("\(spec.rpcPrefix).saveKey", ["apiKey": unsavedKey, "persist": true]) { [weak self] result in
                guard let self, self.loadID == token else { return }
                if case .success = result { self.clearKeyDraft() }
                self.installKeyStatus(result, for: id)
                commitSelection()
            }
        } else {
            commitSelection()
        }
    }

    func receive(_ data: [String: Any]) {
        guard !pending, let incoming = WorkspaceModelSelection(data), let selection, incoming.revision > selection.revision else { return }
        let preserve = dirty
        if let displayedProvider { remembered[displayedProvider] = model.stringValue }
        install(data, preserve: preserve); refreshAvailability()
    }

    func connectionChanged() {
        loadID = UUID(); pending = false; keyPending = false; clearKeyDraft(); reconciled = false; resetRevision = true
        discoveryRequests.removeAll(); discoveries.removeAll()
        if connected() { load(); return }
        refreshAvailability()
    }

    func dismiss(restoreFocus: Bool = true) {
        dismissed = true; loadID = UUID(); pending = false; keyPending = false; clearKeyDraft()
        cancelPendingXaiSignInIfNeeded()
        discoveryRequests.removeAll()
        refreshAvailability()
        let parent = window?.parent
        if let window { parent?.removeChildWindow(window); window.orderOut(nil) }
        if restoreFocus, let parent, parent.isVisible, NSApp.isActive {
            parent.makeKeyAndOrderFront(nil)
            if let previousResponder { parent.makeFirstResponder(previousResponder) }
        }
    }

    override func cancelOperation(_ sender: Any?) { dismiss() }
    func windowShouldClose(_ sender: NSWindow) -> Bool { dismiss(); return false }

    // MARK: - Probes & Diagnostics

    func editProbe(_ value: String) {
        model.stringValue = value; controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: model))
    }

    func providerProbe(_ id: String) {
        providerList.selectProvider(id: id, resetFilterIfHidden: true)
        selectProvider(id: id)
    }

    func providerFilterProbe(_ value: String) { providerList.setFilterQuery(value) }
    func providerCategoryProbe(_ category: ProviderCategoryFilter) { providerList.setCategory(category) }
    func refreshProbe() { refreshProviderModels() }
    func selectProbe(_ id: String) { modelChoice.selectProbe(id) }
    func searchProbe(_ value: String) { modelChoice.searchProbe(value) }

    var diagnostics: [String: Any] {
        [
            "credentialsVisible": !credentialsRow.isHidden,
            "keyStatus": keyStatus.stringValue,
            "keyRevealed": isKeyRevealed,
            "appleIntelligenceVisible": !appleIntelligenceRow.isHidden,
            "appleIntelligenceStatus": appleIntelligenceStatus.stringValue,
            "visible": window?.isVisible == true,
            "selectedProvider": displayedProvider ?? "",
            "providers": providerList.diagnostics,
            "draft": model.stringValue,
            "dirty": dirty,
            "connected": connected(),
            "pending": pending,
            "reconciled": reconciled,
            "applyEnabled": apply.isEnabled,
            "status": status.stringValue,
            "availability": availability.stringValue,
            "catalogStatus": catalogStatus.stringValue,
            "modelInformation": modelInformation.stringValue,
            "modelSuggestions": suggestions,
            "customVisible": !customRow.isHidden,
            "list": modelChoice.diagnostics
        ]
    }

    deinit {
        if let token = browserObserverToken { observedClient?.removeObservers(token) }
        if let obs = accountsObserver { NotificationCenter.default.removeObserver(obs) }
        if let obs = xaiAccountsObserver { NotificationCenter.default.removeObserver(obs) }
    }

    func dispose() {
        dismissed = true; loadID = UUID(); pending = false; keyPending = false; clearKeyDraft()
        cancelPendingXaiSignInIfNeeded()
        discoveryRequests.removeAll()
        providerList.dispose()
        modelChoice.dispose()
        if let token = browserObserverToken {
            observedClient?.removeObservers(token)
            browserObserverToken = nil
        }
        observedClient = nil
        if let obs = accountsObserver {
            NotificationCenter.default.removeObserver(obs)
            accountsObserver = nil
        }
        if let obs = xaiAccountsObserver {
            NotificationCenter.default.removeObserver(obs)
            xaiAccountsObserver = nil
        }
        if let window {
            window.parent?.removeChildWindow(window)
            window.orderOut(nil)
        }
    }
}
