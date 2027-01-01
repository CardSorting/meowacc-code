// [LAYER: UI]
import AppKit
import Foundation

extension WorkspaceWindow {
    func build() {
        guard let content = window?.contentView else { return }
        status.font = .systemFont(ofSize: 11); status.textColor = .secondaryLabelColor
        status.maximumNumberOfLines = 1; status.lineBreakMode = .byTruncatingTail
        stopButton.target = self; stopButton.action = #selector(stop); stopButton.bezelStyle = .texturedRounded
        stopButton.image = NSImage(systemSymbolName: "stop.fill", accessibilityDescription: "Stop All Work")
        stopButton.imagePosition = .imageLeading; stopButton.isEnabled = false; stopButton.setAccessibilityLabel("Stop All Work")
        stopButton.toolTip = "Stop current and queued instructions (⌘.)"
        let toolbar = NSToolbar(identifier: "workspace"); toolbar.delegate = self; toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = false
        toolbarHistory.target = self; toolbarHistory.action = #selector(toolbarHistoryClicked)
        toolbarHistory.segmentDistribution = .fit
        toolbarHistory.setAccessibilityLabel("Navigation History")
        toolbarHistory.setEnabled(false, forSegment: 0)
        toolbarHistory.setEnabled(false, forSegment: 1)
        toolbarHistory.frame = NSRect(x: 0, y: 0, width: 54, height: 24)
        toolbarHistory.widthAnchor.constraint(equalToConstant: 54).isActive = true
        jumpBar.pathStyle = .standard; jumpBar.isEditable = false; jumpBar.target = self; jumpBar.action = #selector(openJumpBarSegment)
        jumpBar.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        jumpBar.setAccessibilityLabel("Workspace jump bar")
        jumpBar.frame = NSRect(x: 0, y: 0, width: 220, height: 24)
        jumpBar.widthAnchor.constraint(greaterThanOrEqualToConstant: 120).isActive = true
        jumpBar.widthAnchor.constraint(lessThanOrEqualToConstant: 320).isActive = true
        jumpBar.heightAnchor.constraint(equalToConstant: 24).isActive = true
        updateJumpBar()
        window?.toolbar = toolbar; window?.toolbarStyle = .unified
        navigation.useAsContextBrowser()
        navigatorTabs.target = self; navigatorTabs.action = #selector(switchNavigatorTab); navigatorTabs.selectedSegment = 0
        navigatorTabs.setAccessibilityLabel("Navigator: Chats, Files, or Changes")
        navigatorTabs.segmentDistribution = .fillEqually
        leftSidebar.material = .sidebar; leftSidebar.blendingMode = .withinWindow; leftSidebar.state = .followsWindowActiveState
        leftSidebar.widthAnchor.constraint(equalToConstant: 250).isActive = true
        leftNavigatorStack.orientation = .vertical; leftNavigatorStack.alignment = .leading; leftNavigatorStack.spacing = 8
        leftNavigatorStack.edgeInsets = NSEdgeInsets(top: 14, left: 8, bottom: 14, right: 8)
        leftSidebar.addSubview(leftNavigatorStack)
        leftNavigatorStack.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            leftNavigatorStack.leadingAnchor.constraint(equalTo: leftSidebar.leadingAnchor),
            leftNavigatorStack.trailingAnchor.constraint(equalTo: leftSidebar.trailingAnchor),
            leftNavigatorStack.topAnchor.constraint(equalTo: leftSidebar.topAnchor),
            leftNavigatorStack.bottomAnchor.constraint(equalTo: leftSidebar.bottomAnchor)
        ])
        sidebarMenuButton.bezelStyle = .texturedRounded
        sidebarMenuButton.toolTip = "Open workspace options and all navigation features"
        sidebarMenuButton.setAccessibilityLabel("Workspace sidebar menu")
        sidebarMenuButton.widthAnchor.constraint(equalToConstant: 28).isActive = true
        let sidebarHeaderRow = stack([navigatorTabs, sidebarMenuButton], vertical: false, spacing: 6)
        leftNavigatorStack.addArrangedSubview(sidebarHeaderRow)
        sidebarHeaderRow.widthAnchor.constraint(equalTo: leftNavigatorStack.widthAnchor, constant: -16).isActive = true
        leftNavigatorStack.addArrangedSubview(conversations)
        leftNavigatorStack.addArrangedSubview(navigation)
        conversations.widthAnchor.constraint(equalTo: leftNavigatorStack.widthAnchor).isActive = true
        navigation.widthAnchor.constraint(equalTo: leftNavigatorStack.widthAnchor).isActive = true
        navigation.isHidden = true
        conversations.onDelete = { [weak self] id in self?.confirmDeleteConversation(id) }
        conversations.onNew = { [weak self] in self?.newConversation() }
        conversations.onSelect = { [weak self] id in self?.selectConversation(id) }
        conversations.onProjects = { [weak self] in self?.onProjects?() }
        conversations.onAccount = { [weak self] in self?.onAccount?() }
        conversations.onMore = { [weak self] in self?.loadConversations(next: true) }
        conversations.onRecent = { [weak self] in self?.loadConversations() }
        conversations.onItemMenu = { [weak self] item, anchor in self?.presentConversationMenu(item, from: anchor) }
        conversations.buildItemMenu = { [weak self] item in self?.buildConversationMenu(item) }
        conversations.onWorkspaceMenu = { [weak self] anchor in self?.presentSidebarWorkspaceMenu(from: anchor) }
        navigation.onDestination = { [weak self] destination in self?.navigate(destination) }
        navigation.onOpen = { [weak self] entry in self?.openEntry(entry) }
        navigation.onBack = { [weak self] in self?.parentFolder() }
        navigation.onNext = { [weak self] in self?.nextNavigationPage?() }
        navigation.onPrevious = { [weak self] in self?.previousNavigationPage?() }
        navigation.onRefresh = { [weak self] in self?.refreshNavigation() }
        navigation.onItemMenu = { [weak self] entry, anchor in self?.presentNavigationEntryMenu(entry, from: anchor) }
        navigation.buildItemMenu = { [weak self] entry in self?.buildNavigationEntryMenu(entry) }
        navigation.onWorkspaceMenu = { [weak self] anchor in self?.presentSidebarWorkspaceMenu(from: anchor) }
        configureSourceControlCallbacks()
        navigation.onFilter = { [weak self] query in
            guard let self else { return }; self.navigationQuery = query
            if self.navigation.destination == .files { self.loadDirectory(self.directory) }
            else { self.renderNavigation() }
        }

        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("transcript"))
        transcript.addTableColumn(column); transcript.headerView = nil; transcript.dataSource = self; transcript.delegate = self
        transcript.backgroundColor = .textBackgroundColor; transcript.selectionHighlightStyle = .none
        transcript.intercellSpacing = NSSize(width: 0, height: 20); transcript.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        transcript.setAccessibilityLabel("Agent conversation and tool activity")
        transcriptScroll.documentView = transcript; transcriptScroll.hasVerticalScroller = true
        transcriptScroll.beforeResize = { [weak self] following, origin in
            guard let self, self.resizeAnchor == nil else { return }
            self.resizeAnchor = (following, origin)
            DispatchQueue.main.async { [weak self] in self?.restoreTranscriptAfterResize() }
        }
        jumpButton.target = self; jumpButton.action = #selector(jumpLatest); jumpButton.isHidden = true
        jumpButton.bezelStyle = .rounded

        inspector.orientation = .vertical; inspector.alignment = .leading; inspector.spacing = 5
        inspectorTitle.font = .systemFont(ofSize: 12, weight: .semibold)
        inspectorTitle.lineBreakMode = .byTruncatingMiddle
        inspectorTitle.setContentHuggingPriority(.init(100), for: .horizontal)
        inspectorTitle.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let refreshInspect = button("", #selector(refreshInspection), symbol: "arrow.clockwise")
        refreshInspect.imagePosition = .imageOnly; refreshInspect.controlSize = .small
        refreshInspect.setAccessibilityLabel("Reload inspected content"); refreshInspect.toolTip = "Reload inspected content"
        for (control, symbol, label, action) in [
            (inspectionBack, "chevron.left", "Back (⌘[)", #selector(inspectBack)),
            (inspectionForward, "chevron.right", "Forward (⌘])", #selector(inspectForward)),
            (inspectionFind, "magnifyingglass", "Find in Current Page (⌘F)", #selector(findInInspection))
        ] {
            control.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
            control.imagePosition = .imageOnly; control.bezelStyle = .rounded; control.controlSize = .small
            control.target = self; control.action = action; control.title = ""
            control.toolTip = label; control.setAccessibilityLabel(label)
            control.setContentHuggingPriority(.required, for: .horizontal)
        }
        inspectionBack.isEnabled = false; inspectionForward.isEnabled = false
        toolbarHistory.setEnabled(false, forSegment: 0)
        toolbarHistory.setEnabled(false, forSegment: 1)
        updateJumpBar()
        backToChatButton.target = self; backToChatButton.action = #selector(closeCenterEditor); backToChatButton.bezelStyle = .rounded
        backToChatButton.controlSize = .small
        backToChatButton.toolTip = "Return to Conversation (Esc)"
        backToChatButton.setContentHuggingPriority(.required, for: .horizontal)
        saveFileButton.target = self; saveFileButton.action = #selector(saveInspectedFile); saveFileButton.bezelStyle = .rounded
        saveFileButton.controlSize = .small
        saveFileButton.bezelColor = .controlAccentColor; saveFileButton.keyEquivalent = "s"; saveFileButton.keyEquivalentModifierMask = .command
        saveFileButton.toolTip = "Save changes to file (⌘S)"; saveFileButton.isHidden = true; saveFileButton.isEnabled = false
        saveFileButton.setContentHuggingPriority(.required, for: .horizontal)
        highlightChangesButton.setButtonType(.pushOnPushOff); highlightChangesButton.bezelStyle = .rounded
        highlightChangesButton.controlSize = .small
        highlightChangesButton.image = NSImage(systemSymbolName: "highlighter", accessibilityDescription: "Recent Changes")
        highlightChangesButton.imagePosition = .imageOnly; highlightChangesButton.title = ""
        highlightChangesButton.state = .on; highlightChangesButton.target = self; highlightChangesButton.action = #selector(toggleRecentChangeHighlights)
        highlightChangesButton.toolTip = "Highlight recently added or modified lines"; highlightChangesButton.setAccessibilityLabel("Recent Changes"); highlightChangesButton.isHidden = true
        highlightChangesButton.setContentHuggingPriority(.required, for: .horizontal)
        let inspectorBar = stack([backToChatButton, inspectionBack, inspectionForward, inspectorTitle, highlightChangesButton, saveFileButton, inspectionFind, refreshInspect], spacing: 3)
        inspector.addArrangedSubview(inspectorBar)
        inspectorBar.widthAnchor.constraint(equalTo: inspector.widthAnchor).isActive = true
        breadcrumb.pathStyle = .standard; breadcrumb.controlSize = .small; breadcrumb.isEditable = false; breadcrumb.target = self; breadcrumb.action = #selector(openBreadcrumb)
        breadcrumb.setContentCompressionResistancePriority(.init(100), for: .horizontal)
        breadcrumb.setContentHuggingPriority(.init(100), for: .horizontal)
        breadcrumb.setAccessibilityLabel("Inspected file path"); breadcrumb.isHidden = true
        inspector.addArrangedSubview(breadcrumb); breadcrumb.widthAnchor.constraint(equalTo: inspector.widthAnchor).isActive = true
        diffScope.target = self; diffScope.action = #selector(changeDiffScope); diffScope.isHidden = true; diffScope.selectedSegment = 0; diffScope.controlSize = .small
        let openSCBtn = JourneyButton("Source Control…", symbol: "arrow.triangle.branch") { [weak self] in self?.showSourceControl() }
        openSCBtn.controlSize = .small; openSCBtn.bezelStyle = .rounded; openSCBtn.toolTip = "Open dedicated Source Control window (⇧⌘G)"
        diffBar = stack([diffScope, openSCBtn], spacing: 6)
        diffBar.isHidden = true
        inspector.addArrangedSubview(diffBar)
        recordedOutput.target = self; recordedOutput.action = #selector(openRecordedOutput); recordedOutput.bezelStyle = .rounded; recordedOutput.controlSize = .small; recordedOutput.isHidden = true
        relatedEvidence.target = self; relatedEvidence.action = #selector(openRelatedEvidence); relatedEvidence.controlSize = .small; relatedEvidence.isHidden = true
        relatedEvidence.setAccessibilityLabel("Related evidence for this instruction")
        relatedEvidence.toolTip = "Open activity, the previous instruction, or a recorded checkpoint"
        jumpToChangesButton.target = self; jumpToChangesButton.action = #selector(jumpToRecentChanges); jumpToChangesButton.bezelStyle = .rounded; jumpToChangesButton.controlSize = .small; jumpToChangesButton.isHidden = true
        jumpToChangesButton.toolTip = "Jump to the next recently added or modified line"
        prepareCodeReview.target = self; prepareCodeReview.action = #selector(draftCodeReview); prepareCodeReview.bezelStyle = .rounded; prepareCodeReview.controlSize = .small; prepareCodeReview.isHidden = true
        prepareCodeReview.toolTip = "Add the findings to a review draft without sending it"
        fileGuideButton.target = self; fileGuideButton.action = #selector(openFileGuide); fileGuideButton.bezelStyle = .rounded; fileGuideButton.controlSize = .small; fileGuideButton.isHidden = true
        fileGuideButton.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: "Explain This")
        fileGuideButton.imagePosition = .imageLeading
        fileGuideButton.setAccessibilityLabel("Explain This in Code Tutor")
        fileGuideButton.toolTip = "Open the 1-on-1 Code Tutor window to explore this file's architecture, meaning, and recent changes"
        let evidenceBar = stack([fileGuideButton, recordedOutput, jumpToChangesButton, relatedEvidence, prepareCodeReview], spacing: 4)
        inspector.addArrangedSubview(evidenceBar)
        outline.isHidden = true
        inspection.isEditable = false; inspection.isSelectable = true; inspection.isRichText = false
        inspection.delegate = self
        inspection.font = .monospacedSystemFont(ofSize: 12.5, weight: .regular)
        inspection.drawsBackground = true; inspection.backgroundColor = .textBackgroundColor
        inspection.textColor = .labelColor
        inspection.textContainerInset = NSSize(width: 14, height: 12)
        inspection.isAutomaticLinkDetectionEnabled = false
        inspection.usesFindBar = true; inspection.isIncrementalSearchingEnabled = true
        inspection.minSize = NSSize(width: 0, height: 0)
        inspection.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        inspection.isVerticallyResizable = true
        inspection.isHorizontallyResizable = false
        inspection.autoresizingMask = [.width]
        inspection.textContainer?.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        inspection.textContainer?.widthTracksTextView = true
        inspection.setAccessibilityLabel("Read-only file, diff or recorded evidence")
        inspectionScroll.documentView = inspection
        inspectionScroll.hasVerticalScroller = true
        inspectionScroll.borderType = .bezelBorder
        inspectionScroll.drawsBackground = true; inspectionScroll.backgroundColor = .textBackgroundColor
        inspectionScroll.contentView.postsBoundsChangedNotifications = true
        viewportObserver = NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: inspectionScroll.contentView, queue: .main) { [weak self] _ in self?.scheduleViewportSave() }
        inspectionScroll.autohidesScrollers = true
        inspectionScroll.setContentHuggingPriority(.init(1), for: .vertical)
        inspectionScroll.setContentCompressionResistancePriority(.init(1), for: .vertical)
        inspector.addArrangedSubview(inspectionScroll)
        documentView.isHidden = true
        documentView.onChange = { [weak self] in self?.scheduleViewportSave() }
        inspector.addArrangedSubview(documentView)
        documentView.widthAnchor.constraint(equalTo: inspector.widthAnchor).isActive = true
        documentView.setContentHuggingPriority(.init(1), for: .vertical); documentView.setContentCompressionResistancePriority(.init(1), for: .vertical)
        moreButton.target = self; moreButton.action = #selector(loadNextPage); moreButton.bezelStyle = .rounded; moreButton.isHidden = true
        previousButton.target = self; previousButton.action = #selector(loadPreviousPage); previousButton.bezelStyle = .rounded; previousButton.isEnabled = false
        pageLabel.font = .systemFont(ofSize: 10); pageLabel.textColor = .secondaryLabelColor; pageLabel.lineBreakMode = .byTruncatingTail
        revealButton.target = self; revealButton.action = #selector(revealFile); revealButton.bezelStyle = .rounded; revealButton.isHidden = true
        revealButton.title = "Reveal"; revealButton.toolTip = "Reveal in Finder"; revealButton.setAccessibilityLabel("Reveal in Finder")
        for control in [previousButton, moreButton, revealButton] { control.setContentHuggingPriority(.required, for: .horizontal) }
        pageLabel.setContentHuggingPriority(.init(100), for: .horizontal)
        pageLabel.setContentCompressionResistancePriority(.init(100), for: .horizontal)
        let paging = stack([previousButton, moreButton, revealButton, pageLabel], spacing: 6)
        inspector.addArrangedSubview(paging); paging.widthAnchor.constraint(equalTo: inspector.widthAnchor).isActive = true
        inspector.isHidden = true
        inspectionScroll.widthAnchor.constraint(equalTo: inspector.widthAnchor).isActive = true
        transcriptScroll.widthAnchor.constraint(greaterThanOrEqualToConstant: 270).isActive = true

        turnScrubber.onSelectTurn = { [weak self] rowIndex in
            guard let self, self.rows.indices.contains(rowIndex) else { return }
            self.transcript.scrollRowToVisible(rowIndex)
            self.jumpButton.isHidden = self.runs.isEmpty || self.transcriptScroll.documentVisibleRect.maxY >= self.transcript.bounds.height - 35
        }
        let transcriptArea = stack([turnScrubber, transcriptScroll], vertical: false, spacing: 6)
        transcriptScroll.setContentHuggingPriority(.init(1), for: .horizontal)

        surfaces.selectedSegment = 0; surfaces.target = self; surfaces.action = #selector(switchSurface); surfaces.isHidden = true
        let transcriptNavigation = stack([NSView(), jumpButton], spacing: 8)
        transcriptNavigation.heightAnchor.constraint(equalToConstant: 28).isActive = true
        work = stack([transcriptArea, transcriptNavigation], vertical: true, spacing: 0)
        transcriptArea.widthAnchor.constraint(equalTo: work.widthAnchor).isActive = true
        transcriptNavigation.widthAnchor.constraint(equalTo: work.widthAnchor).isActive = true

        approval.orientation = .vertical; approval.alignment = .leading; approval.spacing = 6; approval.isHidden = true
        let approvalTitle = NSTextField(labelWithString: "Approval required")
        approvalTitle.font = .systemFont(ofSize: 13, weight: .semibold)
        approval.addArrangedSubview(approvalTitle)
        approvalText.isEditable = false; approvalText.isSelectable = true; approvalText.isRichText = false
        approvalText.font = .systemFont(ofSize: 12)
        approvalText.setAccessibilityLabel("Operation awaiting your review")
        let approvalScroll = NSScrollView(); approvalScroll.documentView = approvalText; approvalScroll.hasVerticalScroller = true
        approvalText.isVerticallyResizable = true; approvalText.autoresizingMask = [.width]
        approval.addArrangedSubview(approvalScroll)
        approvalScroll.heightAnchor.constraint(equalToConstant: 42).isActive = true
        approvalScroll.widthAnchor.constraint(equalTo: approval.widthAnchor).isActive = true
        reviewApprovalButton.target = self; reviewApprovalButton.action = #selector(showApprovalReview); reviewApprovalButton.bezelStyle = .rounded
        reviewApprovalButton.toolTip = "Review the full operation before deciding (⌘5)"
        denyButton.target = self; denyButton.action = #selector(deny); denyButton.bezelStyle = .rounded
        denyButton.toolTip = "Deny this operation"
        allowSessionButton.target = self; allowSessionButton.action = #selector(allowForSession); allowSessionButton.bezelStyle = .rounded
        allowSessionButton.isEnabled = false
        allowSessionButton.toolTip = "Allow this operation and remember approval for this tool during the session"
        allowButton.target = self; allowButton.action = #selector(allowOnce); allowButton.bezelStyle = .rounded
        allowButton.bezelColor = .controlAccentColor
        allowButton.isEnabled = false
        allowButton.toolTip = "Allow this operation once without opening full review"
        denyButton.isEnabled = false
        approval.addArrangedSubview(stack([denyButton, reviewApprovalButton, allowSessionButton, allowButton]))

        composer.font = .systemFont(ofSize: 14); composer.isRichText = false; composer.delegate = self
        composer.isAutomaticQuoteSubstitutionEnabled = false; composer.isAutomaticDashSubstitutionEnabled = false
        composer.textContainerInset = NSSize(width: 0, height: 3); composer.drawsBackground = false
        composer.setAccessibilityLabel("Instruction to MEOWACC")
        composer.submit = { [weak self] in self?.submit() }
        composer.onStepPosture = { [weak self] in self?.stepPosture() }
        composer.onTextGeometryInvalidated = { [weak self] in self?.updateComposerLayout(animated: true) }
        composer.onFileDropped = { [weak self] url in
            guard let self else { return }
            let size = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.int64Value ?? 0
            if size > 20 * 1024 * 1024 {
                self.showNotice("Attachments are limited to 20MB. Choose a smaller file.")
                return
            }
            self.attachmentBar.add(url: url)
            self.saveDraft()
        }
        attachmentBar.onChange = { [weak self] in self?.saveDraft() }
        let composerScroll = NSScrollView(); composerScroll.documentView = composer; composerScroll.hasVerticalScroller = true
        composerScroll.borderType = .noBorder
        let heightConstraint = composerScroll.heightAnchor.constraint(equalToConstant: 26)
        heightConstraint.priority = .defaultHigh; heightConstraint.isActive = true
        composerHeightConstraint = heightConstraint
        let composerBody = stack([attachmentBar, composerScroll], vertical: true, spacing: 6)
        attachmentBar.widthAnchor.constraint(equalTo: composerBody.widthAnchor).isActive = true
        composerScroll.widthAnchor.constraint(equalTo: composerBody.widthAnchor).isActive = true

        let composerBottomBar = NSStackView()
        composerBottomBar.orientation = .horizontal; composerBottomBar.alignment = .centerY; composerBottomBar.spacing = 8
        composerBottomBar.translatesAutoresizingMaskIntoConstraints = false
        status.setContentHuggingPriority(.init(1), for: .horizontal); status.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        composerBottomBar.addArrangedSubview(status)
        composerBottomBar.addArrangedSubview(dictationPill)
        dictationSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        dictationSpacer.isHidden = true
        composerBottomBar.addArrangedSubview(dictationSpacer)
        queueButton.target = self; queueButton.action = #selector(showQueue); queueButton.bezelStyle = .rounded
        queueButton.toolTip = "Review, edit, or remove queued instructions (⌘4)"
        queueButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        composerBottomBar.addArrangedSubview(queueButton)
        queuePopover.behavior = .transient; queuePopover.contentViewController = queueContent
        queueContent.onRemove = { [weak self] in self?.removeQueued($0) }
        queueContent.onEdit = { [weak self] in self?.editQueued($0) }
        sendButton.target = self; sendButton.action = #selector(submit); sendButton.bezelStyle = .rounded
        sendButton.bezelColor = .controlAccentColor; sendButton.keyEquivalent = "\r"
        sendButton.setAccessibilityLabel("Send instruction to MEOWACC")
        stopSendButton.target = self; stopSendButton.action = #selector(stopAndSend); stopSendButton.bezelStyle = .rounded; stopSendButton.isHidden = true
        setupVoiceDictation()
        [micButton, stopSendButton, stopButton, sendButton].forEach(composerBottomBar.addArrangedSubview)
        for control in [queueButton, micButton, stopSendButton, stopButton, sendButton] { control.setContentHuggingPriority(.required, for: .horizontal) }

        [composerBody, composerBottomBar].forEach(composerSurface.addArrangedSubview)
        composerSurface.orientation = .vertical; composerSurface.alignment = .leading; composerSurface.spacing = 4
        composerSurface.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        composerSurface.wantsLayer = true; composerSurface.layer?.cornerRadius = 8
        composerSurface.layer?.borderWidth = 1; composerSurface.layer?.borderColor = NSColor.separatorColor.cgColor
        composerSurface.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
        composerBody.widthAnchor.constraint(equalTo: composerSurface.widthAnchor, constant: -20).isActive = true
        composerBottomBar.widthAnchor.constraint(equalTo: composerSurface.widthAnchor, constant: -20).isActive = true
        updateComposerLayout(animated: false)

        let dismissNotice = button("", #selector(dismissNotice), symbol: "xmark")
        dismissNotice.bezelStyle = .inline; dismissNotice.toolTip = "Dismiss notice"
        dismissNotice.widthAnchor.constraint(equalToConstant: 16).isActive = true
        dismissNotice.heightAnchor.constraint(equalToConstant: 16).isActive = true
        noticeBar.orientation = .horizontal; noticeBar.alignment = .centerY; noticeBar.spacing = 8
        noticeBar.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        noticeBar.wantsLayer = true; noticeBar.layer?.cornerRadius = 6
        noticeBar.layer?.backgroundColor = NSColor.systemOrange.withAlphaComponent(0.12).cgColor
        notice.font = .systemFont(ofSize: 12); notice.textColor = .labelColor
        notice.setContentHuggingPriority(.init(1), for: .horizontal)
        reconnectButton.target = self; reconnectButton.action = #selector(reconnect); reconnectButton.bezelStyle = .rounded; reconnectButton.isHidden = true
        [notice, dictationPrivacyButton, reconnectButton, dismissNotice].forEach(noticeBar.addArrangedSubview)
        noticeBar.isHidden = true

        modelButton.target = self; modelButton.action = #selector(showModels); modelButton.bezelStyle = .rounded
        modelButton.setAccessibilityLabel("Choose model and provider")
        modelButton.image = NSImage(systemSymbolName: "chevron.down", accessibilityDescription: nil); modelButton.imagePosition = .imageTrailing
        modelButton.setContentHuggingPriority(.required, for: .horizontal)
        modelButton.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        modelButton.cell?.lineBreakMode = .byTruncatingMiddle

        checkpointsButton.target = self; checkpointsButton.action = #selector(showCheckpoints); checkpointsButton.bezelStyle = .rounded
        checkpointsButton.image = NSImage(systemSymbolName: "clock.arrow.circlepath", accessibilityDescription: nil); checkpointsButton.imagePosition = .imageLeading
        checkpointsButton.toolTip = "Restore project files before or after a message"
        chatTitle.maximumNumberOfLines = 1; chatTitle.lineBreakMode = .byTruncatingTail
        chatState.maximumNumberOfLines = 1; chatState.lineBreakMode = .byTruncatingTail
        reasoningPicker.request = { [weak self] method, params, completion in
            guard let self else { completion(.failure(BridgeError.message("Workspace closed."))); return }
            self.client.request(method, params: params, completion: completion)
        }
        reasoningPicker.canApply = { [weak self] in
            guard let self else { return false }
            return self.canRequestRecovery && self.stopThenSend == nil && self.window?.attachedSheet == nil
        }
        reasoningPicker.onSelection = { [weak self] data in
            if let selection = WorkspaceModelSelection(data) { self?.updateModel(selection) }
            self?.modelPicker?.receive(data)
        }
        reasoningPicker.onPending = { [weak self] in self?.updateStatus() }
        reasoningPicker.onError = { [weak self] in self?.showNotice($0) }
        postureButton.target = self; postureButton.action = #selector(stepPosture); postureButton.bezelStyle = .rounded
        postureButton.setContentHuggingPriority(.required, for: .horizontal)
        postureButton.setContentCompressionResistancePriority(.init(500), for: .horizontal)
        refreshPostureControl()
        receiptBar.onOpenChanges = { [weak self] in self?.showChanges() }
        receiptBar.onOpenReceipts = { [weak self] in self?.showTurnReceipts() }
        receiptBar.onUndoTurn = { [weak self] in self?.undoLastTurn() }
        activeModelLabel.maximumNumberOfLines = 1; activeModelLabel.lineBreakMode = .byTruncatingMiddle
        activeModelLabel.setContentHuggingPriority(.init(1), for: .horizontal)
        activeModelLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        modelButton.controlSize = .small
        planPillButton.target = self
        planPillButton.action = #selector(openWorkspaceBilling)
        planPillButton.bezelStyle = .rounded
        planPillButton.controlSize = .small
        planPillButton.identifier = .init("workspace.planPill")
        planPillButton.setContentHuggingPriority(.required, for: .horizontal)
        planPillButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        refreshPlanPillControl()
        let modelBar = stack([modelButton, activeModelLabel, planPillButton], spacing: 8)
        modelButton.widthAnchor.constraint(lessThanOrEqualTo: modelBar.widthAnchor, multiplier: 0.45).isActive = true
        modelButton.widthAnchor.constraint(lessThanOrEqualToConstant: 240).isActive = true
        modelButton.widthAnchor.constraint(greaterThanOrEqualToConstant: 80).isActive = true
        chatChromeViews = [companionStrip, composerSurface, modelBar]
        let center = stack([surfaces, companionStrip, work, centerPreview, centerChessView, inspector, approval, noticeBar, receiptBar, composerSurface, modelBar], vertical: true, spacing: 8)
        center.setContentHuggingPriority(.init(1), for: .horizontal)
        work.setContentHuggingPriority(.init(1), for: .vertical)
        inspector.setContentHuggingPriority(.init(1), for: .vertical)
        centerPreview.isHidden = true
        centerPreview.setContentHuggingPriority(.init(1), for: .vertical)
        centerChessView.isHidden = true
        centerChessView.setContentHuggingPriority(.init(1), for: .vertical)
        center.edgeInsets = NSEdgeInsets(top: 12, left: 20, bottom: 14, right: 20)
        for view in [companionStrip, work, centerPreview, centerChessView, inspector, approval, noticeBar, receiptBar, composerSurface, modelBar] { view.widthAnchor.constraint(equalTo: center.widthAnchor, constant: -40).isActive = true }
        setupCompanionEcosystem()
        work.heightAnchor.constraint(greaterThanOrEqualToConstant: 60).isActive = true
        buildContextPanel()
        contextWidth = contextPanel.widthAnchor.constraint(equalToConstant: 350); contextWidth?.isActive = true
        contextSeparator.widthAnchor.constraint(equalToConstant: 1).isActive = true
        let body = stack([leftSidebar, center, contextSeparator, contextPanel], spacing: 0)
        body.alignment = .top
        center.heightAnchor.constraint(equalTo: body.heightAnchor).isActive = true
        leftSidebar.heightAnchor.constraint(equalTo: body.heightAnchor).isActive = true
        conversations.heightAnchor.constraint(equalTo: leftNavigatorStack.heightAnchor, constant: -44).isActive = true
        navigation.heightAnchor.constraint(equalTo: leftNavigatorStack.heightAnchor, constant: -44).isActive = true
        contextPanel.heightAnchor.constraint(equalTo: body.heightAnchor).isActive = true
        contextSeparator.heightAnchor.constraint(equalTo: body.heightAnchor).isActive = true
        let root = stack([body], vertical: true, spacing: 0)
        content.addSubview(root)
        NSLayoutConstraint.activate([root.leadingAnchor.constraint(equalTo: content.leadingAnchor), root.trailingAnchor.constraint(equalTo: content.trailingAnchor), root.topAnchor.constraint(equalTo: content.topAnchor), root.bottomAnchor.constraint(equalTo: content.bottomAnchor), body.widthAnchor.constraint(equalTo: root.widthAnchor)])
        rows = [welcomeRow]
        transcript.reloadData()
        adapt(); updateWalkthrough()
    }
}
