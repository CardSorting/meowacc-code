// [LAYER: UI]
import AppKit
import Foundation

extension WorkspaceWindow {
    @objc func inspectBack() { if canInspectBack, let destination = inspectionHistory.back() { inspect(destination, addToHistory: false) } }

    @objc func inspectForward() { if canInspectForward, let destination = inspectionHistory.forward() { inspect(destination, addToHistory: false) } }

    @objc func findInWalkthrough() {
        guard canFindInWalkthrough else { return }
        walkthrough.focusSearch()
    }

    @objc func findInInspection() {
        if canFindInInspection {
            window?.makeFirstResponder(inspection)
            let find = NSMenuItem(); find.tag = NSTextFinder.Action.showFindInterface.rawValue
            inspection.performTextFinderAction(find)
        } else if canFindInWalkthrough {
            walkthrough.focusSearch()
        }
    }

    @objc func openRecordedOutput() {
        if case .run(let run) = inspectionHistory.current, !recordedOutput.isHidden { inspect(.output(run)) }
    }

    @objc func openRelatedEvidence() {
        let index = relatedEvidence.indexOfSelectedItem - 1
        if case .workspaceHygiene = inspectionHistory.current {
            relatedEvidence.selectItem(at: 0)
            performWorkspaceHygieneAction(at: index); return
        }
        if case .savedState(let conversation) = inspectionHistory.current {
            guard canShowSavedState, currentConversation == conversation, let details = savedStateDetails, details.report.runs.indices.contains(index) else { return }
            relatedEvidence.selectItem(at: 0)
            inspect(.run(details.report.runs[index].id)); return
        }
        if case .spider = inspectionHistory.current {
            guard client.isReady, !switchingConversation, let details = spiderDetails, details.files.indices.contains(index) else { return }
            relatedEvidence.selectItem(at: 0)
            readFile(details.files[index]); return
        }
        if case .context(let conversation) = inspectionHistory.current {
            guard canShowContext, currentConversation == conversation, contextLinks.indices.contains(index) else { return }
            relatedEvidence.selectItem(at: 0)
            switch contextLinks[index] {
            case .history: inspect(.contextHistory(conversation))
            case .memory: showMemory()
            case .savedState: showSavedState()
            case .runs: showSessions()
            case .checkpoints: showCheckpoints()
            case .requestPreview: showRequestPreview()
            case .receipts: showTurnReceipts()
            }
            return
        }
        guard client.isReady, !switchingConversation, evidenceLinks.indices.contains(index),
              case .run = inspectionHistory.current else { return }
        let link = evidenceLinks[index]
        relatedEvidence.selectItem(at: 0)
        switch link.kind {
        case .activity: showProjectRepair(link.id)
        case .run: inspect(.run(link.id))
        case .checkpoint: openCheckpoints(selected: link.id)
        }
    }

    @objc func refreshInspection() { reloadInspection?() }

    @objc func loadNextPage() { nextChunk?() }

    @objc func loadPreviousPage() { previousChunk?() }

    @objc func changeDiffScope() { if let path = inspectedDiff { readDiff(path) } }

    @objc func revealFile() { if let path = inspectedFile { NSWorkspace.shared.activateFileViewerSelecting([folder.appendingPathComponent(path)]) } }

    @objc func openBreadcrumb() {
        guard let url = breadcrumb.clickedPathItem?.url else { return }
        let relative = url.path == folder.path ? "." : String(url.path.dropFirst(folder.path.count + 1))
        guard url.path == folder.path || url.path.hasPrefix(folder.path + "/"), url != breadcrumb.url else { return }
        navigation.select(.files, notify: false); navigate(.files); loadDirectory(relative)
    }

    @objc func openFileGuide() {
        guard inspectedFile != nil else { return }
        let filePath = inspectedFile ?? inspectorTitle.stringValue
        let name = (filePath as NSString).lastPathComponent
        codeTutorWindow?.dispose()
        let tutor = CodeTutorWindow(
            fileName: name,
            filePath: filePath,
            repoFolder: folder,
            sourceText: inspection.string,
            declarations: declarations,
            onJump: { [weak self] decl in
                guard let self else { return }
                let length = (self.inspection.string as NSString).length
                let clamped = NSRange(location: min(decl.range.location, length), length: min(decl.range.length, max(0, length - decl.range.location)))
                self.window?.makeKeyAndOrderFront(nil)
                self.inspection.setSelectedRange(clamped)
                self.inspection.scrollRangeToVisible(clamped)
                self.inspection.showFindIndicator(for: clamped)
                self.window?.makeFirstResponder(self.inspection)
            },
            onAskInChat: { [weak self] decl in
                guard let self else { return }
                self.closeCenterEditor()
                self.window?.makeKeyAndOrderFront(nil)
                let target = decl.map { "`\($0.name.isEmpty ? $0.title : $0.name)` (line \($0.line) in `\(filePath)`)" } ?? "`\(filePath)`"
                self.composer.string = "Help me customize \(target): "
                self.updateComposerLayout(animated: true)
                self.updateStatus()
                self.window?.makeFirstResponder(self.composer)
            },
            onAskTutor: { [weak self] question, completion in
                guard let self else { completion(.failure(BridgeError.message("Workspace closed."))); return }
                guard self.client.isReady, self.client.capabilities.contains("side-query-v1"), let conversation = self.currentConversation, !self.closing else {
                    completion(.failure(BridgeError.message("Connect to MEOWACC in the workspace to use the 1-on-1 Code Tutor.")))
                    return
                }
                let source = self.client
                source.request("side.query", params: ["conversation": conversation, "question": question]) { result in
                    switch result {
                    case .success(let data):
                        if let answer = data["response"] as? String {
                            completion(.success(answer))
                        } else {
                            completion(.failure(BridgeError.message("The tutor did not return an answer.")))
                        }
                    case .failure(let error):
                        completion(.failure(error))
                    }
                }
            }
        )
        codeTutorWindow = tutor
        tutor.present()
    }

    @objc func jumpToDeclaration() {
        let index = outline.indexOfSelectedItem - 1
        guard declarations.indices.contains(index) else { return }
        let range = declarations[index].range
        let textLength = (inspection.string as NSString).length
        guard range.location != NSNotFound, range.location <= textLength else { return }
        let safeRange = NSRange(location: range.location, length: min(range.length, textLength - range.location))
        inspection.setSelectedRange(safeRange); inspection.scrollRangeToVisible(safeRange)
        window?.makeFirstResponder(inspection)
    }

    func updateWalkthrough() {
        walkthrough.update(runs: runs, connected: client.isReady)
        updateWalkthroughVisibility()
        loadWalkthrough()
        probe?.walkthroughChanged(self, stage: walkthroughStage)
    }

    func moveProjectTask(_ task: ProjectTask, status: String) {
        guard client.isReady, client.capabilities.contains("project-tasks-move-v1"), !projectTaskMovePending, projectTaskDisplayedRevision >= 0 else { return }
        projectTaskMovePending = true; walkthrough.setProjectTaskMovesEnabled(false)
        let source = client
        source.request("project.tasks.move", params: ["board": task.board, "id": task.id, "status": status, "revision": projectTaskDisplayedRevision]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            self.projectTaskMovePending = false
            self.walkthrough.setProjectTaskMovesEnabled(source.isReady && source.capabilities.contains("project-tasks-move-v1"))
            if case .failure(let error) = result { self.showNotice(error.localizedDescription) }
            self.refreshProjectTasks()
        }
    }

    func refreshProjectTasks() {
        guard client.isReady, client.capabilities.contains("project-tasks-v1") else {
            walkthrough.projectTasksUnavailable(client.isReady ? "This runtime does not provide project tasks." : "Connect to MEOWACC to view project tasks.")
            return
        }
        if projectTasksLoading { projectTasksRefreshPending = true; return }
        projectTasksLoading = true; projectTasksRefreshPending = false
        walkthrough.setProjectTaskMovesEnabled(false); walkthrough.projectTasksLoading()
        let source = client
        let offset = projectTaskOffset
        let filters = projectTaskFilters
        let query = filters.map { ["field": $0.field.rawValue.lowercased(), "operator": $0.operation.rawValue, "value": $0.value] }
        source.request("project.tasks.list", params: ["offset": offset, "filters": query]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            self.projectTasksLoading = false
            switch result {
            case .success(let data):
                if offset != self.projectTaskOffset || filters != self.projectTaskFilters {
                    self.projectTasksRefreshPending = true
                } else if let snapshot = ProjectTaskSnapshot(data) {
                    if snapshot.revision >= self.projectTaskRevision {
                        self.projectTaskRevision = snapshot.revision; self.projectTaskDisplayedRevision = snapshot.revision; self.walkthrough.showProjectTasks(snapshot)
                        self.walkthrough.setProjectTaskMovesEnabled(source.capabilities.contains("project-tasks-move-v1") && !self.projectTaskMovePending)
                    }
                } else {
                    self.walkthrough.projectTasksUnavailable("Project tasks could not be read.")
                }
            case .failure(let error): self.walkthrough.projectTasksUnavailable(error.localizedDescription)
            }
            if self.projectTasksRefreshPending { self.refreshProjectTasks() }
        }
    }

    var walkthroughStage: String { walkthrough.diagnostics["stage"] as? String ?? "" }

    func updateWalkthroughVisibility() {
        walkthrough.setSurfaceVisible(!walkthrough.isHiddenOrHasHiddenAncestor && window?.occlusionState.contains(.visible) == true && window?.isMiniaturized != true)
    }

    func loadWalkthrough() {
        guard client.isReady, client.capabilities.contains("walkthrough-v1"), let id = walkthrough.selectedID, walkthroughLoaded != id else { return }
        walkthroughLoaded = id; walkthroughLoadGeneration += 1
        let generation = walkthroughLoadGeneration
        let source = client
        source.request("activity.list", params: ["run": id]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing, generation == self.walkthroughLoadGeneration, self.walkthrough.selectedID == id else { return }
            switch result {
            case .success(let data):
                guard data["run"] as? String == id, let index = self.runs.firstIndex(where: { $0["id"] as? String == id }) else { return }
                var activityRun = self.runs[index]
                activityRun["activities"] = data["activities"]
                activityRun["activitySequence"] = data["activitySequence"]
                activityRun["activityCount"] = data["activityCount"]
                self.runs[index] = WalkthroughProjection.merged(self.runs[index], activityRun)
                self.walkthrough.showLoadError(nil); self.updateWalkthrough()
            case .failure: self.walkthrough.showLoadError("Activity could not be loaded. Recorded work is unchanged.")
            }
        }
    }

    @objc func closeCenterEditor() {
        saveViewport()
        centerInspectorOpen = false
        adapt()
        window?.makeFirstResponder(composer)
    }

    @objc func saveInspectedFile() {
        guard let file = inspectedFile, inspectedDiff == nil, inspection.isEditable else { return }
        let targetURL = folder.appendingPathComponent(file).standardizedFileURL
        let rootPath = folder.standardizedFileURL.path
        guard targetURL.path == rootPath || targetURL.path.hasPrefix(rootPath + "/") else {
            showNotice("Refusing to write outside the workspace root.")
            return
        }
        do {
            try inspection.string.write(to: targetURL, atomically: true, encoding: .utf8)
            editorDirty = false
            saveFileButton.isEnabled = false
            let byteCount = inspection.string.utf8.count
            pageLabel.stringValue = "Saved · \(byteCount) bytes · Editable"
            pageLabel.toolTip = pageLabel.stringValue
            loadRecentChangeHighlights(for: file)
        } catch {
            showNotice("Could not save \(file): \(error.localizedDescription)")
        }
    }

    @objc func toggleRecentChangeHighlights() {
        highlightRecentChanges = highlightChangesButton.state == .on
        applyRecentChangeHighlights()
    }

    @objc func jumpToRecentChanges() {
        let changed = recentAddedLines.union(recentModifiedLines).sorted()
        guard !changed.isEmpty else { return }
        if !highlightRecentChanges {
            highlightRecentChanges = true
            highlightChangesButton.state = .on
            applyRecentChangeHighlights()
        }
        let text = inspection.string as NSString
        let selLoc = min(inspection.selectedRange().location, text.length)
        var currentLine = 1
        var idx = 0
        while idx < selLoc {
            let lineRange = text.lineRange(for: NSRange(location: idx, length: 0))
            let nextIdx = NSMaxRange(lineRange)
            if nextIdx > selLoc { break }
            currentLine += 1
            idx = nextIdx
        }
        let nextLine = changed.first(where: { $0 > currentLine }) ?? changed[0]
        goToLine(nextLine, column: 1)
    }

    func loadRecentChangeHighlights(for path: String) {
        let generation = inspectionGeneration
        let repoFolder = folder
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard FileManager.default.fileExists(atPath: repoFolder.appendingPathComponent(".git").path) else { return }
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/bin/git")
            proc.arguments = ["-C", repoFolder.path, "diff", "--no-color", "--unified=0", "HEAD", "--", path]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = Pipe()
            guard (try? proc.run()) != nil else { return }
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            guard proc.terminationStatus == 0, let diffText = String(data: data, encoding: .utf8), !diffText.isEmpty else { return }
            let parsed = Self.parseDiffChangedLines(diffText)
            DispatchQueue.main.async {
                guard let self, !self.closing, self.inspectionGeneration == generation, self.inspectedFile == path else { return }
                self.recentAddedLines = parsed.added
                self.recentModifiedLines = parsed.modified
                let changeCount = parsed.added.count + parsed.modified.count
                self.jumpToChangesButton.isHidden = changeCount == 0
                self.jumpToChangesButton.title = changeCount > 0 ? "Jump to Changes (\(changeCount))" : "Jump to Changes"
                self.applyRecentChangeHighlights()
            }
        }
    }

    func applyRecentChangeHighlights() {
        guard let storage = inspection.textStorage, inspectedFile != nil, inspectedDiff == nil else { return }
        let fullRange = NSRange(location: 0, length: storage.length)
        storage.beginEditing()
        storage.removeAttribute(.backgroundColor, range: fullRange)
        if highlightRecentChanges && (!recentAddedLines.isEmpty || !recentModifiedLines.isEmpty) {
            let text = storage.string as NSString
            var lineNumber = 1
            var lineStart = 0
            while lineStart < text.length {
                let lineRange = text.lineRange(for: NSRange(location: lineStart, length: 0))
                if recentAddedLines.contains(lineNumber) {
                    storage.addAttribute(.backgroundColor, value: NSColor.systemGreen.withAlphaComponent(0.16), range: lineRange)
                } else if recentModifiedLines.contains(lineNumber) {
                    storage.addAttribute(.backgroundColor, value: NSColor.systemOrange.withAlphaComponent(0.16), range: lineRange)
                }
                lineStart = NSMaxRange(lineRange)
                lineNumber += 1
            }
        }
        storage.endEditing()
    }

    private static func parseDiffChangedLines(_ diff: String) -> (added: Set<Int>, modified: Set<Int>) {
        var added = Set<Int>()
        var modified = Set<Int>()
        var currentNewLine = 0
        var inHunk = false
        var pendingDeletes = 0
        for rawLine in diff.components(separatedBy: "\n") {
            if rawLine.hasPrefix("@@ ") {
                inHunk = true
                pendingDeletes = 0
                if let plusRange = rawLine.range(of: "+") {
                    let afterPlus = rawLine[plusRange.upperBound...]
                    let numStr = afterPlus.prefix(while: { $0.isNumber })
                    currentNewLine = Int(numStr) ?? 1
                }
                continue
            }
            guard inHunk else { continue }
            if rawLine.hasPrefix("-") && !rawLine.hasPrefix("---") {
                pendingDeletes += 1
            } else if rawLine.hasPrefix("+") && !rawLine.hasPrefix("+++") {
                if pendingDeletes > 0 {
                    modified.insert(currentNewLine)
                    pendingDeletes -= 1
                } else {
                    added.insert(currentNewLine)
                }
                currentNewLine += 1
            } else if rawLine.hasPrefix(" ") || rawLine.isEmpty {
                pendingDeletes = 0
                currentNewLine += 1
            } else if rawLine.hasPrefix("diff ") {
                inHunk = false
            }
        }
        return (added, modified)
    }

    func goToLine(_ line: Int, column: Int = 1) {
        guard !inspection.string.isEmpty else { return }
        centerChessOpen = false; centerInspectorOpen = true; adapt()
        let text = inspection.string as NSString
        let lines = text.components(separatedBy: "\n")
        let targetLine = max(1, min(line, lines.count))
        var charOffset = 0
        for i in 0..<(targetLine - 1) { charOffset += lines[i].utf16.count + 1 }
        let lineLength = lines[targetLine - 1].utf16.count
        let colOffset = max(0, min(column - 1, lineLength))
        let finalLocation = min(charOffset + colOffset, text.length)
        let selRange = NSRange(location: finalLocation, length: min(lineLength - colOffset, 1))
        inspection.setSelectedRange(selRange)
        inspection.scrollRangeToVisible(selRange)
        window?.makeFirstResponder(inspection)
    }
}
