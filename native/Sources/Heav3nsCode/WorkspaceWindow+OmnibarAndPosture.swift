// [LAYER: UI]
import AppKit
import Foundation

extension WorkspaceWindow {
    func buildContextPanel() {
        contextPanel.orientation = .vertical; contextPanel.alignment = .leading; contextPanel.spacing = 10
        contextPanel.edgeInsets = NSEdgeInsets(top: 20, left: 14, bottom: 16, right: 14)
        let title = JourneyStyle.label("Task context", size: 16, weight: .semibold)
        openFileButton.target = self; openFileButton.action = #selector(showQuickOpen); openFileButton.bezelStyle = .rounded
        openFileButton.toolTip = "Open a workspace file by name or path (⌘P) · Command Palette (⌘K)"
        let heading = stack([title, NSView(), openFileButton])
        contextTabs.target = self; contextTabs.action = #selector(changeContext); contextTabs.selectedSegment = 0
        contextTabs.setAccessibilityLabel("Task context: Walkthrough, Changes or Run")
        browseContext.target = self; browseContext.action = #selector(toggleContextBrowser); browseContext.bezelStyle = .rounded
        walkthrough.onSelection = { [weak self] _ in self?.loadWalkthrough() }
        walkthrough.onOpenFile = { [weak self] path in self?.readFile(path) }
        walkthrough.onChanges = { [weak self] in self?.showChanges() }
        walkthrough.onOutput = { [weak self] id in self?.inspect(.run(id)) }
        walkthrough.onMoveProjectTask = { [weak self] task, status in self?.moveProjectTask(task, status: status) }
        walkthrough.onPreviousTaskPage = { [weak self] in
            guard let self, let previous = self.projectTaskPreviousOffsets.popLast() else { return }
            self.projectTaskOffset = previous; self.refreshProjectTasks()
        }
        walkthrough.onNextTaskPage = { [weak self] next in
            guard let self, next > self.projectTaskOffset else { return }
            self.projectTaskPreviousOffsets.append(self.projectTaskOffset); self.projectTaskOffset = next; self.refreshProjectTasks()
        }
        walkthrough.onProjectTaskFilters = { [weak self] filters in
            guard let self, self.projectTaskFilters != filters else { return }
            self.projectTaskFilters = filters; self.projectTaskOffset = 0; self.projectTaskPreviousOffsets = []; self.refreshProjectTasks()
        }
        walkthrough.onReview = { [weak self] in self?.showApprovalReview() }
        walkthrough.onRetryLoad = { [weak self] in self?.walkthroughLoaded = nil; self?.loadWalkthrough() }
        walkthrough.onContinue = { [weak self] continuation in self?.continueWork(continuation) }
        let rule = JourneyStyle.rule()
        projectRun.onState = { [weak self] in
            self?.checkpointWindow?.refreshAvailability()
            self?.adapt()
        }
        projectRun.onInAppPreviewChanged = { [weak self] url in
            guard let self else { return }
            if let url {
                let isReady = self.projectRun.isPreviewReady
                self.centerPreview.isHidden = false
                self.work.isHidden = true
                if self.centerPreview.currentURL != url || (isReady && self.centerPreview.isWaitingForServer) {
                    self.centerPreview.load(url: url, ready: isReady)
                }
                self.adapt()
            } else {
                self.centerPreview.isHidden = true
                self.centerPreview.clear()
                self.work.isHidden = false
                self.adapt()
            }
        }
        centerPreview.onStop = { [weak self] in self?.projectRun.stopFromPreview() }
        centerPreview.onClose = { [weak self] in self?.projectRun.closeInAppPreview() }
        centerPreview.onOpenExternal = { url in NSWorkspace.shared.open(url) }
        projectRun.onRepair = { [weak self] launch in self?.repairProject(launch) }
        projectRun.onShowRepair = { [weak self] run in self?.showProjectRepair(run) }
        projectRunScroll.documentView = projectRun; projectRunScroll.hasVerticalScroller = true; projectRunScroll.drawsBackground = false
        projectRun.widthAnchor.constraint(equalTo: projectRunScroll.contentView.widthAnchor).isActive = true
        projectRun.heightAnchor.constraint(greaterThanOrEqualTo: projectRunScroll.contentView.heightAnchor).isActive = true
        let fittingHeight = projectRun.heightAnchor.constraint(equalTo: projectRunScroll.contentView.heightAnchor); fittingHeight.priority = .defaultLow; fittingHeight.isActive = true
        projectRunScroll.setContentHuggingPriority(.init(1), for: .vertical)
        changesPanel.orientation = .vertical; changesPanel.alignment = .leading; changesPanel.spacing = 10
        let changesHeading = JourneyStyle.label("Workspace Changes", size: 13, weight: .semibold)
        let changesHint = JourneyStyle.label("Select a changed file in the Changes sidebar to inspect its diff or open it in the center editor.", size: 12, secondary: true)
        changesHint.maximumNumberOfLines = 4
        let openChangesBtn = JourneyButton("Browse Changes", symbol: "doc.text.magnifyingglass") { [weak self] in self?.showChanges() }
        openChangesBtn.bezelStyle = .rounded
        let openSourceControlBtn = JourneyButton("Source Control…", symbol: "arrow.triangle.branch") { [weak self] in self?.showSourceControl() }
        openSourceControlBtn.bezelStyle = .rounded
        changesPanel.addArrangedSubview(changesHeading)
        changesPanel.addArrangedSubview(changesHint)
        changesPanel.addArrangedSubview(JourneyStyle.stack([openChangesBtn, openSourceControlBtn], vertical: false, spacing: 8))
        changesPanel.isHidden = true
        [heading, contextTabs, rule, walkthrough, changesPanel, projectRunScroll].forEach(contextPanel.addArrangedSubview)
        for view in contextPanel.arrangedSubviews { view.widthAnchor.constraint(equalTo: contextPanel.widthAnchor, constant: -28).isActive = true }
        walkthrough.setContentHuggingPriority(.init(1), for: .vertical)
        changesPanel.setContentHuggingPriority(.init(1), for: .vertical)
    }

    @objc func stepPosture() {
        applyPosture(MeowAccSession.shared.nextAllowedPosture(after: activePosture), syncRemote: true)
    }

    func applyPosture(_ stop: ExecutionPostureStop, syncRemote: Bool = true) {
        let permitted = MeowAccSession.shared.clampedPosture(stop)
        postureGeneration &+= 1
        let gen = postureGeneration
        activePosture = permitted
        refreshPostureControl()
        updateStatus()
        guard syncRemote, client.isReady, !closing else { return }
        let source = client
        source.request("posture.set", params: ["posture": permitted.rawValue]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, self.postureGeneration == gen, !self.closing else { return }
            if case .success(let data) = result,
               let remoteSlug = data["posture"] as? String,
               let parsed = ExecutionPostureStop.parse(remoteSlug) {
                let effective = MeowAccSession.shared.clampedPosture(parsed)
                if effective != self.activePosture {
                    self.activePosture = effective
                    self.refreshPostureControl()
                    self.updateStatus()
                }
            }
        }
    }

    func refreshPostureControl() {
        postureButton.title = "Posture: \(activePosture.label)"
        postureButton.image = NSImage(systemSymbolName: activePosture.symbolName, accessibilityDescription: activePosture.label)
        postureButton.imagePosition = .imageLeading
        if MeowAccSession.shared.enforcementActive {
            let perms = MeowAccSession.shared.permissions
            postureButton.toolTip = "\(activePosture.summaryHint)\nPlan: \(perms.tierLabel) · Allowed: \(perms.allowedPostures.joined(separator: ", "))"
        } else {
            postureButton.toolTip = activePosture.summaryHint
        }
        postureButton.setAccessibilityLabel("Execution posture \(activePosture.label). Press Shift Tab to cycle.")
        refreshPlanPillControl()
    }

    func refreshPlanPillControl() {
        let status = MeowAccSession.shared.status
        guard status.authenticated else {
            planPillButton.isHidden = true
            return
        }
        planPillButton.isHidden = false
        planPillButton.title = status.membershipBadgeText
        planPillButton.image = NSImage(systemSymbolName: "checkmark.seal.fill", accessibilityDescription: status.planDisplayLabel)
        planPillButton.contentTintColor = .secondaryLabelColor
        planPillButton.imagePosition = .imageLeading
        planPillButton.toolTip = "\(status.membershipBadgeText) — \(status.upgradeActionTitle)"
        planPillButton.setAccessibilityLabel("\(status.membershipBadgeText). \(status.upgradeActionTitle)")
    }

    @objc func openWorkspaceBilling() {
        MeowAccSession.shared.openBillingInBrowser()
    }

    @objc func allowForSession() {
        if let request = currentApproval {
            resolveApproval(request, decision: "allow_session")
        }
    }

    @objc func undoLastTurn() {
        guard client.isReady, !hasWork, !closing, !switchingConversation else {
            showNotice("Finish or stop active work before undoing the last turn.")
            return
        }
        guard !undoPending else { return }
        undoPending = true
        let source = client
        let conversation = currentConversation
        source.request("turn.undo", params: ["force": false]) { [weak self, weak source] result in
            guard let self, let source, self.client === source else { return }
            self.undoPending = false
            guard self.currentConversation == conversation, !self.closing else { return }
            switch result {
            case .success(let data):
                if let err = data["error"] as? String, !err.isEmpty {
                    self.showNotice("Undo blocked to protect manual edits: \(err)")
                } else {
                    let count = (data["restoredCount"] as? Int) ?? (data["restored_count"] as? Int) ?? (data["restoredFiles"] as? [String])?.count ?? 0
                    self.receiptBar.isHidden = true
                    self.showNotice(count > 0 ? "Reverted \(count) file\(count == 1 ? "" : "s") from the last turn." : "No turn file mutations needed reverting.")
                    self.refreshNavigation()
                    if let file = self.inspectedFile { self.inspect(.file(file), addToHistory: false) }
                }
            case .failure(let error):
                self.showNotice(error.localizedDescription)
            }
        }
    }

    @objc func showRequestPreview() {
        guard client.isReady, !switchingConversation, !closing else { return }
        inspect(.requestPreview)
    }

    @objc func showTurnReceipts() {
        guard client.isReady, !switchingConversation, !closing else { return }
        inspect(.receipts)
    }

    func buildActions() -> [WorkspaceAction] {
        let nextAllowedPosture = MeowAccSession.shared.nextAllowedPosture(after: activePosture)
        var actions = [
            WorkspaceAction(title: "Cycle Execution Posture (\(activePosture.label) → \(nextAllowedPosture.label))", shortcut: "⇧⇥", keywords: ["posture", "mode", "plan", "ask", "accept edits", "auto", "full access", "shift tab"]) { [weak self] in self?.stepPosture() },
            WorkspaceAction(title: "Open Workspace…", shortcut: "⌘O", keywords: ["folder", "project"]) { NSApp.sendAction(#selector(ApplicationDelegate.openFolder), to: NSApp.delegate, from: nil) },
            WorkspaceAction(title: "Open Workspace in Terminal", shortcut: "", keywords: ["terminal", "shell", "zsh", "bash", "console", "documents"]) { [weak self] in self?.openWorkspaceInTerminal() },
            WorkspaceAction(title: "Open macOS Files & Folders Privacy Settings…", shortcut: "", keywords: ["privacy", "permissions", "tcc", "documents", "desktop", "terminal", "sandbox"]) { WorkspaceTerminalLauncher.openFilesAndFoldersPrivacySettings() },
            WorkspaceAction(title: "Focus Composer", shortcut: "⌘L", keywords: ["input", "prompt", "message"]) { [weak self] in self?.focusComposer() },
            WorkspaceAction(title: isVoiceDictationActive ? "Finish Voice Dictation" : "Voice Dictation (Speech-to-Text)", shortcut: "⇧⌘V", keywords: ["voice", "speech", "dictate", "dictation", "mic", "microphone", "stt", "speak", "talk"]) { [weak self] in self?.toggleVoiceDictation() },
            WorkspaceAction(title: isSpeechSynthesisActive ? "Stop Reading Assistant Reply" : "Read Latest Assistant Reply Aloud (TTS)", shortcut: "⌥⌘S", keywords: ["tts", "read", "aloud", "speak", "voice", "audio", "listen", "assistant"]) { [weak self] in self?.readLatestAssistantReply() },
            WorkspaceAction(title: "Show Chats", shortcut: "⇧⌘C", keywords: ["chat", "conversations", "threads", "sidebar"]) { [weak self] in self?.showChats() },
            WorkspaceAction(title: "Show Files", shortcut: "⌘1", keywords: ["code", "tree", "explorer"]) { [weak self] in self?.showFiles() },
            WorkspaceAction(title: "Show Changes", shortcut: "⌘2", keywords: ["diff", "git", "modified"]) { [weak self] in self?.showChanges() },
            WorkspaceAction(title: "Open Source Control Window…", shortcut: "⇧⌘G", keywords: ["git", "source control", "commit", "push", "branch", "graph"]) { [weak self] in self?.showSourceControl() },
            WorkspaceAction(title: "Show Recorded Runs", shortcut: "⌘3", keywords: ["history", "sessions"]) { [weak self] in self?.showSessions() },
            WorkspaceAction(title: "Show Walkthrough", shortcut: "⌘6", keywords: ["activity", "timeline", "steps"]) { [weak self] in self?.showWalkthrough() },
            WorkspaceAction(title: "Show Up Next", shortcut: "⌘4", keywords: ["queue", "pending instructions"]) { [weak self] in self?.showQueue() },
            WorkspaceAction(title: "Toggle Navigation", shortcut: "⌘B", keywords: ["sidebar", "panel"]) { [weak self] in self?.toggleNavigation() },
            WorkspaceAction(title: "Go to Line…", shortcut: "⌘G", keywords: ["jump", "line", "offset"]) { [weak self] in self?.showGoToLine() },
            WorkspaceAction(title: "Go to Symbol in File…", shortcut: "⇧⌘O", keywords: ["symbol", "declaration", "method", "function", "outline"]) { [weak self] in self?.showGoToSymbol() },
            WorkspaceAction(title: "Command Palette…", shortcut: "⌘K", keywords: ["commands", "palette", "omnibar", "actions"]) { [weak self] in self?.showCommandPalette() },
            WorkspaceAction(title: "Refresh Current Destination", shortcut: "", keywords: ["reload"]) { [weak self] in self?.refreshNavigation() }
        ]
        for stop in ExecutionPostureStop.allCases where stop != activePosture {
            let allowed = MeowAccSession.shared.allowsPosture(stop)
            let tierBadge = allowed ? "" : (stop == .fullAccess ? " (Enterprise)" : " (Native)")
            actions.append(WorkspaceAction(title: "Set Posture: \(stop.label)\(tierBadge)", shortcut: "", keywords: ["posture", "mode", stop.rawValue, stop.label.lowercased(), "plan", "upgrade"]) { [weak self] in
                guard let self else { return }
                if MeowAccSession.shared.allowsPosture(stop) {
                    self.applyPosture(stop, syncRemote: true)
                } else {
                    let reqCopy = stop == .fullAccess
                        ? "Full Access posture is included in Enterprise ($249/mo annual · up to 250 seats)."
                        : "Auto-Review posture, 4 native Mac Pods, and Agent Swarm are included in Native ($8/mo annual · $10/mo monthly) with 0% BYOK markup."
                    self.presentPlanUpgradeNotice(feature: "\(stop.label) Posture", requiredTierCopy: reqCopy)
                }
            })
        }
        if reasoningPicker.isEnabled { actions.insert(WorkspaceAction(title: "Change Reasoning Level…", shortcut: "", keywords: ["effort", "thinking", "speed", "depth"]) { [weak self] in self?.reasoningPicker.performClick(nil) }, at: 1) }
        if client.capabilities.contains("model-selection-v1") { actions.insert(WorkspaceAction(title: "Choose Model & Provider…", shortcut: "F3 / ⇧⌘M", keywords: ["switch", "change", "AI", "provider", "ollama", "anthropic", "claude", "openai", "codex", "gemini", "deepseek", "grok", "xai", "groq", "mistral", "qwen", "kimi", "moonshot", "glm", "zai", "openrouter", "nous", "f3"]) { [weak self] in self?.showModels() }, at: 1) }
        if !client.isReady, client.process?.isRunning != true, !closing { actions.insert(WorkspaceAction(title: "Reconnect Workspace", shortcut: "", keywords: ["connection", "retry", "recover"]) { [weak self] in self?.reconnect() }, at: 0) }
        if client.isReady, uncertainSubmission != nil, !checkingSubmission { actions.insert(WorkspaceAction(title: "Check Instruction Status", shortcut: "", keywords: ["retry", "submission", "recover"]) { [weak self] in self?.reconcileSubmission() }, at: 0) }
        actions.append(WorkspaceAction(title: "Project Library…", shortcut: "⌘0", keywords: ["projects", "open recent", "switch workspace"]) { [weak self] in self?.onProjects?() })
        actions.append(WorkspaceAction(title: "New Project…", shortcut: "⇧⌘N", keywords: ["create", "template", "scaffold"]) { NSApp.sendAction(#selector(ApplicationDelegate.createProject), to: NSApp.delegate, from: nil) })
        actions.append(WorkspaceAction(title: "ChatGPT Connection…", shortcut: "", keywords: ["account", "sign in", "authentication"]) { [weak self] in self?.onAccount?() })
        if MeowAccSession.shared.status.authenticated {
            let status = MeowAccSession.shared.status
            actions.append(WorkspaceAction(title: "\(status.upgradeActionTitle) (\(status.membershipBadgeText))", shortcut: "", keywords: ["account", "workspace", "meowacc"]) {
                MeowAccSession.shared.openBillingInBrowser()
            })
            actions.append(WorkspaceAction(title: "Refresh MEOW/ACC Account Status", shortcut: "", keywords: ["refresh", "sync", "account", "seat"]) { [weak self] in
                MeowAccSession.shared.refreshEntitlementNow()
                self?.showNotice("Refreshing MEOW/ACC account and workspace status…")
            })
        }
        actions.append(WorkspaceAction(title: "Sovereign Swarm Radar…", shortcut: "⌥⌘R", keywords: ["radar", "telemetry", "nodes", "edge", "latency", "swarm"]) {
            SwarmRadarWindow.shared.present()
        })
        if canOpenFile { actions.insert(WorkspaceAction(title: "Open File…", shortcut: "⌘P", keywords: ["find", "search", "quick open"]) { [weak self] in self?.showQuickOpen() }, at: 1) }
        if client.isReady {
            if client.capabilities.contains("joy-ci-gate-v1") {
                actions.insert(WorkspaceAction(title: "Run MEOW-JOY CI Gate", shortcut: "", keywords: ["meow", "joy", "ci", "gate", "spider", "rot", "lint", "architecture"]) { [weak self] in self?.runJoyCiGate() }, at: 1)
            }
            if client.capabilities.contains("meow-joy-native-v1") {
                actions.insert(WorkspaceAction(title: "Verify Documentation Sovereignty (MEOW-JOY)", shortcut: "", keywords: ["meow", "joy", "docs", "docs-check", "markdown", "links", "diataxis"]) { [weak self] in self?.runJoyDocsCheck() }, at: 2)
                actions.append(WorkspaceAction(title: "MEOW-JOY 5-Pillar Workspace Doctor", shortcut: "", keywords: ["meow", "joy", "doctor", "health", "pillars", "diagnostics", "architecture", "trust"]) { [weak self] in self?.runJoyDoctor() })
                actions.append(WorkspaceAction(title: "MEOW-JOY TRUST & INTEGRITY Security Scan", shortcut: "", keywords: ["meow", "joy", "trust", "security", "audit", "sec", "contention", "aba", "condvar", "supply-chain", "threats"]) { [weak self] in self?.runJoyTrustScan() })
                actions.append(WorkspaceAction(title: "MEOW-JOY TRUST Security Drift & §42 Diff", shortcut: "", keywords: ["meow", "joy", "trust", "diff", "drift", "regression", "ledger", "triggers"]) { [weak self] in self?.runJoyTrustDiff() })
                actions.append(WorkspaceAction(title: "MEOW-JOY TRUST §43 Zenith Review", shortcut: "", keywords: ["meow", "joy", "trust", "zenith", "review", "closure", "assurance", "ledger"]) { [weak self] in self?.runJoyTrustZenithReview() })
                actions.append(WorkspaceAction(title: "MEOW-JOY TRUST Executive Assurance Report", shortcut: "", keywords: ["meow", "joy", "trust", "report", "executive", "assurance", "compliance"]) { [weak self] in self?.runJoyTrustReport() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Visual Documentation Plan (Show, Less Tell)", shortcut: "", keywords: ["meow", "joy", "visual", "diagram", "svg", "mermaid", "pedagogy", "docs"]) { [weak self] in self?.runJoyVisualPlan() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Sweep & Seal Old Docs/Visuals (Preview)", shortcut: "", keywords: ["meow", "joy", "visual", "sweep", "archive", "seal", "version", "cleanup"]) { [weak self] in self?.runJoyVisualSweepPreview() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Verify Sealed Doc/Visual Archive", shortcut: "", keywords: ["meow", "joy", "archive", "seal", "blake3", "merkle", "verify", "tamper"]) { [weak self] in self?.runJoyVerifyArchive() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Bundled Skills Catalog", shortcut: "", keywords: ["meow", "joy", "skills", "trust-integrity", "visual-docs", "dogfood-qa", "zenith-long-horizon", "catalog"]) { [weak self] in self?.runJoySkillsCatalog() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Repo Rot & StabilityDoctor Audit", shortcut: "", keywords: ["meow", "joy", "rot", "doctor", "hotspots", "cycles", "gini", "architecture"]) { [weak self] in self?.runJoyRotDoctorAudit() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Architectural Intelligence Baseline", shortcut: "", keywords: ["meow", "joy", "arch", "baseline", "subsystems", "merkle", "graph", "unbounded"]) { [weak self] in self?.runJoyArchBaseline() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Architectural Remediation Proposals", shortcut: "", keywords: ["meow", "joy", "arch", "remediate", "outliers", "unbounded", "complexity", "zenith"]) { [weak self] in self?.runJoyArchRemediate() })
                actions.append(WorkspaceAction(title: "MEOW-JOY Surgical Heal Preview (Dry-Run)", shortcut: "", keywords: ["meow", "joy", "heal", "layer", "headers", "unused", "imports", "spi-112"]) { [weak self] in self?.runJoyHealPreview() })
            }
            if client.capabilities.contains("agent-profiles-v1") {
                for (pid, label) in [("joyzoning-architect", "Joyzoning Architect"), ("strict-ci", "Strict CI Guardian"), ("zenith-zero-rot", "Zenith Zero-Rot Guardian"), ("fast-patch", "Fast Patch"), ("research-readonly", "Research Read-Only")] {
                    actions.append(WorkspaceAction(title: "Set Profile: \(label)", shortcut: "", keywords: ["profile", "methodology", "joy", pid]) { [weak self] in self?.switchAgentProfile(pid) })
                }
            }
            actions.insert(WorkspaceAction(title: "Preview Outbound Request & KV-Cache Manifest", shortcut: "⇧⌘I", keywords: ["manifest", "request", "preview", "kv", "cache", "prefix", "tokens", "bytes"]) { [weak self] in self?.showRequestPreview() }, at: 2)
            actions.insert(WorkspaceAction(title: "Inspect Turn Receipts & Honest Cost Ledger", shortcut: "", keywords: ["receipts", "ledger", "cost", "billing", "tokens", "audit"]) { [weak self] in self?.showTurnReceipts() }, at: 3)
            if !hasWork {
                actions.insert(WorkspaceAction(title: "Undo Last Turn File Mutations", shortcut: "⌥⌘Z", keywords: ["undo", "revert", "rollback", "cas", "turn"]) { [weak self] in self?.undoLastTurn() }, at: 4)
            }
        }
        if client.isReady && (swarmDeferEnabled || swarmDeferred) {
            actions.insert(WorkspaceAction(title: swarmDeferred ? "Resume Agent Work" : "Defer Agent Work", shortcut: "", keywords: ["swarm", "pause", "resume", "safe boundary"]) { [weak self] in self?.toggleAgentDefer() }, at: 1)
        }
        if client.isReady {
            let swarmLockSuffix = MeowAccSession.shared.canAccessAgentSwarm ? "" : " (Native)"
            let reviewLockSuffix = MeowAccSession.shared.canRequestCriticalReview ? "" : " (Enterprise)"
            actions.insert(WorkspaceAction(title: "Command Recovery…", shortcut: "", keywords: ["terminal", "command", "reconcile", "uncertain", "receipt"]) { [weak self] in self?.showCommandRecovery() }, at: 1)
            actions.insert(WorkspaceAction(title: "Agent Swarm Settings…\(swarmLockSuffix)", shortcut: "", keywords: ["review", "legion", "defer", "agents", "swarm"]) { [weak self] in self?.showAgentSwarmSettings() }, at: 1)
            if criticalReviewEnabled {
                actions.insert(WorkspaceAction(title: "Review Latest Completion…\(reviewLockSuffix)", shortcut: "", keywords: ["critical", "adversarial", "audit", "swarm"]) { [weak self] in self?.requestCriticalReview() }, at: 1)
            }
            if legionEnabled { actions.insert(WorkspaceAction(title: "Engage Specialist Team…\(swarmLockSuffix)", shortcut: "", keywords: ["swarm", "legion", "delegate", "agents"]) { [weak self] in self?.engageSpecialists() }, at: 1) }
            actions.insert(WorkspaceAction(title: "Formation Status…", shortcut: "", keywords: ["swarm", "legion", "reports", "reconcile"]) { [weak self] in self?.showFormationStatus() }, at: 1)
            actions.insert(WorkspaceAction(title: "Formation History…", shortcut: "", keywords: ["swarm", "legion", "past reports", "reconcile"]) { [weak self] in self?.showFormationHistory() }, at: 1)
            actions.insert(WorkspaceAction(title: "Inspect Latest Specialist Stream…", shortcut: "", keywords: ["swarm", "legion", "transcript", "stream"]) { [weak self] in self?.showLatestSpecialistStream() }, at: 1)
        }
        if client.capabilities.contains("project-run-v1") { actions.insert(WorkspaceAction(title: "Run Project", shortcut: "⌘R") { [weak self] in self?.showProjectRun() }, at: 1) }
        if client.capabilities.contains("checkpoints-v1") { actions.insert(WorkspaceAction(title: "Checkpoints", shortcut: "⌘7") { [weak self] in self?.showCheckpoints() }, at: 1) }
        if canShowMemory { actions.insert(WorkspaceAction(title: "Conversation Memory…", shortcut: "⌘8", keywords: ["remember", "context", "facts", "preferences", "notes"]) { [weak self] in self?.showMemory() }, at: 1) }
        if canShowContext { actions.insert(WorkspaceAction(title: "Conversation Context", shortcut: "⌘9", keywords: ["history", "summary", "retained", "memory", "inspect", "prompt", "tokens", "budget", "tools", "routing"]) { [weak self] in self?.showContext() }, at: 1) }
        if canCheckCode { actions.insert(WorkspaceAction(title: "Check Code", shortcut: "⇧⌘K", keywords: ["spider", "joyzoning", "rust", "swift", "syntax", "imports", "cycles", "diagnostics"]) { [weak self] in self?.showCodeCheck() }, at: 1) }
        if canShowSavedState { actions.insert(WorkspaceAction(title: "Saved State", shortcut: "", keywords: ["history", "storage", "integrity", "recovery", "runtime"]) { [weak self] in self?.showSavedState() }, at: 1) }
        if canSwitchConversation { actions.insert(WorkspaceAction(title: "New Conversation", shortcut: "⌘N") { [weak self] in self?.newConversation() }, at: 1) }
        if hasWork { actions.insert(WorkspaceAction(title: "Stop All Work", shortcut: "⌘.") { [weak self] in self?.stop() }, at: 1) }
        if canReviewApproval { actions.insert(WorkspaceAction(title: "Review Request…", shortcut: "⌘5") { [weak self] in self?.showApprovalReview() }, at: 1) }
        if canDecideApproval {
            actions.insert(WorkspaceAction(title: "Allow Operation Once", shortcut: "⇧⌘A", keywords: ["approval", "permission", "allow", "run"]) { [weak self] in self?.allowOnce() }, at: 1)
            actions.insert(WorkspaceAction(title: "Allow Operation for Session", shortcut: "", keywords: ["approval", "session", "remember", "allow"]) { [weak self] in self?.allowForSession() }, at: 2)
            actions.insert(WorkspaceAction(title: "Deny Operation", shortcut: "⇧⌘D", keywords: ["approval", "reject", "cancel"]) { [weak self] in self?.deny() }, at: 3)
        }
        if canContinueWork, let continuation = WorkspaceContinuation.latest(in: runs) {
            actions.insert(WorkspaceAction(title: continuation.title, shortcut: "") { [weak self] in self?.continueWork(continuation) }, at: 0)
        }
        if showingInspector { actions.append(WorkspaceAction(title: "Reload Inspected Content", shortcut: "") { [weak self] in self?.refreshInspection() }) }
        if canMaximizeContext { actions.append(WorkspaceAction(title: isContextMaximized ? "Restore Task Context Size" : "Maximize Task Context", shortcut: "⌃⌘M", keywords: ["maximize", "expand", "context", "panel", "preview", "run", "inspect"]) { [weak self] in self?.toggleMaximizeContext() }) }
        if canShowWorkspaceHygiene {
            actions.append(WorkspaceAction(title: "Workspace Hygiene & Auto-Sweeper", shortcut: "", keywords: ["sweep", "hygiene", "cache", "disk", "target", "gc", "storage", "clean"]) { [weak self] in self?.showWorkspaceHygiene() })
            actions.append(WorkspaceAction(title: "Sweep Stale Build Caches Now", shortcut: "", keywords: ["sweep", "clean", "target", "cache", "reclaim", "disk", "gc"]) { [weak self] in self?.runWorkspaceHygieneSweepNow() })
            actions.append(WorkspaceAction(title: "Toggle Auto-Sweeper Schedule", shortcut: "", keywords: ["auto", "schedule", "sweep", "hygiene", "pause", "enable"]) { [weak self] in self?.toggleWorkspaceHygieneSchedule() })
        }
        if canInspectBack { actions.append(WorkspaceAction(title: "Back in Inspector", shortcut: "⌘[") { [weak self] in self?.inspectBack() }) }
        if canInspectForward { actions.append(WorkspaceAction(title: "Forward in Inspector", shortcut: "⌘]") { [weak self] in self?.inspectForward() }) }
        if canFindInInspection { actions.append(WorkspaceAction(title: "Find in Current Page", shortcut: "⌘F") { [weak self] in self?.findInInspection() }) }
        else if canFindInWalkthrough { actions.append(WorkspaceAction(title: "Filter Walkthrough Activity", shortcut: "⌘F", keywords: ["find", "search", "walkthrough", "activity"]) { [weak self] in self?.findInWalkthrough() }) }
        actions.append(WorkspaceAction(title: "MEOW/ACC Companion Atelier & Wardrobe…", shortcut: "⇧⌘E", keywords: ["companion", "nekomimi", "cat", "fashion", "outfit", "wardrobe", "atelier", "kuroha", "sora", "mikan", "yoru", "haku", "nori"]) { [weak self] in self?.showCompanionWardrobe() })
        actions.append(WorkspaceAction(title: "Multi-Agent Companion Workstations…", shortcut: "", keywords: ["workstations", "multi-agent", "concurrent", "tasks", "atelier", "overview"]) { [weak self] in self?.showMultiAgentWorkstations() })
        actions.append(WorkspaceAction(title: centerChessOpen ? "Return to Conversation from Chess" : "Open Meow/ACC Chess", shortcut: "⇧⌘J", keywords: ["game", "chess", "board", "play", "match", "puzzle", "fen", "pgn", "coach"]) { [weak self] in self?.toggleCenterChess() })
        actions.append(WorkspaceAction(title: "Attention Mode & Ergonomics…", shortcut: "", keywords: ["quiet", "focus", "companion", "interactive", "expanded", "motion", "accessibility", "adhd"]) { [weak self] in self?.showAttentionErgonomics() })
        actions.append(WorkspaceAction(title: "Toggle Companion Motion Pause", shortcut: "", keywords: ["pause", "animation", "reduce motion", "static", "calm"]) { [weak self] in self?.toggleCompanionMotionPause() })
        return actions
    }

    @objc func showActions() {
        guard let window, window.attachedSheet == nil else { return }
        palette?.cancelOperation(nil)
        let actions = buildActions()
        palette = ActionPalette(actions: actions); palette?.present(for: window)
    }

    @objc func showQuickOpen() { presentQuickOpen(mode: .files) }
    @objc func showGoToLine() { presentQuickOpen(mode: .line) }
    @objc func showGoToSymbol() { presentQuickOpen(mode: .symbols) }
    @objc func showCommandPalette() { presentQuickOpen(mode: .actions) }

    func presentQuickOpen(mode: OmnibarMode = .files) {
        let modeRequiresFileSearch = (mode == .files)
        guard (!modeRequiresFileSearch || canOpenFile), !closing, let window, window.attachedSheet == nil else { return }
        quickOpen?.dismiss(restoreFocus: false)
        let picker = QuickOpenWindow(folder: folder, search: { [weak self] query, refresh, completion in
            guard let self, !self.closing, self.canOpenFile else {
                completion(.success(["entries": [], "matched": 0, "more": false, "scanLimited": false, "scope": "workspace"]))
                return
            }
            self.client.request("files.search", params: ["query": query, "refresh": refresh], completion: completion)
        }, actions: buildActions(), symbols: { [weak self] in
            guard let self else { return [] }
            let text = self.inspection.string as NSString
            return self.declarations.enumerated().map { index, decl in
                let safeLocation = min(decl.range.location, text.length)
                let prefix = text.substring(to: safeLocation)
                let line = prefix.reduce(1) { $1 == "\n" ? $0 + 1 : $0 }
                let parts = decl.title.split(separator: " ").map(String.init)
                let kind = parts.dropLast().joined(separator: " ").isEmpty ? "Declaration" : parts.dropLast().joined(separator: " ")
                let name = parts.last ?? decl.title
                return (name: name, kind: kind, line: line, index: index)
            }
        }, checkpoints: { [weak self] in
            guard let self else { return [] }
            var seen = Set<String>(); var result = [OmnibarCheckpointItem]()
            for run in self.runs.reversed() {
                let text = String((run["text"] as? String ?? "Instruction").replacingOccurrences(of: "\n", with: " ").prefix(60))
                if let after = run["checkpointAfter"] as? String, !after.isEmpty, seen.insert(after).inserted { result.append(OmnibarCheckpointItem(id: after, title: "After: \(text)", detail: "Checkpoint \(String(after.prefix(8)))")) }
                if let before = run["checkpointBefore"] as? String, !before.isEmpty, seen.insert(before).inserted { result.append(OmnibarCheckpointItem(id: before, title: "Before: \(text)", detail: "Checkpoint \(String(before.prefix(8)))")) }
            }
            return result
        }, lines: { [weak self] in
            guard let self, !self.inspection.string.isEmpty else { return [] }
            return (self.inspection.string as NSString).components(separatedBy: "\n")
        }, open: { [weak self] path in self?.readFile(path) })
        picker.onSelectSymbol = { [weak self] index in
            guard let self, self.declarations.indices.contains(index) else { return }
            self.centerChessOpen = false; self.centerInspectorOpen = true; self.adapt()
            let range = self.declarations[index].range
            let textLength = (self.inspection.string as NSString).length
            guard range.location != NSNotFound, range.location <= textLength else { return }
            let safeRange = NSRange(location: range.location, length: min(range.length, textLength - range.location))
            self.inspection.setSelectedRange(safeRange); self.inspection.scrollRangeToVisible(safeRange)
            self.window?.makeFirstResponder(self.inspection)
        }
        picker.onSelectCheckpoint = { [weak self] checkpoint in self?.openCheckpoints(selected: checkpoint) }
        picker.onSelectLine = { [weak self] line, col in self?.goToLine(line, column: col) }
        quickOpen = picker
        quickOpen?.present(for: window, mode: mode)
    }
}

