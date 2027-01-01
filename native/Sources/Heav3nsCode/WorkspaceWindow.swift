// [LAYER: UI]
import AppKit
import CryptoKit
import Foundation

final class WorkspaceWindow: NSWindowController, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate, NSTextViewDelegate, NSToolbarDelegate {
    let folder: URL
    var client = RuntimeClient()
    var onClosed: (() -> Void)?
    var onProjects: (() -> Void)?
    var onAccount: (() -> Void)?
    let status = NSTextField(wrappingLabelWithString: "Preparing workspace…")
    let stopButton = NSButton(title: "Stop", target: nil, action: nil)
    let sendButton = NSButton(title: "Send", target: nil, action: nil)
    let micButton = VoiceMicButton(title: "", target: nil, action: nil)
    let dictationPill = DictationInlineStatusPill()
    let dictationSpacer = NSView()
    let dictationPrivacyButton = NSButton(title: "Open Privacy Settings…", target: nil, action: nil)
    let dictationService = SpeechDictationService()
    let speechSynthesisService = SpeechSynthesisService()
    var transcriptComposer = SpeechTranscriptComposer()
    var isApplyingDictationMutation = false
    var pendingDictationPrivacyURL: URL?
    let queueButton = NSButton(title: "Up Next", target: nil, action: nil)
    let queueContent = QueuedInstructions()
    let queuePopover = NSPopover()
    var queueEditor: QueuedInstructionEditor?
    var editingQueued: QueuedInstruction?
    var removingQueued = Set<String>()
    var swarmDeferred = false
    var swarmDeferEnabled = false
    var criticalReviewEnabled = false
    var legionEnabled = false
    var maxSpecialists = 4
    let jumpButton = NSButton(title: "Jump to Latest", target: nil, action: nil)
    let composer = ComposerView()
    let composerSurface = NSStackView()
    var composerHeightConstraint: NSLayoutConstraint?
    let attachmentBar = AttachmentTokenBar()
    let jumpBar = NSPathControl()
    let toolbarHistory = NSSegmentedControl(images: [
        NSImage(systemSymbolName: "chevron.left", accessibilityDescription: "Back in history") ?? NSImage(),
        NSImage(systemSymbolName: "chevron.right", accessibilityDescription: "Forward in history") ?? NSImage()
    ], trackingMode: .momentary, target: nil, action: nil)
    let transcript = NSTableView()
    let transcriptScroll = TranscriptScrollView()
    let turnScrubber = TurnScrubberRail()
    let inspection = NSTextView()
    let inspectionScroll = NSScrollView()
    let documentView = NativeDocumentView()
    var binaryDocumentLoader: BinaryDocumentLoader?
    let viewportStore: WorkspaceViewportStore
    var currentViewport: WorkspaceViewport?
    var viewportBranch: String?
    var viewportObserver: NSObjectProtocol?
    var viewportSaveTimer: Timer?
    var viewportRestoring = false
    var viewportSaveFailed = false
    var viewportBranchGeneration = 0
    var viewportBranchTimer: Timer?
    var viewportBranchCheckPending = false
    var viewportBranchCheckFailureShown = false
    let inspector = NSStackView()
    let inspectorTitle = NSTextField(labelWithString: "Inspect")
    let navigation = NavigationSidebar()
    lazy var conversations = ConversationSidebar(folder: folder)
    let leftSidebar = NSVisualEffectView()
    let navigatorTabs = NSSegmentedControl(labels: ["Chats", "Files", "Changes"], trackingMode: .selectOne, target: nil, action: nil)
    lazy var sidebarMenuButton: JourneyButton = JourneyButton("", symbol: "ellipsis.circle") { [weak self] in
        guard let self else { return }
        self.presentSidebarWorkspaceMenu(from: self.sidebarMenuButton)
    }
    let leftNavigatorStack = NSStackView()
    let chatTitle = JourneyStyle.label("New conversation", size: 21, weight: .semibold)
    let chatState = JourneyStyle.label("Tell MEOWACC what you want to build.", size: 12, secondary: true)
    let contextPanel = NSStackView()
    let contextTabs = NSSegmentedControl(labels: ["Walkthrough", "Changes", "Run"], trackingMode: .selectOne, target: nil, action: nil)
    let changesPanel = NSStackView()
    let projectRun = ProjectRunView()
    let projectRunScroll = NSScrollView()
    var checkpointWindow: CheckpointWindow?
    var sourceControlWindow: SourceControlWindow?
    var work = NSStackView()
    let centerPreview = NativeAppPreviewView()
    let centerChessView = MeowChessView()
    var centerChessOpen = false
    var chatChromeViews = [NSView]()
    let checkpointsButton = NSButton(title: "Checkpoints", target: nil, action: nil)
    let walkthrough = WalkthroughView()
    var walkthroughLoaded: String?
    var walkthroughLoadGeneration = 0
    var workspaceRefreshTimer: Timer?
    let outline = NSPopUpButton()
    let fileGuideButton = NSButton(title: "Explain This", target: nil, action: nil)
    var codeTutorWindow: CodeTutorWindow?
    var declarations = [CodeDeclaration]()
    var contextWidth: NSLayoutConstraint?
    var browserHeight: NSLayoutConstraint?
    let contextSeparator = JourneyStyle.rule()
    let browseContext = NSButton(title: "Browse files", target: nil, action: nil)
    var browsingCompact = true
    var isContextMaximized = false
    var currentConversation: String?
    var conversationList = [ConversationSummary]()
    var conversationOffset = 0
    var moreConversations = false
    var switchingConversation = false
    var expectedConversation: String?
    var conversationGeneration = 0
    var conversationSwitchGeneration = 0
    var draftByConversation = [String: String]()
    let approval = NSStackView()
    let approvalText = NSTextView()
    let reviewApprovalButton = NSButton(title: "Review Request…", target: nil, action: nil)
    let denyButton = NSButton(title: "Deny", target: nil, action: nil); let allowSessionButton = NSButton(title: "Allow for Session", target: nil, action: nil); let allowButton = NSButton(title: "Allow Once", target: nil, action: nil)
    var activePosture: ExecutionPostureStop = .autoReview
    var activeProfileID = "joyzoning-architect"
    var postureGeneration = 0
    var undoPending = false
    let postureButton = NSButton(title: "Posture: Auto-Review", target: nil, action: nil)
    let planPillButton = NSButton(title: "", target: nil, action: nil)
    let receiptBar = TurnReceiptSummaryBar()
    let companionStrip = WorkspaceCompanionStripView()
    var companionPrefsObserver: NSObjectProtocol?
    var companionRegistryObserver: NSObjectProtocol?
    var lastTelemetrySnapshot: ExecutionTelemetrySnapshot?
    var pendingLineJump: (line: Int, column: Int)?
    var approvalReview: ApprovalReview?
    struct ApprovalDecision: Equatable {
        let id = UUID()
        let request: ApprovalRequest
        let context: UUID
    }
    var decidingApproval: ApprovalDecision?
    var approvalFailureAttempt: ApprovalDecision?
    var approvalReviewContext: UUID?
    var sessionContextID = UUID()
    var approvalFailure: String?
    let surfaces = NSSegmentedControl(labels: ["Conversation", "Task context"], trackingMode: .selectOne, target: nil, action: nil)
    var rows = [TranscriptRow]()
    var runs = [[String: Any]]()
    struct SideQuestion {
        let id: String, conversation: String, question: String
        var answer: String? = nil
        var failed = false
        var contextLimited = false
    }
    var sideQuestions = [SideQuestion]()
    var sideQuestionPending: String?
    var projectTaskRevision = -1
    var projectTaskDisplayedRevision = -1
    var projectTaskMovePending = false
    var projectTaskOffset = 0
    var projectTaskPreviousOffsets = [Int]()
    var projectTaskFilters = [ProjectTaskFilter]()
    var projectTasksLoading = false
    var projectTasksRefreshPending = false
    var sequence = 0
    var active: String?
    var pendingRequest: String?
    var currentApproval: ApprovalRequest?
    var forceAvailable = false
    var closing = false
    var stopped = false
    var deniedFolderAccessName: String?
    var showingInspector = true
    var centerInspectorOpen = false
    var editorDirty = false
    var highlightRecentChanges = true
    var recentAddedLines = Set<Int>()
    var recentModifiedLines = Set<Int>()
    let backToChatButton = NSButton(title: "← Chat", target: nil, action: nil)
    let saveFileButton = NSButton(title: "Save", target: nil, action: nil)
    let highlightChangesButton = NSButton(title: "Recent Changes", target: nil, action: nil)
    var connection = "Preparing"
    var directory = "."
    var nextChunk: (() -> Void)?
    var previousChunk: (() -> Void)?
    var reloadInspection: (() -> Void)?
    var inspectionHistory = InspectionHistory()
    let inspectionBack = NSButton()
    let inspectionForward = NSButton()
    let inspectionFind = NSButton()
    let recordedOutput = NSButton(title: "View Recorded Output", target: nil, action: nil)
    let checkCode = NSButton(title: "Check Code", target: nil, action: nil)
    let jumpToChangesButton = NSButton(title: "Jump to Changes", target: nil, action: nil)
    let prepareCodeReview = NSButton(title: "Prepare Review", target: nil, action: nil)
    var spiderDetails: SpiderCheckDetails?
    var savedStateDetails: SavedStateDetails?
    let relatedEvidence = NSPopUpButton(frame: .zero, pullsDown: true)
    var memoryWindow: ConversationMemoryWindow?
    var evidenceLinks = [RunDetails.Related]()
    var contextLinks = [ConversationContextLink]()
    var showingContextSummary = false
    let previousButton = NSButton(title: "Previous", target: nil, action: nil)
    let pageLabel = NSTextField(labelWithString: "Read only")
    let breadcrumb = NSPathControl()
    let diffScope = NSSegmentedControl(labels: ["Working Tree", "Staged"], trackingMode: .selectOne, target: nil, action: nil)
    var diffBar = NSStackView()
    let revealButton = NSButton(title: "Reveal in Finder", target: nil, action: nil)
    let reconnectButton = NSButton(title: "Reconnect", target: nil, action: nil)
    let stopSendButton = NSButton(title: "Stop & Send", target: nil, action: nil)
    let notice = NSTextField(wrappingLabelWithString: "")
    let noticeBar = NSStackView()
    let modelButton = NSButton(title: "Model & Provider…", target: nil, action: nil)
    var modelPicker: ModelPicker?
    let reasoningPicker = ReasoningPicker()
    let hint = NSTextField(labelWithString: "Enter to send · Shift–Enter for a new line")
    let activeModelLabel = JourneyStyle.label("Active: Preparing…", size: 11, secondary: true)
    var sidebarPreferred = true
    var compactSidebarRevealed = false
    var navigationGeneration = 0
    var inspectionGeneration = 0
    var navigationOffset = 0
    var navigationQuery = ""
    var nextNavigationPage: (() -> Void)?
    var previousNavigationPage: (() -> Void)?
    var navigationData = [SidebarEntry]()
    var inspectedFile: String?
    var inspectedDiff: String?
    var expandedActions = Set<String>()
    var uncertainSubmission: WorkspaceDraft.Submission?
    var checkingSubmission = false
    let draftStore: WorkspaceDraftStore
    var recoverySubmission: WorkspaceDraft.Submission?
    var draftTimer: Timer?
    var savedDraftText = ""
    var savedDraftAttachments: [String] = []
    var savedSubmission: WorkspaceDraft.Submission?
    var draftSaveFailed = false
    var stopThenSend: (text: String, runs: Set<String>)?
    var elapsedTimer: Timer?
    var palette: ActionPalette?
    var quickOpen: QuickOpenWindow?
    let openFileButton = NSButton(title: "Open File…", target: nil, action: nil)
    var needsRebuild = false
    var cancelRequested = false
    var stopAcknowledged = true
    var cancellationToken: UUID?
    var recovering = false
    let terminalStates: Set<String> = ["completed", "failed", "cancelled", "timed_out", "interrupted"]
    let moreButton = NSButton(title: "Next Page", target: nil, action: nil)
    var layoutTimer: Timer?
    var resizeAnchor: (following: Bool, origin: NSPoint)?
    let probe = IntegrationProbe()
    var meowSessionObserver: NSObjectProtocol?

    var canMaximizeContext: Bool { showingInspector && !contextPanel.isHidden }
    var hasWork: Bool { runs.contains { !terminalStates.contains($0["state"] as? String ?? "") } || pendingRequest != nil }
    var isClosing: Bool { closing }
    var canInspectBack: Bool { inspectionHistory.canGoBack && window?.attachedSheet == nil }
    var canInspectForward: Bool { inspectionHistory.canGoForward && window?.attachedSheet == nil }
    var canFindInInspection: Bool { showingInspector && !inspector.isHidden && documentView.isHidden && window?.attachedSheet == nil }
    var canFindInWalkthrough: Bool { showingInspector && !contextPanel.isHidden && walkthrough.canFocusSearch && window?.attachedSheet == nil }
    var canReviewApproval: Bool { currentApproval != nil && window?.attachedSheet == nil && !closing }
    var canOpenFile: Bool { client.isReady && client.capabilities.contains("file-search-v1") && !switchingConversation && !closing && window?.attachedSheet == nil }
    var canChooseModels: Bool { !reasoningPicker.pending && client.isReady && client.capabilities.contains("model-selection-v1") && !closing && window?.attachedSheet == nil }
    var canCreateConversation: Bool { canSwitchConversation && window?.attachedSheet == nil }
    var canAccessAgentSwarm: Bool { client.isReady && !closing && window?.attachedSheet == nil && MeowAccSession.shared.canAccessAgentSwarm }
    var canEngageSpecialists: Bool { canAccessAgentSwarm && legionEnabled && MeowAccSession.shared.canEngageSpecialists }
    var canToggleAgentDefer: Bool { canAccessAgentSwarm && (swarmDeferEnabled || swarmDeferred) }
    var canRequestCriticalReview: Bool { canAccessAgentSwarm && criticalReviewEnabled && MeowAccSession.shared.canRequestCriticalReview }
    var isSwarmDeferred: Bool { swarmDeferred }
    var canSwitchConversation: Bool { client.isReady && client.capabilities.contains("conversations") && !hasWork && !switchingConversation && uncertainSubmission == nil && !closing }

    @objc func showProjectRun() { contextTabs.selectedSegment = 2; showingInspector = true; surfaces.selectedSegment = 1; switchSurface() }
    @objc func showCheckpoints() { openCheckpoints(selected: nil) }

    init(folder: URL, runtimeClient: RuntimeClient? = nil, draftStore: WorkspaceDraftStore? = nil, viewportStore: WorkspaceViewportStore? = nil) {
        self.folder = folder
        self.draftStore = draftStore ?? WorkspaceDraftStore(folder: folder, root: IntegrationProbe()?.draftRoot)
        self.viewportStore = viewportStore ?? WorkspaceViewportStore(folder: folder)
        if let runtimeClient { client = runtimeClient }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1440, height: 880), styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = "\(folder.lastPathComponent) — MEOWACC"
        window.subtitle = folder.path
        window.minSize = NSSize(width: 720, height: 480)
        window.isReleasedWhenClosed = false
        if !ProcessInfo.processInfo.arguments.contains("--integration-probe") { window.setFrameAutosaveName("workspace-\(folder.path)") }
        super.init(window: window)
        window.delegate = self
        build()
        activePosture = MeowAccSession.shared.clampedPosture(activePosture)
        refreshPostureControl()
        meowSessionObserver = NotificationCenter.default.addObserver(forName: MeowAccSession.didChange, object: nil, queue: nil) { [weak self] _ in
            let apply: @MainActor () -> Void = { [weak self] in
                guard let self, !self.closing else { return }
                let clamped = MeowAccSession.shared.clampedPosture(self.activePosture)
                if clamped != self.activePosture {
                    self.applyPosture(clamped, syncRemote: true)
                    let perms = MeowAccSession.shared.permissions
                    self.showNotice("Execution posture adjusted to \(clamped.label) per \(perms.tierLabel) permissions.")
                } else {
                    self.refreshPostureControl()
                }
            }
            if Thread.isMainThread {
                MainActor.assumeIsolated(apply)
            } else {
                Task { @MainActor in apply() }
            }
        }
        restoreDraft()
        configureClient()
        viewportBranchTimer = Timer.scheduledTimer(withTimeInterval: 10, repeats: true) { [weak self] _ in
            guard let self, self.window?.isVisible == true, self.window?.isMiniaturized == false, !self.closing else { return }
            self.checkViewportBranch()
        }
        JourneyStyle.fitWindow(window, center: true)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    override func showWindow(_ sender: Any?) {
        if let window { JourneyStyle.fitWindow(window, center: false) }
        adapt()
        super.showWindow(sender)
    }

    deinit {
        dispose()
    }

    /// Releases timers, observers, and auxiliary windows to ensure clean termination (`SPI-110`).
    func dispose() {
        inspectionGeneration += 1
        navigationGeneration += 1
        conversationGeneration += 1
        conversationSwitchGeneration += 1
        walkthroughLoadGeneration += 1
        viewportBranchGeneration += 1
        viewportBranchTimer?.invalidate(); viewportBranchTimer = nil
        viewportSaveTimer?.invalidate(); viewportSaveTimer = nil
        workspaceRefreshTimer?.invalidate(); workspaceRefreshTimer = nil
        draftTimer?.invalidate(); draftTimer = nil
        elapsedTimer?.invalidate(); elapsedTimer = nil
        layoutTimer?.invalidate(); layoutTimer = nil
        if let viewportObserver { NotificationCenter.default.removeObserver(viewportObserver); self.viewportObserver = nil }
        if let meowSessionObserver { NotificationCenter.default.removeObserver(meowSessionObserver); self.meowSessionObserver = nil }
        client.onNotice = nil; client.onConnection = nil; client.onEvent = nil; client.onBrowserAuthURL = nil; client.onExit = nil
        binaryDocumentLoader?.cancel(); binaryDocumentLoader = nil
        approvalReview?.dispose(); approvalReview = nil
        queueEditor?.dispose(); queueEditor = nil
        if queuePopover.isShown { queuePopover.close() }
        memoryWindow?.dismiss(); memoryWindow = nil
        palette?.dispose(); palette = nil
        quickOpen?.dispose(); quickOpen = nil
        conversations.dispose()
        navigation.dispose()
        walkthrough.dispose()
        receiptBar.dispose()
        teardownCompanionEcosystem()
        teardownVoiceDictation()
        composer.dispose()
        turnScrubber.dispose()
        documentView.dispose()
        projectRun.setVisible(false)
        projectRun.dispose()
        centerPreview.dispose()
        centerChessView.dispose()
        modelPicker?.dispose(); modelPicker?.dismiss(restoreFocus: false); modelPicker = nil
        checkpointWindow?.dispose(); checkpointWindow = nil
        codeTutorWindow?.dispose(); codeTutorWindow = nil
        sourceControlWindow?.close(); sourceControlWindow = nil
        onProjects = nil; onAccount = nil
    }

    override func cancelOperation(_ sender: Any?) {
        if isVoiceDictationActive {
            cancelVoiceDictation()
            return
        }
        if isSpeechSynthesisActive {
            stopReadAloud()
            return
        }
        if centerChessOpen {
            closeCenterChess()
            return
        }
        if !centerPreview.isHidden {
            projectRun.closeInAppPreview()
            return
        }
        super.cancelOperation(sender)
    }

    func button(_ title: String, _ action: Selector, symbol: String? = nil) -> NSButton {
        let b = NSButton(title: title, target: self, action: action)
        b.bezelStyle = .rounded
        b.setContentHuggingPriority(.required, for: .horizontal)
        if let symbol { b.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title); b.imagePosition = .imageLeading }
        return b
    }

    func stack(_ views: [NSView], vertical: Bool = false, spacing: CGFloat = 8) -> NSStackView {
        let s = NSStackView(views: views); s.orientation = vertical ? .vertical : .horizontal
        s.alignment = vertical ? .leading : .centerY; s.spacing = spacing; s.distribution = .fill; s.translatesAutoresizingMaskIntoConstraints = false
        return s
    }

    var welcomeRow: TranscriptRow {
        TranscriptRow(id: "welcome", title: "What would you like to work on?", text: "Describe what you want to build, fix, or understand. MEOWACC will work with you here.\n\nFollow its activity in Walkthrough. Browse project files and review changes in Task context.", activity: false)
    }

    @objc func changeContext() {
        showingInspector = true; surfaces.selectedSegment = 1
        if contextTabs.selectedSegment == 0 { walkthrough.followCurrentInstruction() }
        else if contextTabs.selectedSegment == 1 { navigation.select(.changes) }
        adapt()
    }

    @objc func toggleContextBrowser() { browsingCompact.toggle(); adapt() }

    @objc func showWalkthrough() {
        walkthrough.followCurrentInstruction(); contextTabs.selectedSegment = 0; showingInspector = true; surfaces.selectedSegment = 1; switchSurface()
    }

    @objc func toggleMaximizeContext() {
        guard canMaximizeContext else { return }
        isContextMaximized.toggle()
        adapt()
    }

    @objc func switchSurface() {
        if surfaces.selectedSegment == 1, (window?.frame.width ?? 1280) < 1000 {
            compactSidebarRevealed = false; showingInspector = true
        }
        adapt()
    }

    func restoreTranscriptAfterResize() {
        guard let anchor = resizeAnchor else { return }
        window?.contentView?.layoutSubtreeIfNeeded()
        transcript.noteHeightOfRows(withIndexesChanged: IndexSet(integersIn: 0..<rows.count))
        transcript.layoutSubtreeIfNeeded()
        if anchor.following { jumpLatest() }
        else {
            transcriptScroll.contentView.scroll(to: anchor.origin)
            transcriptScroll.reflectScrolledClipView(transcriptScroll.contentView)
            jumpButton.isHidden = runs.isEmpty || transcriptScroll.documentVisibleRect.maxY >= transcript.bounds.height - 35
        }
        resizeAnchor = nil
    }

    func windowDidResize(_ notification: Notification) { adapt(); modelPicker?.syncPresentation(recenter: true) }
    func windowDidBecomeKey(_ notification: Notification) {
        if needsRebuild { rebuildRows() }
        companionStrip.markUserReturned()
        syncCompanionTelemetry()
        recheckWorkspaceFolderAccessIfNeeded()
        if client.isReady && !closing { client.requestSnapshot(); checkViewportBranch() }
    }
    func windowDidChangeOcclusionState(_ notification: Notification) { if needsRebuild && window?.occlusionState.contains(.visible) == true { rebuildRows() }; updateElapsedTimer(); updateWalkthroughVisibility(); companionStrip.canvas.syncAnimationTimer() }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard prepareToClose() else { return false }
        if stopped || client.process == nil { return true }
        if closing { return false }
        if hasWork {
            let alert = NSAlert(); alert.messageText = "Stop work and close this workspace?"
            alert.informativeText = "Keep Running leaves the window open. Stop and Close waits for MEOWACC to finish cancellation. Existing edits are retained."
            alert.addButton(withTitle: "Keep Running"); alert.addButton(withTitle: "Stop and Close")
            if alert.runModal() != .alertSecondButtonReturn { return false }
        }
        stopAndClose(); return false
    }

    func stopAndClose() {
        guard !closing else { return }
        guard prepareToClose() else { return }
        if stopped || client.process == nil { window?.close(); return }
        closing = true; composer.isEditable = false; stopThenSend = nil; status.stringValue = "Stopping and flushing workspace…"; stop(); client.shutdown()
    }

    func windowWillClose(_ notification: Notification) {
        closing = true
        saveViewport()
        saveDraft()
        dispose()
        client.closeInput()
        onClosed?()
        onClosed = nil
    }

    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
        guard rows.indices.contains(row) else { return 40 }
        return TranscriptMessageLayout(rows[row], availableWidth: tableView.frameOfCell(atColumn: 0, row: row).width, expanded: expandedActions.contains(rows[row].id)).height
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard rows.indices.contains(row) else { return nil }
        let value = rows[row]
        return TranscriptMessageCell(value, expanded: expandedActions.contains(value.id), toggle: { [weak self] in
            guard let self else { return }
            if self.expandedActions.contains(value.id) { self.expandedActions.remove(value.id) } else { self.expandedActions.insert(value.id) }
            self.rebuildRows()
        }, openCheckpoint: { [weak self] in
            if let checkpoint = value.checkpoint { self?.openCheckpoints(selected: checkpoint) }
        }, openAction: { [weak self] in
            guard let self else { return }
            self.showWalkthrough()
            if let runID = value.runID {
                if runID == self.active { self.walkthrough.followCurrentInstruction() }
                else { self.walkthrough.selectRecordedRun(runID) }
            }
            if let activityID = value.activityID {
                self.walkthrough.selectActivity(activityID, expand: true)
            }
        }, openDiff: { [weak self] in
            if let file = value.diffFile { self?.inspect(.diff(file, staged: false)) }
        })
    }
}
