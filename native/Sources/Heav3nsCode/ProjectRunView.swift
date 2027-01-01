// [LAYER: UI]
import AppKit
import WebKit

final class NativeAppPreviewView: NSStackView, WKNavigationDelegate {
    private var fitWork: DispatchWorkItem?
    private var retryWork: DispatchWorkItem?
    private var retryAttempt = 0
    private static let maxStartupRetries = 12
    private(set) var isWaitingForServer = false

    func dispose() {
        fitWork?.cancel(); fitWork = nil
        retryWork?.cancel(); retryWork = nil
        retryAttempt = 0
        isWaitingForServer = false
        spinner.stopAnimation(nil)
        spinner.isHidden = true
        webView.stopLoading()
        webView.navigationDelegate = nil
        onOpenExternal = nil
        onStop = nil
        onClose = nil
        currentURL = nil
        urlLabel.stringValue = ""
        urlLabel.toolTip = ""
        statusBanner.stringValue = ""
        statusBanner.isHidden = true
    }

    let webView: WKWebView
    private let spinner: NSProgressIndicator = {
        let p = NSProgressIndicator()
        p.style = .spinning
        p.controlSize = .small
        p.isDisplayedWhenStopped = false
        p.isHidden = true
        return p
    }()
    private let urlLabel = JourneyStyle.label("", size: 11, secondary: true)
    private let statusBanner = JourneyStyle.label("", size: 11, secondary: true)
    private lazy var reloadButton = JourneyButton("Reload", symbol: "arrow.clockwise") { [weak self] in self?.reload() }
    private lazy var stopButton: JourneyButton = {
        let b = JourneyButton("Stop App", symbol: "stop.fill") { [weak self] in self?.onStop?() }
        b.toolTip = "Stop the running app and close preview"
        b.setAccessibilityLabel("Stop running app")
        b.isHidden = true
        return b
    }()
    private lazy var breakoutButton = JourneyButton("Open in Browser", symbol: "arrow.up.right.square") { [weak self] in self?.openExternal() }
    private lazy var closeButton: JourneyButton = {
        let b = JourneyButton("", symbol: "xmark") { [weak self] in self?.onClose?() }
        b.toolTip = "Close preview and return to chat (Esc)"
        b.setAccessibilityLabel("Close in-app preview")
        b.isHidden = true
        return b
    }()
    var onOpenExternal: ((URL) -> Void)?
    var onStop: (() -> Void)? {
        didSet { stopButton.isHidden = onStop == nil }
    }
    var onClose: (() -> Void)? {
        didSet { closeButton.isHidden = onClose == nil }
    }
    private(set) var currentURL: URL?

    override init(frame frameRect: NSRect) {
        let config = WKWebViewConfiguration()
        self.webView = WKWebView(frame: .zero, configuration: config)
        super.init(frame: frameRect)
        orientation = .vertical; alignment = .leading; spacing = 6; translatesAutoresizingMaskIntoConstraints = false

        urlLabel.isSelectable = true; urlLabel.maximumNumberOfLines = 1; urlLabel.lineBreakMode = .byTruncatingMiddle
        urlLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        statusBanner.maximumNumberOfLines = 2; statusBanner.lineBreakMode = .byTruncatingTail
        statusBanner.isHidden = true

        let bar = JourneyStyle.stack([reloadButton, spinner, urlLabel, NSView(), stopButton, breakoutButton, closeButton], vertical: false, spacing: 6)
        bar.alignment = .centerY

        webView.navigationDelegate = self
        webView.translatesAutoresizingMaskIntoConstraints = false
        webView.setContentHuggingPriority(.init(1), for: .vertical)
        webView.setContentCompressionResistancePriority(.init(1), for: .vertical)
        let minHeight = webView.heightAnchor.constraint(greaterThanOrEqualToConstant: 240)
        minHeight.priority = .defaultHigh
        minHeight.isActive = true

        addArrangedSubview(bar)
        addArrangedSubview(statusBanner)
        addArrangedSubview(webView)
        bar.widthAnchor.constraint(equalTo: widthAnchor).isActive = true
        statusBanner.widthAnchor.constraint(equalTo: widthAnchor).isActive = true
        webView.widthAnchor.constraint(equalTo: widthAnchor).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    func load(url: URL, ready: Bool = true) {
        retryWork?.cancel(); retryWork = nil
        currentURL = url
        urlLabel.stringValue = url.absoluteString
        urlLabel.toolTip = url.absoluteString
        if !ready {
            isWaitingForServer = true
            retryAttempt = 0
            setLoadingBanner("Waiting for server at \(url.absoluteString)…", spinning: true)
            let fallback = DispatchWorkItem { [weak self] in
                guard let self, self.currentURL == url, self.isWaitingForServer else { return }
                self.beginNavigation(url: url)
            }
            retryWork = fallback
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.75, execute: fallback)
            return
        }
        isWaitingForServer = false
        retryAttempt = 0
        beginNavigation(url: url)
    }

    private func beginNavigation(url: URL) {
        setLoadingBanner("Connecting to \(url.absoluteString)…", spinning: true)
        let req = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        webView.load(req)
    }

    private func setLoadingBanner(_ text: String?, spinning: Bool) {
        if let text, !text.isEmpty {
            statusBanner.stringValue = text
            statusBanner.isHidden = false
        } else {
            statusBanner.stringValue = ""
            statusBanner.isHidden = true
        }
        spinner.isHidden = !spinning
        if spinning { spinner.startAnimation(nil) } else { spinner.stopAnimation(nil) }
    }

    func reload() {
        retryWork?.cancel(); retryWork = nil
        retryAttempt = 0
        isWaitingForServer = false
        if let currentURL { beginNavigation(url: currentURL) }
        else { webView.reload() }
    }

    func clear() {
        retryWork?.cancel(); retryWork = nil
        retryAttempt = 0
        isWaitingForServer = false
        currentURL = nil
        urlLabel.stringValue = ""
        urlLabel.toolTip = ""
        setLoadingBanner(nil, spinning: false)
        webView.stopLoading()
        webView.loadHTMLString("<html><body></body></html>", baseURL: nil)
    }

    private func openExternal() {
        guard let currentURL else { return }
        onOpenExternal?(currentURL)
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        guard currentURL != nil, !isHidden else { return }
        fitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.fitPageToViewport() }
        fitWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.08, execute: work)
    }

    private func fitPageToViewport() {
        guard currentURL != nil, !isHidden, webView.bounds.width > 40, webView.bounds.height > 40 else { return }
        webView.pageZoom = 1.0
        let js = """
        (() => {
          const de = document.documentElement, b = document.body;
          const cw = Math.max(de ? de.scrollWidth : 0, b ? b.scrollWidth : 0);
          const ch = Math.max(de ? de.scrollHeight : 0, b ? b.scrollHeight : 0);
          return [cw, ch, window.innerWidth || 0, window.innerHeight || 0];
        })()
        """
        webView.evaluateJavaScript(js) { [weak self] value, _ in
            guard let self, self.currentURL != nil, let arr = value as? [NSNumber], arr.count == 4 else { return }
            let cw = arr[0].doubleValue, ch = arr[1].doubleValue
            let vw = arr[2].doubleValue, vh = arr[3].doubleValue
            guard cw > 0, ch > 0, vw > 0, vh > 0 else { return }
            if cw > vw || ch > vh {
                let scale = max(0.35, min(1.0, min(vw / cw, vh / ch) * 0.98))
                self.webView.pageZoom = scale
            } else {
                self.webView.pageZoom = 1.0
            }
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        retryWork?.cancel(); retryWork = nil
        retryAttempt = 0
        isWaitingForServer = false
        setLoadingBanner(nil, spinning: false)
        if let url = webView.url, url.scheme == "http" || url.scheme == "https" {
            urlLabel.stringValue = url.absoluteString
            urlLabel.toolTip = url.absoluteString
        }
        fitPageToViewport()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        handleNavigationFailure(error)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        handleNavigationFailure(error)
    }

    private func handleNavigationFailure(_ error: Error) {
        let nsError = error as NSError
        if nsError.domain == NSURLErrorDomain && nsError.code == NSURLErrorCancelled { return }
        guard let targetURL = currentURL else { return }
        let transientCodes: Set<Int> = [
            NSURLErrorCannotConnectToHost,
            NSURLErrorNetworkConnectionLost,
            NSURLErrorTimedOut,
            NSURLErrorCannotFindHost,
            NSURLErrorNotConnectedToInternet
        ]
        if nsError.domain == NSURLErrorDomain, transientCodes.contains(nsError.code), retryAttempt < Self.maxStartupRetries {
            retryAttempt += 1
            let delay = min(1.0, 0.3 + Double(retryAttempt) * 0.12)
            setLoadingBanner("Waiting for \(targetURL.absoluteString)… (retrying \(retryAttempt)/\(Self.maxStartupRetries))", spinning: true)
            retryWork?.cancel()
            let work = DispatchWorkItem { [weak self] in
                guard let self, self.currentURL == targetURL, !self.isHidden else { return }
                let req = URLRequest(url: targetURL, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
                self.webView.load(req)
            }
            retryWork = work
            DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
        } else {
            isWaitingForServer = false
            setLoadingBanner("Preview couldn’t connect to \(targetURL.absoluteString). Choose Reload once the server is listening.", spinning: false)
        }
    }
}

// Run remains a supporting tool beside the conversation. Native controls retain the
// established AppKit typography, spacing, keyboard focus and appearance behavior.
// The selected command describes the next run; a live process always shows its
// actual command. Unsaved configuration survives discovery and connection changes.
// Pending actions are explicit, and uncertain status cannot launch a duplicate app
// or open a stale preview. Motion is limited to native control feedback.
final class ProjectRunView: NSStackView, NSTextFieldDelegate {
    typealias Request = (String, [String: Any], @escaping (Result<[String: Any], Error>) -> Void) -> Void
    private var requestOverride: Request?
    private var readyOverride: (() -> Bool)?
    private var previewOpener: (URL) -> Bool = { NSWorkspace.shared.open($0) }
    private var connected: Bool { readyOverride?() ?? (client?.isReady == true && client?.capabilities.contains("project-run-v1") == true) }
    private var statusKnown = false, discoveryKnown = false, draftChanged = false
    private var notice: String?
    private var copyPreview: (String) -> Bool = { value in
        NSPasteboard.general.clearContents(); return NSPasteboard.general.setString(value, forType: .string)
    }
    private var statusFailure: String?
    private var pendingAction: String?
    private var projectRevision = -1
    override var isFlipped: Bool { true }
    private weak var client: RuntimeClient?
    private let targets = NSPopUpButton()
    private let command = JourneyStyle.label("Choose a command to run this project.", size: 12)
    private let status = JourneyStyle.label("No app is running.", size: 12, secondary: true)
    private let runButton = NSButton(title: "Run", target: nil, action: nil)
    private let stopButton = NSButton(title: "Stop App", target: nil, action: nil)
    private let previewButton = NSButton(title: "Open in Browser", target: nil, action: nil)
    private let copyButton = NSButton(title: "Copy Link", target: nil, action: nil)
    private let inAppPreview = NativeAppPreviewView()
    private lazy var inAppPreviewButton = JourneyButton("In-App Preview", symbol: "macwindow") { [weak self] in self?.toggleInAppPreview() }
    private var inAppPreviewEnabled = false
    private var autoOpenCenterLaunch: String?
    var onInAppPreviewChanged: ((URL?) -> Void)?
    var isInAppPreviewVisible: Bool { inAppPreviewEnabled && ((!inAppPreview.isHidden && inAppPreview.currentURL != nil) || onInAppPreviewChanged != nil) }
    var isPreviewReady: Bool { (current["previewReady"] as? Bool) ?? true }
    private let previewAddress = JourneyStyle.label("", size: 11, secondary: true)
    private lazy var retryFreePortButton = JourneyButton("Retry on Free Port", symbol: "arrow.triangle.2.circlepath") { [weak self] in self?.retryOnFreePort() }
    private lazy var reclaimPortButton = JourneyButton("Free Port & Retry", symbol: "bolt.slash") { [weak self] in self?.reclaimPortAndRetry() }
    private lazy var repairButton = JourneyButton("Fix with LUMI", symbol: "wrench.and.screwdriver") { [weak self] in self?.repair() }
    private lazy var clearOutputButton = JourneyButton("Clear Output", symbol: "trash") { [weak self] in self?.clearOutput() }
    private let details = NSStackView()
    private lazy var detailsButton = JourneyButton("Show Details", symbol: "chevron.right") { [weak self] in self?.toggleDetails() }
    private let outputStatus = JourneyStyle.label("", size: 11, secondary: true)
    private lazy var automaticRepair = NSButton(checkboxWithTitle: "Repair automatically", target: self, action: #selector(toggleAutomaticRepair))
    private var automaticSupported = false
    private var repairSupported = false, repairEnabled = false, repairNavigationEnabled = false
    private var repairHint = "", repairConversation: String?
    var onRepair: ((String) -> Void)?
    var onShowRepair: ((String) -> Void)?
    private let console = NSTextView()
    private let configuration = NSStackView()
    private lazy var configureButton = JourneyButton("Configure…", symbol: "slider.horizontal.3") { [weak self] in
        guard let self else { return }
        if self.details.isHidden { self.toggleDetails(); self.configuration.isHidden = false }
        else { self.configuration.isHidden.toggle() }
    }
    private let draftNote = JourneyStyle.label("Changes are saved only when you choose Save Command.", size: 11, secondary: true)
    private lazy var discardButton = JourneyButton("Discard Edits") { [weak self] in self?.discardDraft() }
    private lazy var saveButton = JourneyButton("Save Command") { [weak self] in self?.save() }
    private let commandInput = NSTextField(), directoryInput = NSTextField(string: "."), previewInput = NSTextField()
    private var options = [[String: Any]](), current = [String: Any](), generation = 0
    private var busy = false, polling = false, visible = false
    private var failure: String?
    private var timer: Timer?
    var running: Bool { ["running", "stopping"].contains(current["state"] as? String ?? "") }
    var onState: (() -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        orientation = .vertical; alignment = .leading; spacing = 9; translatesAutoresizingMaskIntoConstraints = false
        targets.target = self; targets.action = #selector(selectTarget); targets.setAccessibilityLabel("App to run")
        command.isSelectable = true; command.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        command.maximumNumberOfLines = 3; command.lineBreakMode = .byTruncatingMiddle
        for (button, action) in [(runButton, #selector(run)), (stopButton, #selector(stop)), (previewButton, #selector(openPreview)), (copyButton, #selector(copyLink))] { button.target = self; button.action = action; button.bezelStyle = .rounded }
        previewAddress.isSelectable = true; previewAddress.maximumNumberOfLines = 1; previewAddress.lineBreakMode = .byTruncatingMiddle
        previewAddress.setAccessibilityLabel("Running app address")
        inAppPreview.isHidden = true
        inAppPreview.onOpenExternal = { [weak self] url in self?.openBrowser(url) }
        retryFreePortButton.bezelColor = .controlAccentColor
        retryFreePortButton.isHidden = true
        reclaimPortButton.isHidden = true
        let recoveryControls = JourneyStyle.stack([retryFreePortButton, reclaimPortButton, repairButton, NSView()], vertical: false, spacing: 8)
        let browserControls = JourneyStyle.stack([previewButton, inAppPreviewButton, copyButton], vertical: false, spacing: 8)
        runButton.image = NSImage(systemSymbolName: "play.fill", accessibilityDescription: nil); runButton.imagePosition = .imageLeading
        runButton.bezelColor = .controlAccentColor
        stopButton.image = NSImage(systemSymbolName: "stop.fill", accessibilityDescription: nil); stopButton.imagePosition = .imageLeading
        let refresh = JourneyButton("Refresh", symbol: "arrow.clockwise") { [weak self] in self?.load() }
        refresh.toolTip = "Look for runnable apps and refresh their status."
        configureButton.toolTip = "Set or edit the run command for this project"
        configureButton.setAccessibilityLabel("Set Run Command")
        detailsButton.alignment = .left
        detailsButton.bezelStyle = .inline
        let controls = JourneyStyle.stack([runButton, stopButton, configureButton, NSView()], vertical: false, spacing: 8)
        let selection = JourneyStyle.stack([targets, refresh], vertical: false, spacing: 8); selection.distribution = .fill
        targets.setContentHuggingPriority(.defaultLow, for: .horizontal)
        targets.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        targets.cell?.lineBreakMode = .byTruncatingMiddle
        refresh.setContentCompressionResistancePriority(.required, for: .horizontal)
        commandInput.placeholderString = "npm run dev"; commandInput.setAccessibilityLabel("Run command")
        directoryInput.placeholderString = "."; directoryInput.setAccessibilityLabel("Directory relative to workspace")
        previewInput.placeholderString = "http://localhost:3000 (optional)"; previewInput.setAccessibilityLabel("Local preview URL")
        configuration.orientation = .vertical; configuration.alignment = .leading; configuration.spacing = 6; configuration.isHidden = true
        for (input, identifier) in [(commandInput, "run.command"), (directoryInput, "run.directory"), (previewInput, "run.preview")] { input.delegate = self; input.identifier = NSUserInterfaceItemIdentifier(identifier) }
        for view in [JourneyStyle.label("Command", size: 11), commandInput, JourneyStyle.label("Project folder", size: 11), directoryInput, JourneyStyle.label("Preview URL", size: 11), previewInput, draftNote, JourneyStyle.stack([saveButton, discardButton, NSView()], vertical: false, spacing: 8)] { configuration.addArrangedSubview(view); view.widthAnchor.constraint(equalTo: configuration.widthAnchor).isActive = true }
        let noteRow = JourneyStyle.stack([JourneyStyle.label("Your app runs on this Mac. Closing this workspace stops it.", size: 11, secondary: true), NSView(), clearOutputButton], vertical: false, spacing: 8)
        noteRow.alignment = .centerY
        console.isEditable = false; console.isSelectable = true; console.isRichText = false; console.font = .monospacedSystemFont(ofSize: 11, weight: .regular); console.textContainerInset = NSSize(width: 8, height: 8); console.isVerticallyResizable = true; console.autoresizingMask = [.width]
        console.setAccessibilityLabel("Project console output")
        let scroll = NSScrollView(); scroll.documentView = console; scroll.hasVerticalScroller = true; scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 60).isActive = true; scroll.setContentHuggingPriority(.init(1), for: .vertical)
        details.orientation = .vertical; details.alignment = .leading; details.spacing = 9; details.isHidden = true
        for view in [command, configuration, noteRow, scroll] { details.addArrangedSubview(view); view.widthAnchor.constraint(equalTo: details.widthAnchor).isActive = true }
        let spacer = NSView(); spacer.setContentHuggingPriority(.init(1), for: .vertical)
        for view in [selection, controls, status, outputStatus, recoveryControls, browserControls, previewAddress, inAppPreview, automaticRepair, detailsButton, details, spacer] { addArrangedSubview(view); view.widthAnchor.constraint(equalTo: widthAnchor).isActive = true }
        automaticRepair.toolTip = "MEOWACC repairs unexpected app stops, runs project checks, and relaunches the app. Stop ends the current recovery cycle."
        detailsButton.setAccessibilityLabel("Show app details")
        updateControls()
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }
    convenience init(request: @escaping Request, ready: @escaping () -> Bool, openPreview: ((URL) -> Bool)? = nil, copyPreview: ((String) -> Bool)? = nil) {
        self.init(frame: .zero); requestOverride = request; readyOverride = ready
        if let openPreview { previewOpener = openPreview }
        if let copyPreview { self.copyPreview = copyPreview }
    }
    private func request(_ method: String, params: [String: Any] = [:], completion: @escaping (Result<[String: Any], Error>) -> Void) {
        if let requestOverride { requestOverride(method, params, completion) }
        else { client?.request(method, params: params, completion: completion) }
    }
    func setRepairAvailability(supported: Bool, enabled: Bool, canOpen: Bool, conversation: String?, hint: String, automaticSupported: Bool = false) {
        repairSupported = supported; repairEnabled = enabled; repairNavigationEnabled = canOpen
        self.automaticSupported = automaticSupported
        repairConversation = conversation; repairHint = hint; updateControls()
    }
    private var healing: [String: Any] { current["healing"] as? [String: Any] ?? [:] }
    private var failureDetail: [String: Any]? { current["failure"] as? [String: Any] }
    private var healingActive: Bool { ["waiting", "repairing", "restarting"].contains(healing["phase"] as? String ?? "") }
    @objc private func toggleAutomaticRepair() {
        guard automaticSupported, connected, statusKnown, !busy else { return }
        perform("project.healing", params: ["enabled": automaticRepair.state == .on])
    }
    func stopFromPreview() {
        closeInAppPreview()
        stop()
    }
    func receiveProjectState(_ data: [String: Any]) {
        guard connected else { return }
        render(data)
    }
    private var recordedRepair: [String: Any]? {
        guard let repairConversation, current["conversation"] as? String == repairConversation else { return nil }
        return current["repair"] as? [String: Any]
    }
    private var repairInProgress: Bool {
        guard let state = recordedRepair?["state"] as? String else { return false }
        return !["completed", "failed", "cancelled", "interrupted", "timed_out"].contains(state)
    }
    private func repair() {
        guard !repairButton.isHidden, repairButton.isEnabled, connected, statusKnown, !busy else { return }
        if let run = recordedRepair?["run"] as? String { onShowRepair?(run) }
        else if current["state"] as? String == "failed", let launch = current["launch"] as? String, UUID(uuidString: launch) != nil { onRepair?(launch) }
    }
    private func retryOnFreePort() {
        guard connected, statusKnown, !busy, !running, let target = current["target"] as? [String: Any] ?? selectedTarget, let id = target["id"] as? String else { return }
        var params: [String: Any] = ["id": id, "autoReassignPort": true]
        if let suggested = failureDetail?["suggestedPort"] as? Int, suggested >= 1024 { params["port"] = suggested }
        perform("project.start", params: params, openWhenReady: target["kind"] as? String == "static" && onInAppPreviewChanged == nil, openCenterPreview: onInAppPreviewChanged != nil)
    }
    private func reclaimPortAndRetry() {
        guard connected, statusKnown, !busy, !running, let target = current["target"] as? [String: Any] ?? selectedTarget, let id = target["id"] as? String else { return }
        let params: [String: Any] = ["id": id, "reclaimPort": true]
        perform("project.start", params: params, openWhenReady: target["kind"] as? String == "static" && onInAppPreviewChanged == nil, openCenterPreview: onInAppPreviewChanged != nil)
    }
    private func clearOutput() {
        guard connected, statusKnown, !busy else { return }
        perform("project.clearOutput")
    }
    private func toggleDetails() {
        details.isHidden.toggle()
        detailsButton.title = details.isHidden ? "Show Details" : "Hide Details"
        detailsButton.image = NSImage(systemSymbolName: details.isHidden ? "chevron.right" : "chevron.down", accessibilityDescription: nil)
        detailsButton.setAccessibilityLabel(details.isHidden ? "Show app details" : "Hide app details")
    }
    func connect(_ client: RuntimeClient) {
        self.client = client; generation += 1; busy = false; polling = false; failure = nil
        pendingAction = nil; statusKnown = false; discoveryKnown = false; statusFailure = nil; notice = nil; projectRevision = -1
        autoOpenCenterLaunch = nil; current = [:]
        if visible { load() }
        updateTimer(); updateControls()
    }
    private func updateTimer() {
        timer?.invalidate(); timer = nil
        if visible || running || healingActive { timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in self?.poll() } }
    }
    func setVisible(_ value: Bool) {
        guard visible != value else { return }; visible = value
        if value { load() } else if running { poll() }
        updateTimer()
    }
    func dispose() {
        timer?.invalidate(); timer = nil
        visible = false; generation += 1
        current = [:]; client = nil; autoOpenCenterLaunch = nil
        inAppPreview.dispose()
        onState = nil; onRepair = nil; onShowRepair = nil; onInAppPreviewChanged = nil
    }
    private func load(select requestedID: String? = nil, notice: String? = nil) {
        guard connected, !busy else { return }
        let selected = requestedID ?? (options.indices.contains(targets.indexOfSelectedItem) ? options[targets.indexOfSelectedItem]["id"] as? String : nil)
        busy = true; discoveryKnown = false; failure = nil; self.notice = notice; updateControls(); let ticket = generation
        request("project.discover") { [weak self] result in
            guard let self, ticket == self.generation else { return }; self.busy = false
            switch result {
            case .failure(let error): self.failure = error.localizedDescription; self.status.stringValue = error.localizedDescription
            case .success(let data):
                self.discoveryKnown = true
                self.options = data["targets"] as? [[String: Any]] ?? []; self.targets.removeAllItems()
                self.targets.addItems(withTitles: self.options.map { $0["title"] as? String ?? "Run command" })
                if let index = self.options.firstIndex(where: { $0["id"] as? String == selected }) { self.targets.selectItem(at: index) }
                if self.options.isEmpty { self.status.stringValue = data["message"] as? String ?? "Set a run command for this project." }
                self.selectTarget()
            }
            self.updateControls(); self.poll()
        }
    }
    @objc private func selectTarget() {
        updateCommand()
        if !draftChanged { resetDraft() }
        updateControls()
    }
    private var selectedTarget: [String: Any]? { options.indices.contains(targets.indexOfSelectedItem) ? options[targets.indexOfSelectedItem] : nil }
    private var staticPreview: Bool { (running ? current["target"] as? [String: Any] ?? selectedTarget : selectedTarget)?["kind"] as? String == "static" }
    private func updateCommand() {
        let item = running ? (current["target"] as? [String: Any] ?? selectedTarget) : selectedTarget
        if let item {
            command.stringValue = item["kind"] as? String == "static"
                ? "Built-in web preview · index.html\nIn \(item["cwd"] as? String ?? ".")"
                : "\(item["command"] as? String ?? "")\nIn \(item["cwd"] as? String ?? ".")"
        } else { command.stringValue = "No run command found. Use Set Run Command to add one." }
        command.toolTip = command.stringValue
    }
    private func resetDraft() {
        commandInput.stringValue = selectedTarget?["command"] as? String ?? ""
        directoryInput.stringValue = selectedTarget?["cwd"] as? String ?? "."
        previewInput.stringValue = selectedTarget?["preview"] as? String ?? ""
    }
    private func discardDraft() { draftChanged = false; resetDraft(); updateControls() }
    func controlTextDidChange(_ notification: Notification) { draftChanged = true; updateControls() }
    @objc private func run() {
        guard connected, statusKnown, discoveryKnown, !busy, !running, !repairInProgress, !healingActive, options.indices.contains(targets.indexOfSelectedItem) else { return }
        let target = options[targets.indexOfSelectedItem]
        let isStatic = target["kind"] as? String == "static"
        let hasCenter = onInAppPreviewChanged != nil
        let hasPreview = Self.previewURL(target["preview"] as? String) != nil
        perform("project.start", params: ["id": target["id"] ?? "", "revision": target["revision"] ?? ""], openWhenReady: isStatic && !hasCenter, openCenterPreview: hasCenter && (isStatic || hasPreview))
    }
    @objc private func stop() { guard connected, !busy, running || healingActive, current["state"] as? String != "stopping" else { return }; perform("project.stop") }
    private func perform(_ method: String, params: [String: Any] = [:], openWhenReady: Bool = false, openCenterPreview: Bool = false) {
        guard connected else { return }; generation += 1; polling = false; busy = true; failure = nil; notice = nil; pendingAction = method; updateControls(); let ticket = generation
        request(method, params: params) { [weak self] result in
            guard let self, ticket == self.generation else { return }; self.busy = false; self.pendingAction = nil
            if case .success(let data) = result {
                if method == "project.start", data["state"] as? String == "running" {
                    let launch = data["launch"] as? String
                    if openCenterPreview && Self.previewURL(data["preview"] as? String) != nil {
                        self.inAppPreviewEnabled = true
                        self.autoOpenCenterLaunch = nil
                    } else if self.onInAppPreviewChanged != nil {
                        self.autoOpenCenterLaunch = launch
                    }
                }
                self.render(data)
                if openWhenReady, let launch = data["launch"] as? String, launch == self.current["launch"] as? String,
                   data["state"] as? String == "running", self.current["state"] as? String == "running",
                   let url = Self.previewURL(self.current["preview"] as? String) { self.openBrowser(url) }
            } else if case .failure(let error) = result {
                self.statusKnown = false
                if method == "project.start", error.localizedDescription.hasPrefix("PROJECT_CHANGED:") {
                    self.load(notice: "App setup changed. Review the updated selection, then start it again.")
                } else { self.failure = error.localizedDescription; self.poll() }
            }
            self.updateControls()
        }
    }
    private func save() {
        guard connected, statusKnown, !busy, !running, !repairInProgress, !healingActive else { return }
        guard !commandInput.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        var params: [String: Any] = ["command": commandInput.stringValue, "cwd": directoryInput.stringValue]
        if !previewInput.stringValue.isEmpty { params["preview"] = previewInput.stringValue }
        busy = true; failure = nil; updateControls(); let ticket = generation
        request("project.configure", params: params) { [weak self] result in
            guard let self, ticket == self.generation else { return }; self.busy = false
            if case .failure(let error) = result { self.failure = error.localizedDescription; self.status.stringValue = error.localizedDescription } else { self.draftChanged = false; self.configuration.isHidden = true; self.load(select: "custom") }
            self.updateControls()
        }
    }
    private func poll() {
        guard !polling, !busy, visible || running || healingActive, connected else { updateControls(); return }
        polling = true; let ticket = generation
        request("project.status") { [weak self] result in
            guard let self, ticket == self.generation else { return }; self.polling = false
            switch result {
            case .success(let data): self.render(data)
            case .failure: self.statusKnown = false; self.statusFailure = "App status unavailable. Retrying… You can also choose Refresh."; self.updateControls()
            }
        }
    }
    private func render(_ data: [String: Any]) {
        if let revision = data["revision"] as? Int {
            guard revision >= projectRevision else { return }; projectRevision = revision
        }
        current = data; statusKnown = true; statusFailure = nil
        if let pendingLaunch = autoOpenCenterLaunch, data["state"] as? String == "running",
           data["launch"] as? String == pendingLaunch, Self.previewURL(data["preview"] as? String) != nil {
            inAppPreviewEnabled = true
            autoOpenCenterLaunch = nil
        } else if !running {
            autoOpenCenterLaunch = nil
        }
        if running, let target = data["target"] as? [String: Any], let id = target["id"] as? String {
            if let index = options.firstIndex(where: { $0["id"] as? String == id }) { targets.selectItem(at: index) }
            else { options.append(target); targets.addItem(withTitle: target["title"] as? String ?? "Running command"); targets.selectItem(at: options.count - 1) }
            if !draftChanged { resetDraft() }
        }
        updateCommand(); updateTimer()
        let output = data["output"] as? String ?? ""
        if console.string != output {
            let follow = (console.enclosingScrollView?.documentVisibleRect.maxY ?? 0) >= console.bounds.height - 35
            console.string = output; if follow { console.scrollToEndOfDocument(nil) }
        }
        updateControls(); onState?()
    }
    private func updateControls() {
        let enabled = connected
        let editable = enabled && statusKnown && !busy && !running && !repairInProgress && !healingActive
        runButton.isEnabled = editable && discoveryKnown && !options.isEmpty
        runButton.title = pendingAction == "project.start" ? "Starting…" : staticPreview ? "Preview App" : "Run"
        stopButton.title = pendingAction == "project.stop" || current["state"] as? String == "stopping" ? "Stopping…" : healingActive && !running ? "Stop Repair" : staticPreview ? "Stop Preview" : "Stop App"
        stopButton.isEnabled = enabled && !busy && (running || healingActive) && current["state"] as? String != "stopping"
        targets.isEnabled = editable
        configureButton.isEnabled = editable
        configureButton.toolTip = running ? "Stop the app before changing its run command." : "Set a command for this workspace."
        saveButton.isEnabled = editable && !commandInput.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        discardButton.isEnabled = editable && draftChanged
        clearOutputButton.isEnabled = enabled && statusKnown && !busy && !console.string.isEmpty
        draftNote.stringValue = draftChanged ? "Unsaved edits · Save Command to use them." : "Changes are saved only when you choose Save Command."
        for input in [commandInput, directoryInput, previewInput] { input.isEnabled = editable }
        previewButton.isEnabled = enabled && statusKnown && !busy && current["state"] as? String == "running" && Self.previewURL(current["preview"] as? String) != nil
        copyButton.isEnabled = previewButton.isEnabled
        inAppPreviewButton.isEnabled = previewButton.isEnabled
        inAppPreviewButton.isHidden = !previewButton.isEnabled
        updateInAppPreview()
        let previewStr = current["preview"] as? String ?? ""
        if previewButton.isEnabled {
            let readyTag = (current["previewReady"] as? Bool) == false ? " · Starting…" : ""
            previewAddress.stringValue = "\(previewStr)\(readyTag)"
        } else {
            previewAddress.stringValue = ""
        }
        previewAddress.toolTip = previewStr
        previewAddress.isHidden = previewAddress.stringValue.isEmpty
        let state = current["state"] as? String ?? "idle"
        let isPortConflict = state == "failed" && (failureDetail?["kind"] as? String == "port_in_use")
        retryFreePortButton.isHidden = !isPortConflict || (failureDetail?["canRetryFreePort"] as? Bool == false)
        retryFreePortButton.isEnabled = editable
        reclaimPortButton.isHidden = !isPortConflict || (failureDetail?["canReclaimPort"] as? Bool != true)
        reclaimPortButton.isEnabled = editable
        if let port = failureDetail?["port"] as? Int {
            reclaimPortButton.title = "Free Port \(port) & Retry"
            reclaimPortButton.toolTip = "Stop the process holding port \(port) and restart this target."
        } else {
            reclaimPortButton.title = "Free Port & Retry"
        }
        automaticRepair.isHidden = !automaticSupported || staticPreview
        automaticRepair.isEnabled = enabled && statusKnown && !busy
        automaticRepair.state = healing["enabled"] as? Bool == true ? .on : .off
        repairButton.isHidden = !repairSupported || (state != "failed" && recordedRepair == nil) || (healingActive && recordedRepair == nil) || (current["launch"] as? String).flatMap(UUID.init(uuidString:)) == nil
        repairButton.title = recordedRepair == nil ? "Fix with MEOWACC" : "View Repair"
        repairButton.isEnabled = enabled && statusKnown && !busy && (recordedRepair == nil ? repairEnabled : repairNavigationEnabled)
        repairButton.toolTip = recordedRepair == nil ? repairHint : "Open the saved repair in Walkthrough."
        let summary = buildStatusSummary(state: state)
        outputStatus.stringValue = [
            (current["exitCode"] as? Int).map { $0 == 137 ? "Exit 137 · SIGKILL" : "Exit \($0)" },
            (current["reassignedFromPort"] as? Int).flatMap { oldP in (current["port"] as? Int).map { "Port \($0) (reassigned from \(oldP))" } },
            current["outputLimited"] as? Bool == true ? "Showing recent output" : nil
        ].compactMap { $0 }.joined(separator: " · ")
        outputStatus.isHidden = outputStatus.stringValue.isEmpty
        status.stringValue = !enabled ? "Connect to MEOWACC to check app status." :
            pendingAction == "project.start" ? "Starting app…" :
            pendingAction == "project.stop" ? "Stopping app…" :
            pendingAction == "project.healing" ? "Updating automatic repair…" :
            statusFailure ?? ((!statusKnown ? "Checking app status…" : summary) + (notice.map { "\n\($0)" } ?? "") + (failure.map { "\n\($0)" } ?? ""))
    }
    private func buildStatusSummary(state: String) -> String {
        switch healing["phase"] as? String {
        case "waiting": return "MEOWACC will repair the app automatically after current work finishes."
        case "repairing": return "MEOWACC is repairing and checking the app."
        case "restarting": return "Project checks passed. MEOWACC is restarting the app…"
        case "attention":
            switch healing["reason"] as? String {
            case "attempt_limit": return "Automatic repair paused after repeated failures. Your changes are saved."
            case "workspace_changed": return "The project changed after checks. Automatic relaunch is paused."
            case "command_changed": return "The run command changed during repair. Refresh Details before running again."
            default: return "MEOWACC saved the repair but couldn’t finish recovery. Open the recorded work to continue."
            }
        case "paused" where healing["reason"] as? String == "time_limit":
            return "Automatic repair reached its time limit. Your changes are saved."
        default: break
        }
        switch state {
        case "idle":
            return options.isEmpty ? "No runnable app found. Ask MEOWACC to prepare it, then choose Refresh." : staticPreview ? "Ready to preview in your browser. No setup needed." : "Ready to run"
        case "failed":
            if repairInProgress { return "MEOWACC is working on the app. Open the repair to follow progress." }
            if recordedRepair?["state"] as? String == "completed" { return "MEOWACC finished the repair. Run the app to check startup." }
            if recordedRepair != nil { return "The repair needs more work. Open it to continue with MEOWACC." }
            if let f = failureDetail, let fSummary = f["summary"] as? String, !fSummary.isEmpty {
                let fHint = (f["hint"] as? String).flatMap { $0.isEmpty ? nil : $0 }
                return fHint.map { "\(fSummary)\n\($0)" } ?? fSummary
            }
            let codeNote: String = {
                guard let code = current["exitCode"] as? Int else { return "" }
                if code == 137 { return " (exit code 137 · SIGKILL / check code signature)" }
                return " (exit code \(code))"
            }()
            let base = repairSupported ? "The app stopped unexpectedly\(codeNote). MEOWACC can investigate and repair it." : "The app stopped unexpectedly\(codeNote). Ask MEOWACC to investigate."
            let lastLine = ((current["output"] as? String) ?? "")
                .split(whereSeparator: \.isNewline)
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .last { !$0.isEmpty }
            if let lastLine {
                let clipped = lastLine.count > 110 ? String(lastLine.prefix(109)) + "…" : lastLine
                return "\(base)\nLast output: \(clipped)"
            }
            return base
        case "completed": return "App finished"
        case "stopped": return staticPreview ? "Preview stopped" : "App stopped"
        default:
            if state == "running" && staticPreview { return "Preview is running. Reload the browser to see saved changes." }
            if state == "running" && healing["enabled"] as? Bool == true { return "Running · Automatic repair on" }
            return state.capitalized
        }
    }
    static func previewURL(_ value: String?) -> URL? {
        guard let value, let url = URL(string: value), ["http", "https"].contains(url.scheme ?? ""), ["localhost", "127.0.0.1", "[::1]", "::1"].contains(url.host ?? ""), url.user == nil, url.password == nil else { return nil }; return url
    }
    private func openBrowser(_ url: URL) {
        notice = nil
        if !previewOpener(url) { failure = "The preview is ready, but the browser couldn’t open. Try again or copy the link into your browser." }
        else { failure = nil }
        updateControls()
    }
    func closeInAppPreview() {
        guard inAppPreviewEnabled else { return }
        inAppPreviewEnabled = false
        updateControls()
        onState?()
    }
    @objc private func toggleInAppPreview() {
        inAppPreviewEnabled.toggle()
        updateControls()
        onState?()
    }
    private func updateInAppPreview() {
        guard connected, statusKnown, current["state"] as? String == "running", let url = Self.previewURL(current["preview"] as? String) else {
            inAppPreviewEnabled = false
            inAppPreview.isHidden = true
            inAppPreview.clear()
            inAppPreviewButton.title = "In-App Preview"
            onInAppPreviewChanged?(nil)
            return
        }
        inAppPreviewButton.title = inAppPreviewEnabled ? "Hide Preview" : "In-App Preview"
        if let onInAppPreviewChanged {
            inAppPreview.isHidden = true
            inAppPreview.clear()
            onInAppPreviewChanged(inAppPreviewEnabled ? url : nil)
        } else {
            inAppPreview.isHidden = !inAppPreviewEnabled
            if inAppPreviewEnabled {
                if inAppPreview.currentURL != url || (isPreviewReady && inAppPreview.isWaitingForServer) {
                    inAppPreview.load(url: url, ready: isPreviewReady)
                }
            } else {
                inAppPreview.clear()
            }
        }
    }
    @objc private func openPreview() { if connected, statusKnown, !busy, current["state"] as? String == "running", let url = Self.previewURL(current["preview"] as? String) { openBrowser(url) } }
    @objc private func copyLink() {
        guard connected, statusKnown, !busy, current["state"] as? String == "running", let url = Self.previewURL(current["preview"] as? String) else { return }
        if copyPreview(url.absoluteString) { failure = nil; notice = "Preview link copied." }
        else { notice = nil; failure = "Couldn’t copy the link. Select the address and copy it, or choose Open in Browser." }
        updateControls()
    }
    func navigateProbe(_ step: String) {
        if step == "copy-preview" { copyLink() }
        if step == "start" { run() }; if step == "stop" { stop() }; if step == "preview" { openPreview() }; if step == "configure" { if details.isHidden { toggleDetails() }; configuration.isHidden = false }
        if step == "repair" { repair() }; if step == "details" { toggleDetails() }
        if step == "retry-free-port" { retryOnFreePort() }; if step == "reclaim-port" { reclaimPortAndRetry() }
        if step == "clear-output" { clearOutput() }
        if step == "automatic" { automaticRepair.state = automaticRepair.state == .on ? .off : .on; toggleAutomaticRepair() }
        if step == "in-app-preview" { toggleInAppPreview() }
        if step == "configuration-end" { saveButton.scrollToVisible(saveButton.bounds) }
        if step == "draft" { commandInput.stringValue = "npm run dev -- --host 127.0.0.1"; controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: commandInput)) }
        if step == "save" { save() }; if step == "refresh" { load() }; if step == "poll" { poll() }; if step == "discard" { discardDraft() }
    }
    var diagnostics: [String: Any] { ["targets": options.count, "state": current["state"] as? String ?? "idle", "status": status.stringValue, "command": command.stringValue, "output": String(console.string.prefix(300)), "previewEnabled": previewButton.isEnabled, "previewReady": isPreviewReady, "runEnabled": runButton.isEnabled, "stopEnabled": stopButton.isEnabled, "draftChanged": draftChanged, "statusKnown": statusKnown, "detailsVisible": !details.isHidden, "repairVisible": !repairButton.isHidden, "repairEnabled": repairButton.isEnabled, "repairTitle": repairButton.title, "retryFreePortVisible": !retryFreePortButton.isHidden, "reclaimPortVisible": !reclaimPortButton.isHidden, "automaticEnabled": automaticRepair.state == .on, "automaticVisible": !automaticRepair.isHidden, "healingPhase": healing["phase"] as? String ?? "", "healingAttempts": healing["attempts"] as? Int ?? 0, "inAppPreviewVisible": isInAppPreviewVisible, "inAppPreviewEnabled": inAppPreviewEnabled] }
    deinit { timer?.invalidate() }
}
