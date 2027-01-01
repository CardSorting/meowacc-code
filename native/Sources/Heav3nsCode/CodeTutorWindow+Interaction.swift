// [LAYER: UI]
import AppKit

extension CodeTutorWindow {
    func refreshBanner() {
        window?.title = "Code Tutor — \(fileName)"
        window?.subtitle = filePath
        zoneBadge.stringValue = overview.zoneTitle.uppercased()
        bannerHeading.stringValue = "Architecture & File Map · \(fileName)"
        bannerRoleText.stringValue = "\(overview.zoneSummary) \(overview.readingOrderTip)"
    }

    func loadRecentChangedFiles() {
        let folder = repoFolder
        let currentPath = filePath
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard FileManager.default.fileExists(atPath: folder.appendingPathComponent(".git").path) else { return }
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/bin/git")
            proc.arguments = ["-C", folder.path, "status", "--porcelain", "-uall"]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = Pipe()
            guard (try? proc.run()) != nil else { return }
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            let output = String(data: data, encoding: .utf8) ?? ""
            var paths = [String]()
            for line in output.components(separatedBy: "\n") {
                guard line.count >= 4 else { continue }
                let raw = String(line.dropFirst(3)).trimmingCharacters(in: .whitespacesAndNewlines)
                let cleaned = raw.components(separatedBy: " -> ").last ?? raw
                let fullURL = folder.appendingPathComponent(cleaned)
                if FileManager.default.fileExists(atPath: fullURL.path), !paths.contains(cleaned) {
                    paths.append(cleaned)
                }
            }
            paths.sort { a, b in
                let ma = (try? FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent(a).path)[.modificationDate] as? Date) ?? .distantPast
                let mb = (try? FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent(b).path)[.modificationDate] as? Date) ?? .distantPast
                return ma > mb
            }
            if !paths.contains(currentPath) { paths.insert(currentPath, at: 0) }
            let capped = Array(paths.prefix(25))
            DispatchQueue.main.async {
                guard let self else { return }
                self.recentChangedFiles = capped
                self.recentFilesPopup.removeAllItems()
                for rel in capped {
                    let base = (rel as NSString).lastPathComponent
                    let marker = (rel == self.filePath) ? "● " : ""
                    self.recentFilesPopup.addItem(withTitle: "\(marker)\(base)  —  \(rel)")
                }
                if let idx = capped.firstIndex(of: self.filePath) {
                    self.recentFilesPopup.selectItem(at: idx)
                }
            }
        }
    }

    @objc func selectRecentFile() {
        let idx = recentFilesPopup.indexOfSelectedItem
        guard recentChangedFiles.indices.contains(idx) else { return }
        let nextPath = recentChangedFiles[idx]
        guard nextPath != filePath else { return }
        let targetURL = repoFolder.appendingPathComponent(nextPath).standardizedFileURL
        guard targetURL.path.hasPrefix(repoFolder.standardizedFileURL.path + "/"),
              let text = try? String(contentsOf: targetURL, encoding: .utf8) else { return }
        filePath = nextPath
        fileName = (nextPath as NSString).lastPathComponent
        sourceText = text
        allItems = CodeOutline.declarations(in: text, path: nextPath)
        overview = CodePedagogy.fileOverview(source: text, path: nextPath, declarations: allItems)
        recentDiffText = ""
        changedSymbols.removeAll()
        refreshBanner()
        applyFilter()
        loadRecentDiff()
        for (i, rel) in recentChangedFiles.enumerated() {
            let base = (rel as NSString).lastPathComponent
            let marker = (rel == filePath) ? "● " : ""
            recentFilesPopup.item(at: i)?.title = "\(marker)\(base)  —  \(rel)"
        }
    }

    func loadRecentDiff() {
        let folder = repoFolder
        let path = filePath
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard FileManager.default.fileExists(atPath: folder.appendingPathComponent(".git").path) else {
                DispatchQueue.main.async { self?.changesBadge.stringValue = "No Git history" }
                return
            }
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/bin/git")
            proc.arguments = ["-C", folder.path, "diff", "--no-color", "--unified=3", "HEAD", "--", path]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = Pipe()
            guard (try? proc.run()) != nil else { return }
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            let diff = String(data: data, encoding: .utf8) ?? ""
            let summary = CodeOutline.diffSummary(diff)
            DispatchQueue.main.async {
                guard let self, self.filePath == path else { return }
                self.recentDiffText = diff
                let lineCount = self.sourceText.components(separatedBy: "\n").count
                self.changedSymbols = CodePedagogy.changedSymbolNames(in: diff, declarations: self.allItems, totalLines: lineCount)
                if summary.added == 0 && summary.removed == 0 {
                    self.changesBadge.stringValue = "No uncommitted changes"
                    self.changesBadge.textColor = .secondaryLabelColor
                } else {
                    self.changesBadge.stringValue = "Recent changes: +\(summary.added) / -\(summary.removed) lines (\(self.changedSymbols.count) touched)"
                    self.changesBadge.textColor = .systemGreen
                    if !self.changedSymbols.isEmpty && self.selectedCategory == "All" {
                        self.categoryTabs.selectedSegment = 0
                        self.selectedCategory = "Changed"
                    }
                }
                self.applyFilter()
            }
        }
    }

    var selectedDeclaration: CodeDeclaration? {
        let row = table.selectedRow
        return filtered.indices.contains(row) ? filtered[row] : nil
    }

    @objc func switchPage() {
        let showTutor = pageTabs.selectedSegment == 1
        overviewPage.isHidden = showTutor
        tutorPage.isHidden = !showTutor
        updateTutorContextLabel()
        if showTutor { window?.makeFirstResponder(tutorInput) }
    }

    @objc func showOverviewPage() {
        pageTabs.selectedSegment = 0
        switchPage()
    }

    @objc func openTutorForSelected() {
        pageTabs.selectedSegment = 1
        switchPage()
        let label = selectedDeclaration.map { $0.name.isEmpty ? $0.title : $0.name } ?? fileName
        sendTutorPrompt(
            displayQuestion: "Explain `\(label)` & why its pass is viable",
            fullInstruction: "As a clear, precise senior mentor guiding a junior developer, explain `\(label)`: what it is attempting to do in this pass, what makes any recent changes viable and safe, how it fits the architecture, and how to internalize the reasoning."
        )
    }

    @objc func previousStep() {
        guard !filtered.isEmpty else { return }
        let next = max(0, table.selectedRow - 1)
        table.selectRowIndexes(IndexSet(integer: next), byExtendingSelection: false)
        table.scrollRowToVisible(next)
        updateDetail()
    }

    @objc func nextStep() {
        guard !filtered.isEmpty else { return }
        let next = min(filtered.count - 1, max(0, table.selectedRow + 1))
        table.selectRowIndexes(IndexSet(integer: next), byExtendingSelection: false)
        table.scrollRowToVisible(next)
        updateDetail()
    }

    @objc func changeCategory() {
        let map = ["Changed", "All", "Component", "Action", "Section", "Contract"]
        let idx = categoryTabs.selectedSegment
        selectedCategory = map.indices.contains(idx) ? map[idx] : "All"
        applyFilter()
    }

    func controlTextDidChange(_ obj: Notification) {
        if obj.object as? NSSearchField === searchField { applyFilter() }
    }

    func applyFilter() {
        let q = searchField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        filtered = allItems.filter { item in
            let symKey = item.name.isEmpty ? item.title : item.name
            let matchesCat: Bool
            if selectedCategory == "Changed" {
                matchesCat = changedSymbols.contains(symKey)
            } else {
                matchesCat = selectedCategory == "All" || item.friendlyCategory == selectedCategory
            }
            let matchesQuery = q.isEmpty
                || item.name.lowercased().contains(q)
                || item.title.lowercased().contains(q)
                || item.friendlyCategory.lowercased().contains(q)
                || "line \(item.line)".contains(q)
            return matchesCat && matchesQuery
        }
        table.reloadData()
        if !filtered.isEmpty { table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false) }
        updateDetail()
    }

    func updateTutorContextLabel() {
        let sym = selectedDeclaration.map { " · \($0.name.isEmpty ? $0.title : $0.name) (Line \($0.line))" } ?? ""
        let diffNote = recentDiffText.isEmpty ? "" : " · \(changesBadge.stringValue)"
        tutorContextLabel.stringValue = "Mentoring on \(fileName)\(sym)\(diffNote)"
    }

    func updateDetail() {
        let row = table.selectedRow
        prevStepButton.isEnabled = row > 0
        nextStepButton.isEnabled = row >= 0 && row < filtered.count - 1
        stepCounterLabel.stringValue = filtered.isEmpty ? "0 of 0" : "Step \(max(1, row + 1)) of \(filtered.count)"
        updateTutorContextLabel()

        guard let item = selectedDeclaration else {
            detailCategoryBadge.stringValue = selectedCategory == "Changed" ? "NO CHANGED SYMBOLS" : overview.zoneTitle.uppercased()
            detailTitle.stringValue = selectedCategory == "Changed" ? "No uncommitted changes in symbols" : (allItems.isEmpty ? fileName : "Nothing matches your filter")
            analogyLabel.stringValue = selectedCategory == "Changed" ? "Switch to 'All' to explore every component and action in this file, or pick another recently changed file above." : overview.zoneSummary
            mentorCard.isHidden = true
            purposeBody.stringValue = ""
            ioBody.stringValue = ""; ioBody.isHidden = true
            conceptBody.stringValue = ""
            contextBody.stringValue = ""
            snippetField.stringValue = ""
            jumpButton.isEnabled = false
            jumpButton.title = "Jump to Code"
            return
        }
        let lesson = CodePedagogy.lesson(for: item, in: sourceText, fileDiff: recentDiffText, allDeclarations: allItems)
        detailCategoryBadge.stringValue = "\(item.friendlyCategory.uppercased()) · LINE \(item.line)"
        detailTitle.stringValue = item.name.isEmpty ? item.title : item.name
        analogyLabel.stringValue = lesson.analogy

        if let change = lesson.changeAnalysis {
            mentorCard.isHidden = false
            mentorIntentLabel.stringValue = change.passIntent
            mentorViabilityLabel.stringValue = change.viabilitySignals.map { "✓ \($0)" }.joined(separator: "\n")
            mentorTakeawayLabel.stringValue = change.mentorTakeaway
            mentorDiffField.attributedStringValue = CodeOutline.highlight(change.diffHunk, diff: true, fontSize: 11)
        } else {
            mentorCard.isHidden = true
        }

        purposeBody.stringValue = lesson.docComment.map { "\($0)\n(\(lesson.inferredPurpose))" } ?? lesson.inferredPurpose

        var ioParts = [String]()
        if let inp = lesson.inputsSummary { ioParts.append("Inputs: \(inp)") }
        if let out = lesson.outputSummary { ioParts.append("Returns: \(out)") }
        ioBody.stringValue = ioParts.joined(separator: "\n")
        ioBody.isHidden = ioParts.isEmpty

        conceptBody.stringValue = lesson.conceptExplanation
        contextBody.stringValue = lesson.contextNotes.map { "• \($0)" }.joined(separator: "\n")
        snippetField.attributedStringValue = CodeOutline.highlight(extendedSnippet(for: item), diff: false, fontSize: 12)
        detailScroll.contentView.scroll(to: .zero)

        jumpButton.isEnabled = true
        jumpButton.title = "Jump to Line \(item.line)"
    }

    func extendedSnippet(for item: CodeDeclaration) -> String {
        let lines = sourceText.components(separatedBy: "\n")
        guard !lines.isEmpty else { return item.title }
        let start = max(0, min(item.line - 1, lines.count - 1))
        let end = min(lines.count, start + 12)
        return lines[start..<end].joined(separator: "\n")
    }

    @objc func tapTutorChip(_ sender: NSButton) {
        let prompts = [
            "As a clear, precise senior mentor, explain what made the recent change in `\(fileName)` viable, what invariant it protects, and how I can infer that reasoning myself.",
            "Explain what this class/function is attempting to do in the broader architecture of `\(fileName)` in plain English.",
            "Walk me line-by-line through the recent diff applied to this file so I understand every change and don't feel left behind.",
            "Give me a crisp mental model and one quick check-in question to help me internalize this pattern."
        ]
        guard prompts.indices.contains(sender.tag) else { return }
        sendTutorPrompt(displayQuestion: sender.title, fullInstruction: prompts[sender.tag])
    }

    @objc func submitTutorQuestion() {
        let raw = tutorInput.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        tutorInput.stringValue = ""
        sendTutorPrompt(displayQuestion: raw, fullInstruction: raw)
    }

    func sendTutorPrompt(displayQuestion: String, fullInstruction: String) {
        guard !tutorPending else { return }
        guard let askTutor = onAskTutor else {
            tutorStatus.stringValue = "Connect to MEOWACC in the workspace to chat 1-on-1 with your mentor."
            return
        }
        let symbolLabel = selectedDeclaration.map { "\($0.name.isEmpty ? $0.title : $0.name) (Line \($0.line))" }
        let contextSnippet = selectedDeclaration.map { extendedSnippet(for: $0) } ?? String(sourceText.prefix(800))
        let priorHistory = tutorTurns.suffix(6).map { ($0.user ? "Junior Dev: " : "Mentor: ") + $0.text }.joined(separator: "\n")
        let diffSection = recentDiffText.isEmpty ? "No uncommitted Git changes in this file." : String(recentDiffText.prefix(2000))

        let contextualPrompt = """
        You are a clear, precise senior engineering mentor guiding a junior developer through `\(filePath)` (\(overview.zoneTitle))\(symbolLabel.map { ", focusing on `\($0)`" } ?? "").
        Help them build solid ground: explain *why* the design or recent pass is viable, what the code is attempting to achieve, and how to infer the reasoning—never condescending, never vague.

        Focused code snippet:
        ```
        \(contextSnippet)
        ```

        Recent Git changes in this file:
        ```diff
        \(diffSection)
        ```
        \(priorHistory.isEmpty ? "" : "\nPrior 1-on-1 mentor conversation:\n\(priorHistory)\n")
        Developer's question: \(fullInstruction)
        """

        tutorTurns.append(TutorTurn(user: true, text: displayQuestion, contextLabel: symbolLabel))
        tutorPending = true
        setTutorBusy(true)
        renderTutorTranscript()

        askTutor(contextualPrompt) { [weak self] result in
            guard let self else { return }
            self.tutorPending = false
            self.setTutorBusy(false)
            switch result {
            case .success(let answer):
                let clean = answer.trimmingCharacters(in: .whitespacesAndNewlines)
                self.tutorTurns.append(TutorTurn(user: false, text: clean.isEmpty ? "No response received." : clean, contextLabel: nil))
                self.tutorStatus.stringValue = "Ask a follow-up question, or switch files in the top bar to keep exploring."
            case .failure(let error):
                self.tutorTurns.append(TutorTurn(user: false, text: "**Tutor unavailable:** \(error.localizedDescription)", contextLabel: nil))
                self.tutorStatus.stringValue = error.localizedDescription
            }
            self.renderTutorTranscript()
        }
    }

    func setTutorBusy(_ busy: Bool) {
        if busy {
            tutorSpinner.startAnimation(nil)
            tutorStatus.stringValue = "Your mentor is preparing an explanation…"
        } else {
            tutorSpinner.stopAnimation(nil)
        }
        tutorSendButton.isEnabled = !busy
        tutorInput.isEnabled = !busy
        for chip in promptChips { chip.isEnabled = !busy }
    }

    func renderTutorTranscript() {
        let out = NSMutableAttributedString()
        if tutorTurns.isEmpty {
            let welcome = """
            ### 1-on-1 Code Mentor — `\(fileName)`
            Go back and forth at your own pace. Ask **why a recent change is viable**, **what the class or function is attempting to do**, or **how to trace the reasoning yourself**.

            - Use the **Recently Changed Files** switcher at the top to jump across modified files.
            - Click any quick question above or type your own below—your mentor remembers this conversation.
            """
            out.append(ChatMarkdownFormatter.format(welcome, baseSize: 13.5, secondary: true))
        } else {
            for (idx, turn) in tutorTurns.enumerated() {
                if idx > 0 { out.append(NSAttributedString(string: "\n\n")) }
                let roleTitle = turn.user ? "YOU" + (turn.contextLabel.map { " · \($0)" } ?? "") : "MENTOR"
                out.append(NSAttributedString(string: roleTitle + "\n", attributes: [
                    .font: NSFont.systemFont(ofSize: 10.5, weight: .semibold),
                    .foregroundColor: turn.user ? NSColor.controlAccentColor : NSColor.systemTeal
                ]))
                out.append(ChatMarkdownFormatter.format(turn.text, baseSize: 13.5, secondary: false))
            }
        }
        tutorTranscript.textStorage?.setAttributedString(out)
        tutorTranscript.scrollToEndOfDocument(nil)
    }

    @objc func jumpToSelected() {
        guard let selected = selectedDeclaration else { return }
        onJump?(selected)
    }

    @objc func sendToMainChat() {
        onAskInChat?(selectedDeclaration)
    }

    func numberOfRows(in tableView: NSTableView) -> Int { filtered.count }

    func tableViewSelectionDidChange(_ notification: Notification) { updateDetail() }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard filtered.indices.contains(row) else { return nil }
        let item = filtered[row]
        let cell = NSTableCellView()
        let symKey = item.name.isEmpty ? item.title : item.name
        let isChanged = changedSymbols.contains(symKey)
        let icon = NSImageView(image: NSImage(systemSymbolName: item.symbolName, accessibilityDescription: item.friendlyCategory) ?? NSImage())
        icon.contentTintColor = isChanged ? .systemGreen : (item.friendlyCategory == "Component" ? .systemTeal : item.friendlyCategory == "Action" ? .systemPurple : .secondaryLabelColor)
        icon.widthAnchor.constraint(equalToConstant: 16).isActive = true
        let nameLabel = JourneyStyle.label(symKey, size: 12.5, weight: isChanged ? .semibold : .medium)
        nameLabel.maximumNumberOfLines = 1; nameLabel.lineBreakMode = .byTruncatingTail
        let refs = CodePedagogy.countReferences(of: item.name, in: sourceText)
        let refSuffix = refs > 0 ? " · \(refs)× used" : ""
        let changeBadge = isChanged ? " · CHANGED" : ""
        let subLabel = JourneyStyle.label("\(item.friendlyCategory) · Line \(item.line)\(refSuffix)\(changeBadge)", size: 10.5, secondary: !isChanged)
        if isChanged { subLabel.textColor = .systemGreen }
        subLabel.maximumNumberOfLines = 1
        let textStack = JourneyStyle.stack([nameLabel, subLabel], spacing: 1)
        let rowStack = JourneyStyle.stack([icon, textStack], vertical: false, spacing: 8)
        cell.addSubview(rowStack)
        JourneyStyle.pin(rowStack, to: cell, inset: 5)
        nameLabel.widthAnchor.constraint(equalTo: textStack.widthAnchor).isActive = true
        return cell
    }
}
