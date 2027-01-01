// [LAYER: UI]
import AppKit

extension HomeBotChatView {
    func buildDeliverablesMenu() -> NSMenu {
        let menu = NSMenu(title: "Files")
        let files: [StudioDeliverableFile]
        let folderLabel: String
        let folderPath: String
        if let proj = activeProject {
            files = projectRecentFiles[proj.id] ?? []
            folderLabel = "\(deliverablesLocationLabel)/Projects/\(proj.title)".uppercased()
            folderPath = proj.workspacePath
        } else {
            files = directChatRecentFiles
            folderLabel = "\(deliverablesLocationLabel)/Direct Chat".uppercased()
            folderPath = directChatWorkspacePath
        }

        let header = NSMenuItem(title: folderLabel, action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)

        if !files.isEmpty {
            for file in files.prefix(12) {
                let item = NSMenuItem(
                    title: "\(file.name)  (\(file.formattedDetail))",
                    action: #selector(pickedOpenDeliverableFile(_:)),
                    keyEquivalent: ""
                )
                item.target = self
                item.representedObject = file.path
                item.toolTip = file.path
                menu.addItem(item)
            }
            menu.addItem(.separator())
        }

        let openFolderItem = NSMenuItem(
            title: "Open Folder in Finder",
            action: #selector(pickedOpenActiveFilesFolder),
            keyEquivalent: ""
        )
        openFolderItem.target = self
        menu.addItem(openFolderItem)

        if !folderPath.isEmpty {
            let copyItem = NSMenuItem(
                title: "Copy Folder Path",
                action: #selector(pickedCopyActiveFolderPath(_:)),
                keyEquivalent: ""
            )
            copyItem.target = self
            copyItem.representedObject = folderPath
            menu.addItem(copyItem)
        }
        return menu
    }

    func handleOpenFolderButtonTap() {
        let files: [StudioDeliverableFile]
        if let proj = activeProject {
            files = projectRecentFiles[proj.id] ?? []
        } else {
            files = directChatRecentFiles
        }
        if files.isEmpty {
            pickedOpenActiveFilesFolder()
        } else {
            let menu = buildDeliverablesMenu()
            menu.popUp(
                positioning: nil,
                at: NSPoint(x: 0, y: openFolderBtn.bounds.height + 4),
                in: openFolderBtn
            )
        }
    }

    func buildDirectChatsMenu() -> NSMenu {
        let menu = NSMenu(title: "Direct Chats")
        let newItem = NSMenuItem(
            title: "+ New Chat",
            action: #selector(pickedNewDirectChat),
            keyEquivalent: ""
        )
        newItem.target = self
        newItem.state = (activeDirectSession == nil && !isProjectSession) ? .on : .off
        menu.addItem(newItem)

        if !directSessions.isEmpty {
            menu.addItem(.separator())
            let header = NSMenuItem(title: "RECENT CHATS", action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)
            for sess in directSessions.prefix(15) {
                let item = NSMenuItem(
                    title: sess.title,
                    action: #selector(pickedDirectSessionItem(_:)),
                    keyEquivalent: ""
                )
                item.target = self
                item.representedObject = sess.id
                item.state = (activeDirectSession?.id == sess.id) ? .on : .off
                menu.addItem(item)
            }
        }

        if let activeSess = activeDirectSession {
            menu.addItem(.separator())
            let renameItem = NSMenuItem(
                title: "Rename '\(activeSess.title)'…",
                action: #selector(pickedRenameDirectSession(_:)),
                keyEquivalent: ""
            )
            renameItem.target = self
            renameItem.representedObject = activeSess.id
            menu.addItem(renameItem)

            let openFolderItem = NSMenuItem(
                title: "Open Files Folder in Finder",
                action: #selector(pickedOpenDirectChatFolder),
                keyEquivalent: ""
            )
            openFolderItem.target = self
            menu.addItem(openFolderItem)

            let archiveItem = NSMenuItem(
                title: "Archive '\(activeSess.title)'",
                action: #selector(pickedArchiveDirectSession(_:)),
                keyEquivalent: ""
            )
            archiveItem.target = self
            archiveItem.representedObject = activeSess.id
            menu.addItem(archiveItem)
        }
        return menu
    }

    func presentDirectChatsMenu() {
        let menu = buildDirectChatsMenu()
        menu.popUp(
            positioning: nil,
            at: NSPoint(x: 0, y: directChatsBtn.bounds.height + 4),
            in: directChatsBtn
        )
    }

    func buildProjectActionsMenu() -> NSMenu {
        let menu = NSMenu(title: "Project Options")
        guard let activeProj = activeProject else { return menu }

        if !activeProj.workspacePath.isEmpty {
            let openItem = NSMenuItem(
                title: "Open Project Folder in Finder",
                action: #selector(pickedOpenProjectFolder),
                keyEquivalent: ""
            )
            openItem.target = self
            openItem.representedObject = activeProj.id
            menu.addItem(openItem)

            let syncItem = NSMenuItem(
                title: "Sync Folder Changes",
                action: #selector(pickedReconcileProject(_:)),
                keyEquivalent: ""
            )
            syncItem.target = self
            syncItem.representedObject = activeProj.id
            menu.addItem(syncItem)
        }

        let renameItem = NSMenuItem(
            title: "Rename Project…",
            action: #selector(pickedRenameProject(_:)),
            keyEquivalent: ""
        )
        renameItem.target = self
        renameItem.representedObject = activeProj.id
        menu.addItem(renameItem)

        menu.addItem(.separator())

        let archiveItem = NSMenuItem(
            title: "Archive '\(activeProj.title)'",
            action: #selector(pickedArchiveProject),
            keyEquivalent: ""
        )
        archiveItem.target = self
        archiveItem.representedObject = activeProj.id
        menu.addItem(archiveItem)

        return menu
    }

    func presentProjectActionsMenu() {
        let menu = buildProjectActionsMenu()
        guard !menu.items.isEmpty else { return }
        menu.popUp(
            positioning: nil,
            at: NSPoint(x: 0, y: projectActionsBtn.bounds.height + 4),
            in: projectActionsBtn
        )
    }

    func appendProjectPhaseCardIfNeeded(
        for project: StudioProjectRecord,
        autopilot: StudioAutopilotSnapshot = .empty
    ) {
        if project.phase == .proposed {
            let card = StudioTheme.card(
                fill: StudioTheme.elevatedSurface,
                border: StudioTheme.warmAccent.withAlphaComponent(0.45),
                radius: 12
            )
            let eyebrow = StudioTheme.label("TEAM PROPOSAL · READY TO LAUNCH", size: 10.5, weight: .semibold, color: StudioTheme.warmAccent)
            var views: [NSView] = [eyebrow]
            if !project.brief.isEmpty {
                let briefLbl = StudioTheme.label(project.brief, size: 13, color: StudioTheme.primaryText)
                briefLbl.isSelectable = true
                views.append(briefLbl)
            }
            if !project.proposedTeam.isEmpty {
                let teamTitle = StudioTheme.label("Assembled Team (\(project.proposedTeam.count))", size: 11.5, weight: .semibold, color: StudioTheme.secondaryText)
                views.append(teamTitle)
                for member in project.proposedTeam {
                    let rowLbl = StudioTheme.label("• \(member.name) — \(member.role)", size: 12.5, color: StudioTheme.primaryText)
                    views.append(rowLbl)
                }
            }
            let pid = project.id
            let launchBtn = StudioTheme.warmCTAButton("Launch Team", symbol: "play.fill") { [weak self] in
                self?.onLaunchProject?(pid)
            }
            proposalButtons.append(launchBtn)
            let hint = StudioTheme.label("Or reply below to adjust scope or team", size: 11.5, color: StudioTheme.secondaryText)
            let actionRow = JourneyStyle.stack([launchBtn, hint, NSView()], vertical: false, spacing: 10)
            views.append(actionRow)
            let stack = JourneyStyle.stack(views, spacing: 8)
            card.addSubview(stack)
            JourneyStyle.pin(stack, to: card, inset: 14)
            for v in views { v.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true }
            messagesStack.addArrangedSubview(card)
            card.widthAnchor.constraint(equalTo: messagesStack.widthAnchor).isActive = true
        } else if project.phase == .executing {
            let matchingMission = autopilot.activeMission.flatMap { $0.id == project.missionId ? $0 : nil }
            let isPaused = matchingMission?.status == "paused"
            let card = StudioTheme.card(
                fill: StudioTheme.cardBackground,
                border: (isPaused ? StudioTheme.amberLock : StudioTheme.mintStatus).withAlphaComponent(0.4),
                radius: 10
            )
            let dot = StudioTheme.statusDot(color: isPaused ? StudioTheme.amberLock : StudioTheme.mintStatus, size: 7)
            let count = project.proposedTeam.count
            let progressSuffix = matchingMission.map { " · \($0.activeJobIds.count) active · \($0.completedJobIds.count) done" } ?? ""
            let stateWord = isPaused ? "paused" : "active"
            let labelText = count > 0
                ? "Agency team \(stateWord) · \(count) specialist\(count == 1 ? "" : "s")\(progressSuffix)"
                : "Agency team \(stateWord)\(progressSuffix)"
            let lbl = StudioTheme.label(labelText, size: 12, color: StudioTheme.primaryText)
            let pid = project.id
            let pauseBtn = StudioTheme.pillButton(isPaused ? "Resume" : "Pause", symbol: isPaused ? "play.circle" : "pause.circle") { [weak self] in
                self?.onPauseOrResumeAutopilot?()
            }
            let stopBtn = StudioTheme.pillButton("Stop", symbol: "xmark.octagon", fill: .clear, textColor: StudioTheme.coralDanger) { [weak self] in
                self?.onAbortProject?(pid)
            }
            let folderBtn = StudioTheme.pillButton("Open Folder", symbol: "folder") { [weak self] in
                self?.onOpenProjectFolder?(pid)
            }
            proposalButtons.append(contentsOf: [pauseBtn, stopBtn, folderBtn])
            let row = JourneyStyle.stack([dot, lbl, NSView(), pauseBtn, stopBtn, folderBtn], vertical: false, spacing: 6)
            card.addSubview(row)
            JourneyStyle.pin(row, to: card, inset: 10)
            messagesStack.addArrangedSubview(card)
            card.widthAnchor.constraint(equalTo: messagesStack.widthAnchor).isActive = true
        } else if project.phase == .completed {
            let card = StudioTheme.card(
                fill: StudioTheme.elevatedSurface,
                border: StudioTheme.mintStatus.withAlphaComponent(0.45),
                radius: 10
            )
            let dot = StudioTheme.statusDot(color: StudioTheme.mintStatus, size: 7)
            let lbl = StudioTheme.label("Project completed · deliverables saved — send a message below to plan a next sprint", size: 12, weight: .medium, color: StudioTheme.primaryText)
            let pid = project.id
            let folderBtn = StudioTheme.warmCTAButton("Open Folder", symbol: "folder") { [weak self] in
                self?.onOpenProjectFolder?(pid)
            }
            proposalButtons.append(folderBtn)
            let row = JourneyStyle.stack([dot, lbl, NSView(), folderBtn], vertical: false, spacing: 8)
            card.addSubview(row)
            JourneyStyle.pin(row, to: card, inset: 10)
            messagesStack.addArrangedSubview(card)
            card.widthAnchor.constraint(equalTo: messagesStack.widthAnchor).isActive = true
        }
    }

    @objc func pickedNewDirectChat() { onStartNewDirectChat?() }
    @objc func pickedDirectSessionItem(_ sender: NSMenuItem) {
        if let sid = sender.representedObject as? String {
            onSelectDirectSession?(sid)
        }
    }
    @objc func pickedRenameDirectSession(_ sender: NSMenuItem) {
        if let sid = sender.representedObject as? String {
            onRenameDirectSession?(sid)
        }
    }
    @objc func pickedOpenDirectChatFolder() {
        onOpenDirectChatFolder?()
    }
    @objc func pickedArchiveDirectSession(_ sender: NSMenuItem) {
        if let sid = sender.representedObject as? String {
            onArchiveDirectSession?(sid)
        }
    }
    @objc func pickedOpenProjectFolder(_ sender: NSMenuItem) {
        if let pid = sender.representedObject as? String {
            onOpenProjectFolder?(pid)
        }
    }
    @objc func pickedReconcileProject(_ sender: NSMenuItem) {
        if let pid = sender.representedObject as? String {
            onReconcileProject?(pid)
        }
    }
    @objc func pickedRenameProject(_ sender: NSMenuItem) {
        if let pid = sender.representedObject as? String {
            onRenameProject?(pid)
        }
    }
    @objc func pickedOpenDeliverableFile(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String {
            onOpenDeliverableFile?(path)
        }
    }
    @objc func pickedOpenActiveFilesFolder() {
        if let pid = activeProject?.id {
            onOpenProjectFolder?(pid)
        } else {
            onOpenDirectChatFolder?()
        }
    }
    @objc func pickedCopyActiveFolderPath(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String {
            onCopyFolderPath?(path)
        }
    }
    @objc func pickedArchiveProject(_ sender: NSMenuItem) {
        if let pid = sender.representedObject as? String {
            onArchiveProject?(pid)
        }
    }
}
