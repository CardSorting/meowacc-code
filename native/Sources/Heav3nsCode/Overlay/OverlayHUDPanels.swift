// [LAYER: UI]
import AppKit
import Foundation

/// Secondary HUD tabs decomposed out of `OverlayHUDContentView` for clean Tier-1 modularity:
/// Vision (Live SCStream Feed + AX Tree + SoM) and Safety (TCC + Zero-Trust Privacy Shield).
/// Settings tab lives in `OverlayHUDPanels+Settings.swift`.
extension OverlayHUDContentView {
    func buildVisionTab() {
        visionSummaryLabel.font = NSFont.systemFont(ofSize: 12.5, weight: .medium)
        visionSummaryLabel.textColor = .labelColor

        liveStreamButton.bezelStyle = .rounded
        liveStreamButton.controlSize = .small
        liveStreamButton.setButtonType(.pushOnPushOff)
        liveStreamButton.image = NSImage(systemSymbolName: "video.fill", accessibilityDescription: "Live Screen Feed")
        liveStreamButton.imagePosition = .imageLeading
        liveStreamButton.target = self
        liveStreamButton.action = #selector(handleLiveStreamToggle)

        recordButton.bezelStyle = .rounded
        recordButton.controlSize = .small
        recordButton.setButtonType(.pushOnPushOff)
        recordButton.image = NSImage(systemSymbolName: "record.circle", accessibilityDescription: "Record Screen with FFmpeg")
        recordButton.imagePosition = .imageLeading
        recordButton.target = self
        recordButton.action = #selector(handleRecordToggle)

        let ffmpegShotBtn = NSButton(title: "FFmpeg Shot", target: self, action: #selector(handleFfmpegShot))
        ffmpegShotBtn.bezelStyle = .rounded; ffmpegShotBtn.controlSize = .small

        let observeBtn = NSButton(title: "Observe", target: self, action: #selector(handleObserveNow))
        observeBtn.bezelStyle = .rounded; observeBtn.controlSize = .small
        let clearAnnBtn = NSButton(title: "Clear", target: self, action: #selector(handleClearAnnotations))
        clearAnnBtn.bezelStyle = .rounded; clearAnnBtn.controlSize = .small
        let undoBtn = NSButton(title: "Undo", target: self, action: #selector(handleUndo))
        undoBtn.bezelStyle = .rounded; undoBtn.controlSize = .small
        somToggle.target = self
        somToggle.action = #selector(handleSomToggle)

        visionSearchField.placeholderString = "Filter AX elements by role, label, or #SoM…"
        visionSearchField.controlSize = .small
        visionSearchField.target = self
        visionSearchField.action = #selector(handleVisionSearchChanged)

        let spotlightBtn = NSButton(title: "Spotlight Match", target: self, action: #selector(handleSpotlightTopVisionMatch))
        spotlightBtn.bezelStyle = .rounded; spotlightBtn.controlSize = .small
        let copyTokBtn = NSButton(title: "Copy Token", target: self, action: #selector(handleCopyTopVisionToken))
        copyTokBtn.bezelStyle = .rounded; copyTokBtn.controlSize = .small
        let filterRow = NSStackView(views: [visionSearchField, spotlightBtn, copyTokBtn])
        filterRow.orientation = .horizontal; filterRow.alignment = .centerY; filterRow.spacing = 6

        let toolbar = NSStackView(views: [liveStreamButton, recordButton, ffmpegShotBtn, observeBtn, clearAnnBtn, undoBtn])
        toolbar.orientation = .horizontal
        toolbar.spacing = 6

        visionScreenshotView.imageScaling = .scaleProportionallyUpOrDown
        visionScreenshotView.wantsLayer = true
        visionScreenshotView.layer?.cornerRadius = 8
        visionScreenshotView.layer?.borderWidth = 1
        visionScreenshotView.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.35).cgColor
        visionScreenshotView.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.15).cgColor
        visionScreenshotView.translatesAutoresizingMaskIntoConstraints = false
        visionScreenshotView.heightAnchor.constraint(equalToConstant: 112).isActive = true
        visionScreenshotView.isHidden = true

        visionListText.isEditable = false
        visionListText.drawsBackground = false
        visionListText.font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
        visionListText.textColor = .secondaryLabelColor
        let scroll = NSScrollView()
        scroll.documentView = visionListText
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .bezelBorder

        let stack = NSStackView(views: [visionSummaryLabel, toolbar, somToggle, filterRow, visionScreenshotView, scroll])
        stack.orientation = .vertical; stack.alignment = .leading; stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        visionView.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: visionView.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: visionView.trailingAnchor),
            stack.topAnchor.constraint(equalTo: visionView.topAnchor),
            stack.bottomAnchor.constraint(equalTo: visionView.bottomAnchor),
            filterRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            visionScreenshotView.widthAnchor.constraint(equalTo: stack.widthAnchor),
            scroll.widthAnchor.constraint(equalTo: stack.widthAnchor)
        ])
    }

    func buildSafetyTab() {
        let rows: [(key: String, title: String)] = [
            ("accessibility", "Accessibility (Click, Type, AX Tree)"),
            ("input_monitoring", "Input Monitoring (Human Override & Keys)"),
            ("screen", "Screen Recording (Visual Grounding)"),
            ("microphone", "Microphone (Hands-Free Voice)"),
            ("speech", "Speech Recognition (Dictation)")
        ]
        var views = [NSView]()
        for item in rows {
            let nameLbl = NSTextField(labelWithString: item.title)
            nameLbl.font = NSFont.systemFont(ofSize: 12)
            let statusLbl = NSTextField(labelWithString: "Checking…")
            statusLbl.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
            permLabels[item.key] = statusLbl
            let openBtn = NSButton(title: "Grant…", target: self, action: #selector(handleOpenPerm(_:)))
            openBtn.identifier = NSUserInterfaceItemIdentifier(item.key)
            openBtn.bezelStyle = .rounded; openBtn.controlSize = .small
            let spacer = NSView(); spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
            let row = NSStackView(views: [nameLbl, spacer, statusLbl, openBtn])
            row.orientation = .horizontal; row.alignment = .centerY; row.spacing = 8
            views.append(row)
        }

        let enableAllBtn = NSButton(title: "Enable Desktop Permissions", target: self, action: #selector(handleOpenPerm(_:)))
        enableAllBtn.identifier = NSUserInterfaceItemIdentifier("enable_all_desktop")
        enableAllBtn.bezelStyle = .rounded; enableAllBtn.controlSize = .small
        enableAllBtn.contentTintColor = .controlAccentColor
        let revealAppBtn = NSButton(title: "Reveal App in Finder", target: self, action: #selector(handleOpenPerm(_:)))
        revealAppBtn.identifier = NSUserInterfaceItemIdentifier("reveal_app")
        revealAppBtn.bezelStyle = .rounded; revealAppBtn.controlSize = .small
        let optInRow = NSStackView(views: [enableAllBtn, revealAppBtn])
        optInRow.orientation = .horizontal; optInRow.spacing = 6
        views.append(optInRow)

        let zeroTccNote = NSTextField(labelWithString: "Chrome CDP web automation works with 0 macOS permissions; grant above for native macOS apps.")
        zeroTccNote.font = NSFont.systemFont(ofSize: 10.5)
        zeroTccNote.textColor = .secondaryLabelColor
        zeroTccNote.lineBreakMode = .byWordWrapping
        zeroTccNote.maximumNumberOfLines = 2
        views.append(zeroTccNote)

        let refreshBtn = NSButton(title: "Refresh Status", target: self, action: #selector(handleRefreshPerms))
        refreshBtn.bezelStyle = .rounded; refreshBtn.controlSize = .small
        let shieldFrontBtn = NSButton(title: "+ Shield App", target: self, action: #selector(handleShieldFrontApp))
        shieldFrontBtn.bezelStyle = .rounded; shieldFrontBtn.controlSize = .small
        shieldedAppPopup.controlSize = .small
        let removeShieldBtn = NSButton(title: "Remove", target: self, action: #selector(handleRemoveSelectedShieldApp))
        removeShieldBtn.bezelStyle = .rounded; removeShieldBtn.controlSize = .small
        let copyAuditBtn = NSButton(title: "Copy Audit", target: self, action: #selector(handleCopyAuditTrace))
        copyAuditBtn.bezelStyle = .rounded; copyAuditBtn.controlSize = .small
        let actionRow = NSStackView(views: [refreshBtn, shieldFrontBtn, shieldedAppPopup, removeShieldBtn, copyAuditBtn])
        actionRow.orientation = .horizontal; actionRow.spacing = 6
        views.append(actionRow)

        let sep = NSBox(); sep.boxType = .separator
        views.append(sep)

        hs27GuardLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .medium)
        hs27GuardLabel.textColor = .systemGreen
        views.append(hs27GuardLabel)

        deliveryModePopup.controlSize = .small
        deliveryModePopup.removeAllItems()
        for m in CuaDeliveryMode.allCases { deliveryModePopup.addItem(withTitle: m.label) }
        deliveryModePopup.target = self
        deliveryModePopup.action = #selector(handleDeliveryModeChanged)

        cursorMotionPopup.controlSize = .small
        cursorMotionPopup.removeAllItems()
        for s in CuaMotionStyle.allCases { cursorMotionPopup.addItem(withTitle: s.label) }
        cursorMotionPopup.target = self
        cursorMotionPopup.action = #selector(handleCursorMotionChanged)

        focusScreenModePopup.controlSize = .small
        focusScreenModePopup.removeAllItems()
        for m in OverlayFocusScreenMode.allCases { focusScreenModePopup.addItem(withTitle: m.title) }
        focusScreenModePopup.target = self
        focusScreenModePopup.action = #selector(handleFocusScreenModeChanged)

        let deliveryLbl = NSTextField(labelWithString: "Delivery:")
        deliveryLbl.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
        let motionLbl = NSTextField(labelWithString: "Cursor:")
        motionLbl.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
        let focusLbl = NSTextField(labelWithString: "Focus:")
        focusLbl.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
        let cuaModeRow = NSStackView(views: [deliveryLbl, deliveryModePopup, motionLbl, cursorMotionPopup, focusLbl, focusScreenModePopup])
        cuaModeRow.orientation = .horizontal; cuaModeRow.alignment = .centerY; cuaModeRow.spacing = 6
        views.append(cuaModeRow)

        autoOverrideCheck.target = self; autoOverrideCheck.action = #selector(handleAutoOverrideToggle)
        sensitiveGuardCheck.target = self; sensitiveGuardCheck.action = #selector(handleSensitiveGuardToggle)
        reticleCheck.target = self; reticleCheck.action = #selector(handleReticleToggle)
        autoShowExternalCheck.target = self; autoShowExternalCheck.action = #selector(handleAutoShowExternalToggle)
        privacyShieldCheck.target = self; privacyShieldCheck.action = #selector(handlePrivacyShieldToggle)
        views.append(contentsOf: [autoOverrideCheck, sensitiveGuardCheck, reticleCheck, autoShowExternalCheck, privacyShieldCheck])

        shieldedAppsLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        shieldedAppsLabel.textColor = .secondaryLabelColor
        shieldedAppsLabel.lineBreakMode = .byTruncatingTail
        shieldedAppsLabel.maximumNumberOfLines = 2
        views.append(shieldedAppsLabel)

        storageSummaryLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        storageSummaryLabel.textColor = .secondaryLabelColor
        let compactBtn = NSButton(title: "Compact WAL", target: self, action: #selector(handleStorageCompact))
        compactBtn.bezelStyle = .rounded; compactBtn.controlSize = .mini
        let pruneBtn = NSButton(title: "Prune Quota", target: self, action: #selector(handleStoragePrune))
        pruneBtn.bezelStyle = .rounded; pruneBtn.controlSize = .mini
        let storageRow = NSStackView(views: [storageSummaryLabel, compactBtn, pruneBtn])
        storageRow.orientation = .horizontal; storageRow.alignment = .centerY; storageRow.spacing = 6
        views.append(storageRow)

        queueSummaryLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
        queueSummaryLabel.textColor = .secondaryLabelColor
        queueSummaryLabel.maximumNumberOfLines = 3
        let auditQBtn = NSButton(title: "Audit & Heal", target: self, action: #selector(handleQueueAudit))
        auditQBtn.bezelStyle = .rounded; auditQBtn.controlSize = .mini
        let retryQBtn = NSButton(title: "Retry DLQ", target: self, action: #selector(handleQueueRetryFailed))
        retryQBtn.bezelStyle = .rounded; retryQBtn.controlSize = .mini
        let queueRow = NSStackView(views: [queueSummaryLabel, auditQBtn, retryQBtn])
        queueRow.orientation = .horizontal; queueRow.alignment = .centerY; queueRow.spacing = 6
        views.append(queueRow)
        views.append(makeResilienceActionRow())

        let shortcuts = NSTextField(labelWithString: "Shortcuts: ⌥Space Overlay · ⌥V Voice · ⌘1–4 Tabs · ⌘K Composer · ⌘M Mode · Esc/⌘W Collapse · Esc×2 Stop")
        shortcuts.font = NSFont.systemFont(ofSize: 11)
        shortcuts.textColor = .tertiaryLabelColor
        views.append(shortcuts)

        let stack = NSStackView(views: views)
        stack.orientation = .vertical; stack.alignment = .leading; stack.spacing = 7
        stack.edgeInsets = NSEdgeInsets(top: 2, left: 0, bottom: 8, right: 6)
        stack.translatesAutoresizingMaskIntoConstraints = false

        let doc = FlippedDocumentView()
        doc.translatesAutoresizingMaskIntoConstraints = false
        doc.addSubview(stack)
        let scroll = NSScrollView()
        scroll.documentView = doc
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.translatesAutoresizingMaskIntoConstraints = false
        safetyView.addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: safetyView.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: safetyView.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: safetyView.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: safetyView.bottomAnchor),
            doc.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor),
            stack.leadingAnchor.constraint(equalTo: doc.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: doc.trailingAnchor),
            stack.topAnchor.constraint(equalTo: doc.topAnchor),
            stack.bottomAnchor.constraint(equalTo: doc.bottomAnchor),
            sep.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -6)
        ])
        for v in views.prefix(5) {
            v.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -6).isActive = true
        }
    }

    func applySecondaryTabs(state: OverlayStateStore) {
        // Vision tab
        liveStreamButton.state = state.isLiveScreenStreaming ? .on : .off
        liveStreamButton.title = state.isLiveScreenStreaming ? "Live · \(state.liveStreamFps) FPS" : "Live Feed"
        recordButton.state = state.isRecordingScreen ? .on : .off
        recordButton.title = state.isRecordingScreen ? "Stop Rec" : "Rec MP4"
        recordButton.contentTintColor = state.isRecordingScreen ? .systemRed : nil
        somToggle.state = state.showSomBadges ? .on : .off
        if let shot = state.latestScreenshot {
            let sid = ObjectIdentifier(shot)
            if sid != lastVisionScreenshotId {
                lastVisionScreenshotId = sid
                visionScreenshotView.image = shot
            }
            visionScreenshotView.isHidden = false
        } else {
            lastVisionScreenshotId = nil
            visionScreenshotView.isHidden = true
        }
        if let scene = state.latestScene {
            let filterNeedle = state.visionSearchFilter.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            let sceneSig = "\(scene.appName)|\(scene.windowTitle)|\(scene.elements.count)|\(scene.elements.first?.id ?? "")|\(scene.elements.last?.id ?? "")|\(state.latestSnapshotId ?? "")|\(state.latestUiTreeRevision)|\(filterNeedle)"
            if sceneSig != lastVisionSceneSignature {
                lastVisionSceneSignature = sceneSig
                let snapPrefix = state.latestSnapshotId ?? "s00000001"
                let snapTag = state.latestSnapshotId.map { " · \($0) Rev #\(state.latestUiTreeRevision)" } ?? ""
                let indexed = scene.elements.enumerated().map { (token: "\(snapPrefix):\($0.offset)", element: $0.element) }
                let filtered = filterNeedle.isEmpty
                    ? indexed
                    : indexed.filter { item in
                        let el = item.element
                        return el.label.lowercased().contains(filterNeedle)
                            || el.role.lowercased().contains(filterNeedle)
                            || el.id.lowercased().contains(filterNeedle)
                            || item.token.lowercased().contains(filterNeedle)
                            || "#\(el.somId)" == filterNeedle
                    }
                lastFilteredVisionElements = filtered
                visionSummaryLabel.stringValue = "\(scene.appName) — \"\(scene.windowTitle)\" · \(Int(scene.resolution.width))×\(Int(scene.resolution.height)) · \(filtered.count)/\(scene.elements.count) AX\(snapTag)"
                let lines = filtered.prefix(60).map { item -> String in
                    let el = item.element
                    let r = el.bounds
                    let secure = el.isSecureField ? " [SECURE]" : ""
                    let paddedRole = el.role.padding(toLength: 16, withPad: " ", startingAt: 0)
                    let label = el.label.isEmpty ? el.id : el.label
                    return "#\(el.somId) [\(item.token)] \(paddedRole) (\(Int(r.origin.x)),\(Int(r.origin.y)) \(Int(r.width))×\(Int(r.height))) \(label)\(secure)"
                }
                visionListText.string = lines.isEmpty
                    ? (filterNeedle.isEmpty ? "No Accessibility elements observed yet. Grant Accessibility access in Safety tab." : "No AX elements match '\(state.visionSearchFilter)'.")
                    : lines.joined(separator: "\n")
            }
        }

        // Safety tab
        hs27GuardLabel.stringValue = state.hs27SelfClickGuardSummary
        if let dmIdx = CuaDeliveryMode.allCases.firstIndex(of: state.deliveryMode) {
            deliveryModePopup.selectItem(at: dmIdx)
        }
        if let cmIdx = CuaMotionStyle.allCases.firstIndex(of: state.cursorMotionStyle) {
            cursorMotionPopup.selectItem(at: cmIdx)
        }
        if let fmIdx = OverlayFocusScreenMode.allCases.firstIndex(of: state.focusScreenMode) {
            focusScreenModePopup.selectItem(at: fmIdx)
        }
        updatePermLabel("accessibility", status: state.permissions.accessibility)
        updatePermLabel("input_monitoring", status: state.permissions.inputMonitoring)
        updatePermLabel("screen", status: state.permissions.screenRecording)
        updatePermLabel("microphone", status: state.permissions.microphone)
        updatePermLabel("speech", status: state.permissions.speechRecognition)
        autoOverrideCheck.state = state.autoHumanOverrideEnabled ? .on : .off
        sensitiveGuardCheck.state = state.sensitiveSurfaceGuardEnabled ? .on : .off
        reticleCheck.state = state.reticleEnabled ? .on : .off
        autoShowExternalCheck.state = state.autoShowOnExternalPresence ? .on : .off
        privacyShieldCheck.state = state.privacyShieldEnabled ? .on : .off
        shieldedAppsLabel.stringValue = state.privacyShieldEnabled
            ? "OS-Excluded Apps: \(state.shieldedApps.joined(separator: ", "))"
            : "Zero-Trust Privacy Shield paused (only HEAV3NS-OVER itself is excluded)."
        let existingTitles = (0..<shieldedAppPopup.numberOfItems).compactMap { shieldedAppPopup.itemTitle(at: $0) }
        if existingTitles != state.shieldedApps {
            shieldedAppPopup.removeAllItems()
            if state.shieldedApps.isEmpty {
                shieldedAppPopup.addItem(withTitle: "(None)")
            } else {
                shieldedAppPopup.addItems(withTitles: state.shieldedApps)
            }
        }
        storageSummaryLabel.stringValue = state.storageSummary
        queueSummaryLabel.stringValue = "\(state.queueSummary)\n\(state.resilienceSummary)\n\(state.cuaSessionSummary)"

        // Settings tab (delegated to OverlayHUDPanels+Settings.swift)
        applySettingsTab(state: state)

        let shieldTag = state.privacyShieldEnabled ? "Shield:\(state.shieldedApps.count)" : "Shield:Off"
        let bridgeStatus = state.isRuntimeConnected ? (state.isLiveScreenStreaming ? "Live \(state.liveStreamFps) FPS" : "Bridge Live") : "Connecting…"
        telemetryFooter.stringValue = "\(state.activeModel) · \(state.speedTier.title) · \(shieldTag) · \(state.cuaFooterBadge) · \(bridgeStatus) · /help"
        telemetryFooter.toolTip = "\(state.cuaSessionSummary)\nType /help, /context, /reconcile, or /finalize in the omnibar."
    }

    private func updatePermLabel(_ key: String, status: PermissionStatus) {
        guard let lbl = permLabels[key] else { return }
        lbl.stringValue = status.displayLabel
        lbl.textColor = status == .granted ? .systemGreen : .systemOrange
    }

    // MARK: - Vision & Safety Actions
    @objc func handleLiveStreamToggle() { onToggleLiveStream?(liveStreamButton.state == .on) }
    @objc func handleRecordToggle() { onToggleRecording?(recordButton.state == .on) }
    @objc func handleFfmpegShot() { onFfmpegScreenshot?() }
    @objc func handleClearAnnotations() { onClearAnnotations?() }
    @objc func handleObserveNow() { onObserveNow?() }
    @objc func handleSomToggle() { onToggleSomBadges?(somToggle.state == .on) }
    @objc func handleUndo() { onUndoLast?() }
    @objc func handleOpenPerm(_ sender: NSButton) {
        if let key = sender.identifier?.rawValue { onOpenPermissionSettings?(key) }
    }
    @objc func handleRefreshPerms() { onRefreshPermissions?() }
    @objc func handleAutoOverrideToggle() { onToggleAutoOverride?(autoOverrideCheck.state == .on) }
    @objc func handleSensitiveGuardToggle() { onToggleSensitiveGuard?(sensitiveGuardCheck.state == .on) }
    @objc func handleReticleToggle() { onToggleReticle?(reticleCheck.state == .on) }
    @objc func handlePrivacyShieldToggle() { onTogglePrivacyShield?(privacyShieldCheck.state == .on) }
    @objc func handleShieldFrontApp() { onShieldFrontApp?() }
    @objc func handleRemoveSelectedShieldApp() {
        guard let title = shieldedAppPopup.selectedItem?.title, title != "(None)" else { return }
        onRemoveShieldedApp?(title)
    }
    @objc func handleSpotlightTopVisionMatch() {
        guard let first = lastFilteredVisionElements.first else { return }
        onHighlightVisionElement?(first.element)
    }
    @objc func handleCopyTopVisionToken() {
        guard let first = lastFilteredVisionElements.first else { return }
        onCopyVisionToken?(first.token)
    }
    @objc func handleDeliveryModeChanged() {
        let idx = deliveryModePopup.indexOfSelectedItem
        if CuaDeliveryMode.allCases.indices.contains(idx) {
            onSelectDeliveryMode?(CuaDeliveryMode.allCases[idx])
        }
    }
    @objc func handleCursorMotionChanged() {
        let idx = cursorMotionPopup.indexOfSelectedItem
        if CuaMotionStyle.allCases.indices.contains(idx) {
            onSelectCursorMotionStyle?(CuaMotionStyle.allCases[idx])
        }
    }
    @objc func handleFocusScreenModeChanged() {
        let idx = focusScreenModePopup.indexOfSelectedItem
        if OverlayFocusScreenMode.allCases.indices.contains(idx) {
            onSelectFocusScreenMode?(OverlayFocusScreenMode.allCases[idx])
        }
    }
    @objc func handleAutoShowExternalToggle() {
        onToggleAutoShowExternal?(autoShowExternalCheck.state == .on)
    }
    @objc func handleVisionSearchChanged() {
        onVisionSearchChanged?(visionSearchField.stringValue)
    }
    @objc func handleCopyAuditTrace() { onCopyAuditTrace?() }
    @objc func handleStorageCompact() { onStorageAction?("compact") }
    @objc func handleStoragePrune() { onStorageAction?("prune") }
    @objc func handleQueueAudit() { onQueueAction?("audit") }
    @objc func handleQueueRetryFailed() { onQueueAction?("retryFailed") }
}
