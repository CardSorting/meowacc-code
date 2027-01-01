// [LAYER: UI]
import AppKit

/// Dedicated full-width, non-modal Code Tutor window with two focused pages:
/// 1. `Overview & Map` — recently changed files switcher, architectural role, `Changed` filter,
///    guided tour, mentor viability analysis, and live diff + code preview.
/// 2. `1-on-1 Tutor` — spacious, multi-turn back-and-forth mentorship grounded in the file's
///    architecture, selected symbol, viability signals, and current Git changes.
final class CodeTutorWindow: NSWindowController, NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate, NSTextFieldDelegate {
    typealias TutorQueryHandler = (_ question: String, _ completion: @escaping (Result<String, Error>) -> Void) -> Void

    struct TutorTurn {
        let user: Bool
        let text: String
        let contextLabel: String?
    }

    var fileName: String
    var filePath: String
    let repoFolder: URL
    var sourceText: String
    var allItems: [CodeDeclaration]
    var overview: FilePedagogyOverview
    var filtered: [CodeDeclaration]
    var selectedCategory = "All"
    var recentDiffText: String = ""
    var changedSymbols = Set<String>()
    var recentChangedFiles = [String]()
    var onJump: ((CodeDeclaration) -> Void)?
    var onAskInChat: ((CodeDeclaration?) -> Void)?
    var onAskTutor: TutorQueryHandler?

    var tutorTurns = [TutorTurn]()
    var tutorPending = false

    // Top bar
    let pageTabs = NSSegmentedControl(labels: ["Overview & Map", "1-on-1 Tutor"], trackingMode: .selectOne, target: nil, action: nil)
    let recentFilesPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    let prevStepButton = NSButton(title: "◀ Prev", target: nil, action: nil)
    let stepCounterLabel = JourneyStyle.label("", size: 11, weight: .medium, secondary: true)
    let nextStepButton = NSButton(title: "Next ▶", target: nil, action: nil)
    let jumpButton = NSButton(title: "Jump to Code", target: nil, action: nil)

    // Page containers
    let overviewPage = NSStackView()
    let tutorPage = NSStackView()

    // Overview Page controls
    let zoneBadge = JourneyStyle.label("", size: 10, weight: .semibold)
    let bannerHeading = JourneyStyle.label("", size: 17, weight: .semibold)
    let bannerRoleText = JourneyStyle.label("", size: 12.5, secondary: true)
    let changesBadge = JourneyStyle.label("Checking recent changes…", size: 11, weight: .medium, secondary: true)
    let searchField = NSSearchField()
    let categoryTabs = NSSegmentedControl(labels: ["Changed", "All", "Components", "Actions", "Sections", "Contracts"], trackingMode: .selectOne, target: nil, action: nil)
    let table = KeyboardListView()
    let tableScroll = NSScrollView()

    let detailScroll = NSScrollView()
    let detailStack = NSStackView()
    let detailCategoryBadge = JourneyStyle.label("", size: 10.5, weight: .semibold, secondary: true)
    let detailTitle = JourneyStyle.label("", size: 17, weight: .semibold)
    let analogyLabel = JourneyStyle.label("", size: 12.5, weight: .medium)
    let mentorCard = NSStackView()
    let mentorIntentLabel = JourneyStyle.label("", size: 12.5, weight: .medium)
    let mentorViabilityLabel = JourneyStyle.label("", size: 11.5, secondary: true)
    let mentorTakeawayLabel = JourneyStyle.label("", size: 11.5, secondary: true)
    let mentorDiffField = NSTextField(wrappingLabelWithString: "")
    let purposeHeading = JourneyStyle.label("What it does here", size: 11, weight: .semibold, secondary: true)
    let purposeBody = JourneyStyle.label("", size: 13)
    let ioBody = JourneyStyle.label("", size: 11.5, secondary: true)
    let conceptHeading = JourneyStyle.label("Mental model", size: 11, weight: .semibold, secondary: true)
    let conceptBody = JourneyStyle.label("", size: 12.5, secondary: true)
    let contextHeading = JourneyStyle.label("How it connects", size: 11, weight: .semibold, secondary: true)
    let contextBody = JourneyStyle.label("", size: 12, secondary: true)
    let previewHeading = JourneyStyle.label("Code preview", size: 11, weight: .semibold, secondary: true)
    let snippetField = NSTextField(wrappingLabelWithString: "")
    let startTutorButton = NSButton(title: "Discuss 1-on-1 →", target: nil, action: nil)

    // Tutor Page controls
    let tutorContextLabel = JourneyStyle.label("", size: 12, weight: .medium, secondary: true)
    let tutorScroll = NSScrollView()
    let tutorTranscript = NSTextView()
    let tutorStatus = JourneyStyle.label("Go back and forth freely — your mentor sees the file, recent diff, and your prior questions.", size: 11, secondary: true)
    let tutorSpinner = NSProgressIndicator()
    let tutorInput = NSTextField()
    let tutorSendButton = NSButton(title: "Ask", target: nil, action: nil)
    let sendToMainButton = NSButton(title: "Edit in Main Chat…", target: nil, action: nil)
    var promptChips = [NSButton]()

    init(
        fileName: String,
        filePath: String,
        repoFolder: URL,
        sourceText: String,
        declarations: [CodeDeclaration],
        onJump: @escaping (CodeDeclaration) -> Void,
        onAskInChat: ((CodeDeclaration?) -> Void)? = nil,
        onAskTutor: TutorQueryHandler? = nil
    ) {
        self.fileName = fileName
        self.filePath = filePath
        self.repoFolder = repoFolder
        self.sourceText = sourceText
        self.allItems = declarations
        self.filtered = declarations
        self.overview = CodePedagogy.fileOverview(source: sourceText, path: filePath, declarations: declarations)
        self.onJump = onJump
        self.onAskInChat = onAskInChat
        self.onAskTutor = onAskTutor

        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1160, height: 760),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.title = "Code Tutor — \(fileName)"
        win.subtitle = filePath
        win.minSize = NSSize(width: 860, height: 560)
        win.isReleasedWhenClosed = false
        super.init(window: win)
        buildUI()
        refreshBanner()
        applyFilter()
        renderTutorTranscript()
        loadRecentChangedFiles()
        loadRecentDiff()
        JourneyStyle.fitWindow(win, center: true)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    func present() {
        showWindow(nil)
        window?.makeKeyAndOrderFront(nil)
        window?.makeFirstResponder(allItems.isEmpty ? tutorInput : searchField)
        if allItems.isEmpty {
            pageTabs.selectedSegment = 1
            switchPage()
        }
    }

    func dispose() {
        onJump = nil
        onAskInChat = nil
        onAskTutor = nil
        window?.close()
    }

    private func buildUI() {
        guard let content = window?.contentView else { return }

        // Top Bar: Page Switcher + Recently Changed Files + Guided Tour + Jump
        pageTabs.selectedSegment = 0
        pageTabs.target = self
        pageTabs.action = #selector(switchPage)
        pageTabs.setContentHuggingPriority(.required, for: .horizontal)

        recentFilesPopup.controlSize = .small
        recentFilesPopup.target = self
        recentFilesPopup.action = #selector(selectRecentFile)
        recentFilesPopup.addItem(withTitle: "Current: \(fileName)")
        recentFilesPopup.toolTip = "Switch between the most recently changed files in this workspace"
        recentFilesPopup.widthAnchor.constraint(lessThanOrEqualToConstant: 280).isActive = true

        prevStepButton.target = self; prevStepButton.action = #selector(previousStep); prevStepButton.bezelStyle = .rounded; prevStepButton.controlSize = .small
        nextStepButton.target = self; nextStepButton.action = #selector(nextStep); nextStepButton.bezelStyle = .rounded; nextStepButton.controlSize = .small
        jumpButton.target = self; jumpButton.action = #selector(jumpToSelected); jumpButton.bezelStyle = .rounded; jumpButton.controlSize = .small; jumpButton.bezelColor = .controlAccentColor
        let tourGroup = JourneyStyle.stack([prevStepButton, stepCounterLabel, nextStepButton, jumpButton], vertical: false, spacing: 6)
        tourGroup.setContentHuggingPriority(.required, for: .horizontal)

        let topBar = JourneyStyle.stack([pageTabs, recentFilesPopup, NSView(), tourGroup], vertical: false, spacing: 10)

        buildOverviewPage()
        buildTutorPage()
        tutorPage.isHidden = true

        let root = NSStackView(views: [topBar, overviewPage, tutorPage])
        root.orientation = .vertical
        root.alignment = .leading
        root.spacing = 12
        root.edgeInsets = NSEdgeInsets(top: 14, left: 18, bottom: 16, right: 18)
        root.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(root)
        NSLayoutConstraint.activate([
            root.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            root.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            root.topAnchor.constraint(equalTo: content.topAnchor),
            root.bottomAnchor.constraint(equalTo: content.bottomAnchor)
        ])
        for v in [topBar, overviewPage, tutorPage] {
            v.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -36).isActive = true
        }
        overviewPage.setContentHuggingPriority(.init(1), for: .vertical)
        overviewPage.setContentCompressionResistancePriority(.init(1), for: .vertical)
        tutorPage.setContentHuggingPriority(.init(1), for: .vertical)
        tutorPage.setContentCompressionResistancePriority(.init(1), for: .vertical)
    }

    private func buildOverviewPage() {
        overviewPage.orientation = .vertical
        overviewPage.alignment = .leading
        overviewPage.spacing = 12

        zoneBadge.textColor = .controlAccentColor
        bannerRoleText.maximumNumberOfLines = 3
        let headerRow = JourneyStyle.stack([zoneBadge, NSView(), changesBadge], vertical: false, spacing: 8)
        let banner = NSStackView(views: [headerRow, bannerHeading, bannerRoleText])
        banner.orientation = .vertical
        banner.alignment = .leading
        banner.spacing = 5
        banner.edgeInsets = NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
        banner.wantsLayer = true
        banner.layer?.cornerRadius = 9
        banner.layer?.backgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.08).cgColor
        banner.layer?.borderWidth = 1
        banner.layer?.borderColor = NSColor.controlAccentColor.withAlphaComponent(0.22).cgColor
        headerRow.widthAnchor.constraint(equalTo: banner.widthAnchor, constant: -28).isActive = true
        bannerRoleText.widthAnchor.constraint(equalTo: banner.widthAnchor, constant: -28).isActive = true

        // Left: File Map
        searchField.placeholderString = "Filter components, actions, or line numbers…"
        searchField.delegate = self
        searchField.controlSize = .small
        categoryTabs.selectedSegment = 1 // "All" initially; switches to "Changed" if diff has changed symbols
        categoryTabs.controlSize = .mini
        categoryTabs.target = self
        categoryTabs.action = #selector(changeCategory)

        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("guide"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = 46
        table.usesAutomaticRowHeights = false
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(jumpToSelected)
        table.onActivate = { [weak self] in self?.jumpToSelected() }
        table.onCancel = { [weak self] in self?.window?.close() }

        tableScroll.documentView = table
        tableScroll.hasVerticalScroller = true
        tableScroll.borderType = .bezelBorder
        tableScroll.autohidesScrollers = true
        tableScroll.setContentHuggingPriority(.init(1), for: .vertical)
        tableScroll.setContentCompressionResistancePriority(.init(1), for: .vertical)

        let leftPane = NSStackView(views: [searchField, categoryTabs, tableScroll])
        leftPane.orientation = .vertical
        leftPane.alignment = .leading
        leftPane.spacing = 8
        for v in [searchField, categoryTabs, tableScroll] { v.widthAnchor.constraint(equalTo: leftPane.widthAnchor).isActive = true }

        // Right: Interactive Mental Model & Mentor Viability Card
        detailStack.orientation = .vertical
        detailStack.alignment = .leading
        detailStack.spacing = 10
        detailStack.edgeInsets = NSEdgeInsets(top: 16, left: 18, bottom: 16, right: 18)
        detailStack.translatesAutoresizingMaskIntoConstraints = false

        detailTitle.maximumNumberOfLines = 2
        analogyLabel.maximumNumberOfLines = 3
        analogyLabel.textColor = .controlAccentColor

        // Mentor Pass Viability Card (shown when this symbol has recent Git changes)
        mentorCard.orientation = .vertical
        mentorCard.alignment = .leading
        mentorCard.spacing = 6
        mentorCard.edgeInsets = NSEdgeInsets(top: 10, left: 12, bottom: 10, right: 12)
        mentorCard.wantsLayer = true
        mentorCard.layer?.cornerRadius = 8
        mentorCard.layer?.backgroundColor = NSColor.systemGreen.withAlphaComponent(0.08).cgColor
        mentorCard.layer?.borderWidth = 1
        mentorCard.layer?.borderColor = NSColor.systemGreen.withAlphaComponent(0.28).cgColor
        let mentorHeader = JourneyStyle.label("WHY THIS RECENT PASS IS VIABLE", size: 10, weight: .semibold)
        mentorHeader.textColor = .systemGreen
        mentorIntentLabel.maximumNumberOfLines = 4
        mentorViabilityLabel.maximumNumberOfLines = 6
        mentorTakeawayLabel.maximumNumberOfLines = 4
        mentorDiffField.isSelectable = true
        mentorDiffField.maximumNumberOfLines = 12
        mentorDiffField.lineBreakMode = .byTruncatingTail
        for v in [mentorHeader, mentorIntentLabel, mentorViabilityLabel, mentorTakeawayLabel, mentorDiffField] {
            mentorCard.addArrangedSubview(v)
            v.widthAnchor.constraint(equalTo: mentorCard.widthAnchor, constant: -24).isActive = true
        }
        mentorCard.isHidden = true

        purposeBody.maximumNumberOfLines = 6
        ioBody.maximumNumberOfLines = 4
        conceptBody.maximumNumberOfLines = 5
        contextBody.maximumNumberOfLines = 6
        snippetField.isSelectable = true
        snippetField.maximumNumberOfLines = 14
        snippetField.lineBreakMode = .byTruncatingTail

        let sigBox = NSStackView(views: [snippetField])
        sigBox.edgeInsets = NSEdgeInsets(top: 10, left: 12, bottom: 10, right: 12)
        sigBox.wantsLayer = true
        sigBox.layer?.cornerRadius = 7
        sigBox.layer?.backgroundColor = NSColor.textBackgroundColor.cgColor
        sigBox.layer?.borderWidth = 1
        sigBox.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.45).cgColor
        snippetField.widthAnchor.constraint(equalTo: sigBox.widthAnchor, constant: -24).isActive = true

        startTutorButton.target = self; startTutorButton.action = #selector(openTutorForSelected); startTutorButton.bezelStyle = .rounded; startTutorButton.bezelColor = .controlAccentColor
        startTutorButton.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: "Discuss 1-on-1")
        startTutorButton.imagePosition = .imageLeading
        let detailTopRow = JourneyStyle.stack([detailCategoryBadge, NSView(), startTutorButton], vertical: false, spacing: 8)

        [detailTopRow, detailTitle, analogyLabel, mentorCard, JourneyStyle.rule(), purposeHeading, purposeBody, ioBody, JourneyStyle.rule(), conceptHeading, conceptBody, contextHeading, contextBody, previewHeading, sigBox].forEach {
            detailStack.addArrangedSubview($0)
            $0.widthAnchor.constraint(equalTo: detailStack.widthAnchor, constant: -36).isActive = true
        }

        detailScroll.documentView = detailStack
        detailScroll.hasVerticalScroller = true
        detailScroll.borderType = .bezelBorder
        detailScroll.drawsBackground = true
        detailScroll.backgroundColor = .controlBackgroundColor
        detailScroll.autohidesScrollers = true
        detailStack.widthAnchor.constraint(equalTo: detailScroll.contentView.widthAnchor).isActive = true

        let split = NSStackView(views: [leftPane, detailScroll])
        split.orientation = .horizontal
        split.alignment = .top
        split.spacing = 14
        leftPane.heightAnchor.constraint(equalTo: split.heightAnchor).isActive = true
        detailScroll.heightAnchor.constraint(equalTo: split.heightAnchor).isActive = true
        leftPane.widthAnchor.constraint(equalTo: split.widthAnchor, multiplier: 0.38).isActive = true
        detailScroll.widthAnchor.constraint(equalTo: split.widthAnchor, multiplier: 0.62, constant: -14).isActive = true

        overviewPage.addArrangedSubview(banner)
        overviewPage.addArrangedSubview(split)
        banner.widthAnchor.constraint(equalTo: overviewPage.widthAnchor).isActive = true
        split.widthAnchor.constraint(equalTo: overviewPage.widthAnchor).isActive = true
        split.setContentHuggingPriority(.init(1), for: .vertical)
        split.setContentCompressionResistancePriority(.init(1), for: .vertical)
    }

    private func buildTutorPage() {
        tutorPage.orientation = .vertical
        tutorPage.alignment = .leading
        tutorPage.spacing = 10

        let backToMap = NSButton(title: "← Overview & Map", target: self, action: #selector(showOverviewPage))
        backToMap.bezelStyle = .rounded; backToMap.controlSize = .small
        tutorSpinner.style = .spinning; tutorSpinner.controlSize = .small; tutorSpinner.isDisplayedWhenStopped = false
        sendToMainButton.target = self; sendToMainButton.action = #selector(sendToMainChat); sendToMainButton.bezelStyle = .rounded; sendToMainButton.controlSize = .small
        sendToMainButton.isHidden = onAskInChat == nil
        let contextBar = JourneyStyle.stack([backToMap, tutorContextLabel, tutorSpinner, NSView(), sendToMainButton], vertical: false, spacing: 8)
        tutorContextLabel.lineBreakMode = .byTruncatingMiddle

        let chipSpecs: [(String, String)] = [
            ("Why this change is viable", "As a senior mentor, explain what made the recent change viable, what invariant it protects, and how I can reason about it myself."),
            ("Architecture & intent", "Explain what this class/function is attempting to do in the broader architecture, in plain English."),
            ("Walk through the diff", "Walk me line-by-line through the recent changes applied to this file so I don't feel left behind."),
            ("Help me internalize this", "Give me a crisp mental model and one quick check-in question so I can internalize this pattern.")
        ]
        var chips = [NSButton]()
        for (idx, spec) in chipSpecs.enumerated() {
            let btn = NSButton(title: spec.0, target: self, action: #selector(tapTutorChip(_:)))
            btn.tag = idx
            btn.bezelStyle = .rounded
            btn.controlSize = .small
            btn.toolTip = spec.1
            chips.append(btn)
        }
        promptChips = chips
        let chipBar = JourneyStyle.stack(chips, vertical: false, spacing: 6)

        tutorTranscript.isEditable = false
        tutorTranscript.isSelectable = true
        tutorTranscript.isRichText = true
        tutorTranscript.drawsBackground = true
        tutorTranscript.backgroundColor = .textBackgroundColor
        tutorTranscript.textContainerInset = NSSize(width: 18, height: 16)
        tutorTranscript.minSize = NSSize(width: 0, height: 0)
        tutorTranscript.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        tutorTranscript.isVerticallyResizable = true
        tutorTranscript.isHorizontallyResizable = false
        tutorTranscript.autoresizingMask = [.width]
        tutorTranscript.textContainer?.widthTracksTextView = true

        tutorScroll.documentView = tutorTranscript
        tutorScroll.hasVerticalScroller = true
        tutorScroll.borderType = .bezelBorder
        tutorScroll.drawsBackground = true
        tutorScroll.backgroundColor = .textBackgroundColor
        tutorScroll.autohidesScrollers = true
        tutorScroll.setContentHuggingPriority(.init(1), for: .vertical)
        tutorScroll.setContentCompressionResistancePriority(.init(1), for: .vertical)

        tutorInput.placeholderString = "Ask your mentor anything — e.g. 'Why was this safer than the old way?' or 'Walk me through it'…"
        tutorInput.delegate = self
        tutorInput.target = self
        tutorInput.action = #selector(submitTutorQuestion)
        tutorSendButton.target = self; tutorSendButton.action = #selector(submitTutorQuestion); tutorSendButton.bezelStyle = .rounded; tutorSendButton.bezelColor = .controlAccentColor
        tutorSendButton.setContentHuggingPriority(.required, for: .horizontal)
        let inputRow = JourneyStyle.stack([tutorInput, tutorSendButton], vertical: false, spacing: 8)

        [contextBar, chipBar, tutorScroll, tutorStatus, inputRow].forEach {
            tutorPage.addArrangedSubview($0)
            $0.widthAnchor.constraint(equalTo: tutorPage.widthAnchor).isActive = true
        }
    }
}
