// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

final class StudioProjectsTests: XCTestCase {
    @MainActor
    func testLeftSidebarReplacesTeamRosterWithDiscordStyleProjectsRailAndHidesKanban() {
        _ = NSApplication.shared
        let rail = HomeNavigationRailView(showSwarmRadar: false, initialCollapsed: false)
        defer { rail.dispose() }

        rail.apply(
            destination: .bots,
            projects: [],
            activeProjectId: nil,
            isProjectDraftActive: false,
            kanban: .empty,
            orgSubtitle: "Sovereign Studio"
        )

        func findLabels(in root: NSView) -> [NSTextField] {
            var out = [NSTextField]()
            if let tf = root as? NSTextField { out.append(tf) }
            for sub in root.subviews { out.append(contentsOf: findLabels(in: sub)) }
            return out
        }
        func findButtons(in root: NSView) -> [NSButton] {
            var out = [NSButton]()
            if let b = root as? NSButton { out.append(b) }
            for sub in root.subviews { out.append(contentsOf: findButtons(in: sub)) }
            return out
        }
        func findProjectServers(in root: NSView) -> [ProjectServerIconButton] {
            var out = [ProjectServerIconButton]()
            if let p = root as? ProjectServerIconButton { out.append(p) }
            for sub in root.subviews { out.append(contentsOf: findProjectServers(in: sub)) }
            return out
        }

        // No TEAM header, no initial team icons, and no Kanban button in the left rail.
        XCTAssertNil(findLabels(in: rail).first { $0.stringValue.hasPrefix("TEAM") })
        XCTAssertNotNil(findLabels(in: rail).first { $0.stringValue == "PROJECTS" })
        XCTAssertTrue(findProjectServers(in: rail).isEmpty)
        XCTAssertFalse(HomeDestination.visibleCases.contains(.board))
        XCTAssertNil(findButtons(in: rail).first { $0.title.contains("Kanban") })

        // Adding projects renders Discord-style server icon badges with monograms.
        let p1 = StudioProjectRecord(id: "proj-1", title: "Coffee Brand Launch", phase: .proposed)
        let p2 = StudioProjectRecord(id: "proj-2", title: "Pitch Deck", phase: .executing)
        XCTAssertEqual(p1.serverMonogram, "CB")
        XCTAssertEqual(p2.serverMonogram, "PD")

        rail.apply(
            destination: .bots,
            projects: [p1, p2],
            activeProjectId: "proj-1",
            isProjectDraftActive: false,
            kanban: .empty,
            orgSubtitle: "Sovereign Studio"
        )
        XCTAssertNotNil(findLabels(in: rail).first { $0.stringValue == "PROJECTS · 2" })
        let servers = findProjectServers(in: rail)
        XCTAssertEqual(servers.map(\.projectId), ["proj-1", "proj-2"])
    }

    @MainActor
    func testDirectChatIsPureConversationalAndProjectsUseTeamBuilderOnboardingAndContainment() throws {
        _ = NSApplication.shared
        XCTAssertTrue(RuntimeClient.isInspectionMethod("projects.list"))
        XCTAssertTrue(RuntimeClient.isInspectionMethod("projects.thread"))
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.launch"))
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.abort"))
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.archive"))
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.setWorkspace"))

        let runtime = SharedStudioRuntime(client: RuntimeClient())
        defer { runtime.dispose() }
        let ideStub = NSView()
        let home = StudioHomeContainerView(
            runtime: runtime,
            ideHubView: ideStub,
            orgSubtitle: "Agency · Studio",
            showSwarmRadar: false,
            startRuntimeImmediately: false
        )
        defer { home.dispose() }

        func findLabels(in root: NSView) -> [NSTextField] {
            var out = [NSTextField]()
            if let tf = root as? NSTextField { out.append(tf) }
            for sub in root.subviews { out.append(contentsOf: findLabels(in: sub)) }
            return out
        }
        func findButtons(in root: NSView) -> [NSButton] {
            var out = [NSButton]()
            if let b = root as? NSButton { out.append(b) }
            for sub in root.subviews { out.append(contentsOf: findButtons(in: sub)) }
            return out
        }

        // Initial startup window is pure ChatGPT-like Direct Chat — no Auto-Pilot, no task formation,
        // no swarming controls, and no Project mode active yet.
        XCTAssertNil(runtime.activeProjectId)
        XCTAssertFalse(runtime.projectDraftMode)
        XCTAssertNil(findButtons(in: home.botChatView).first { $0.title == "Auto-Pilot" })
        XCTAssertNil(findButtons(in: home.botChatView).first { $0.title == "Queue in Background" })
        XCTAssertNotNil(findLabels(in: home.botChatView).first { $0.stringValue.contains("Direct Chat · conversational & native tools") })
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title.contains("Observe my Mac screen") })

        // Clicking '+' under Projects opens the singular chat window with Team Builder onboarding &
        // walkthrough discovery prompts.
        runtime.enterNewProjectDraft()
        XCTAssertEqual(home.activeDestination, .bots)
        XCTAssertTrue(runtime.projectDraftMode)
        XCTAssertNotNil(findLabels(in: home.botChatView).first { $0.stringValue.contains("TEAM BUILDER · ONBOARDING & DISCOVERY") })
        XCTAssertNotNil(findLabels(in: home.botChatView).first { $0.stringValue.contains("Let's scope your project together") })
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title.contains("Walk me through scoping an idea from scratch") })

        // Simulate project creation + Team Builder proposal inside the singular chat window.
        runtime.pendingDraftProjectPrompt = "Launch a specialty coffee brand and landing page"
        runtime.handleProjectUpdatedEvent([
            "created": true,
            "project": [
                "id": "proj-coffee-1",
                "title": "Coffee Brand Launch",
                "phase": "proposed",
                "brief": "Positioning, copy, and landing page for a local specialty coffee brand.",
                "proposedTeam": [
                    ["id": "brand-strategist", "name": "Brand Strategist", "role": "Positioning & brand voice", "skills": ["branding"]],
                    ["id": "web-builder", "name": "Web Builder", "role": "Landing page & storefront", "skills": ["web"]]
                ],
                "workspacePath": "/tmp/coffee-brand-launch",
                "missionId": "mission-coffee-7",
                "threadKey": "project-proj-coffee-1-lead",
                "autoPromoted": false,
                "createdAtMs": 1000,
                "updatedAtMs": 2000
            ]
        ])
        runtime.consumePendingDraftPrompt(
            for: "proj-coffee-1",
            fallbackPrompt: "Launch a specialty coffee brand and landing page",
            autoPromoted: false
        )
        runtime.handleProjectThreadUpdatedEvent([
            "projectId": "proj-coffee-1",
            "reply": "Here is the tailored brief and agency team. Ready to launch?",
            "badge": "Proposal Ready",
            "phase": "proposed"
        ])

        XCTAssertEqual(runtime.activeProjectId, "proj-coffee-1")
        XCTAssertFalse(runtime.projectDraftMode)
        XCTAssertTrue(runtime.threads["ceo-parent"]?.isEmpty ?? true)
        XCTAssertEqual(runtime.projectThreads["proj-coffee-1"]?.count, 2)

        // Mission-owned bot.threadUpdated closeout MUST NOT leak into MAJO's Direct Chat!
        runtime.handleIncomingBotThreadUpdate(botId: "ceo-parent", payload: [
            "streamLane": "job",
            "silent": false,
            "isCeoCloseout": true,
            "missionId": "mission-coffee-7",
            "projectId": "proj-coffee-1",
            "reply": "Project closeout should stay strictly in project thread"
        ])
        XCTAssertTrue(runtime.threads["ceo-parent"]?.isEmpty ?? true)

        // Inline Proposal Card + touchless project options menu (Open Folder & Archive; ZERO manual folder setup).
        XCTAssertNotNil(findLabels(in: home.botChatView).first { $0.stringValue.contains("TEAM PROPOSAL · READY TO LAUNCH") })
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title == "Launch Team" })
        let actionTitles = home.botChatView.buildProjectActionsMenu().items.map(\.title)
        XCTAssertTrue(actionTitles.contains("Open Project Folder in Finder"))
        XCTAssertTrue(actionTitles.contains("Sync Folder Changes"))
        XCTAssertTrue(actionTitles.contains("Rename Project…"))
        XCTAssertFalse(actionTitles.contains("Attach Existing Folder…"))
        XCTAssertTrue(actionTitles.contains { $0.contains("Archive 'Coffee Brand Launch'") })

        // Executing project renders inline Pause, Stop, and Open Folder controls AND scopes escalations
        // exclusively to its own missionId (never bleeding into Direct Chat!).
        let projectAutopilotSnap = try XCTUnwrap(StudioAutopilotSnapshot([
            "activeMissionId": "mission-coffee-7",
            "missions": [
                [
                    "id": "mission-coffee-7",
                    "objective": "Coffee Brand Launch",
                    "status": "running",
                    "activeJobIds": ["j1"],
                    "completedJobIds": []
                ]
            ],
            "escalations": [
                [
                    "id": "esc-coffee-1",
                    "missionId": "mission-coffee-7",
                    "botId": "ceo-parent",
                    "gateKind": "auth",
                    "title": "Connect Registrar",
                    "detail": "Domain token required",
                    "resolved": false
                ]
            ]
        ]))
        let executingCoffee = StudioProjectRecord(
            id: "proj-coffee-1",
            title: "Coffee Brand Launch",
            phase: .executing,
            brief: "Launch",
            proposedTeam: [StudioProjectTeamMember(id: "brand", name: "Brand Strategist", role: "Positioning")],
            workspacePath: "/tmp/coffee-brand-launch",
            missionId: "mission-coffee-7"
        )
        home.botChatView.apply(
            bot: StudioBotProfile.defaults[0],
            messages: [StudioBotMessage(id: "m1", isUser: true, text: "Go", badge: nil, timestamp: Date())],
            kanban: .empty,
            autopilot: projectAutopilotSnap,
            isWorking: false,
            projects: [executingCoffee],
            activeProject: executingCoffee,
            projectDraftMode: false
        )
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title == "Pause" })
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title == "Stop" })
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title == "Open Folder" })
        XCTAssertNotNil(findLabels(in: home.botChatView).first { $0.stringValue.contains("Connect Registrar") && !$0.isHiddenOrHasHiddenAncestor })

        // In Direct Chat, Project A's escalation MUST stay hidden (zero cross-session bleed!).
        home.botChatView.apply(
            bot: StudioBotProfile.defaults[0],
            messages: [],
            kanban: .empty,
            autopilot: projectAutopilotSnap,
            isWorking: false,
            projects: [executingCoffee],
            activeProject: nil,
            projectDraftMode: false
        )
        let escLabelInDirect = findLabels(in: home.botChatView).first { $0.stringValue.contains("Connect Registrar") }
        XCTAssertTrue(escLabelInDirect == nil || escLabelInDirect?.isHiddenOrHasHiddenAncestor == true)

        // Completed project renders Deliverables Card with Open Folder CTA.
        runtime.handleProjectUpdatedEvent([
            "project": [
                "id": "proj-coffee-1",
                "title": "Coffee Brand Launch",
                "phase": "completed",
                "brief": "Done.",
                "workspacePath": "/tmp/coffee-brand-launch",
                "missionId": "mission-coffee-7",
                "threadKey": "project-proj-coffee-1-lead",
                "createdAtMs": 1000,
                "updatedAtMs": 3000
            ]
        ])
        XCTAssertNotNil(findLabels(in: home.botChatView).first { $0.stringValue.contains("Project completed") })
        XCTAssertNotNil(findButtons(in: home.botChatView).first { $0.title == "Open Folder" })

        // Render-fingerprint stability proof: repeated unrelated state ticks MUST NOT tear down messagesStack!
        let stableMsgs = [StudioBotMessage(id: "stable-1", isUser: true, text: "Stable message", badge: nil, timestamp: Date())]
        home.botChatView.apply(
            bot: StudioBotProfile.defaults[0],
            messages: stableMsgs,
            kanban: .empty,
            autopilot: .empty,
            isWorking: false,
            projects: [executingCoffee],
            activeProject: executingCoffee,
            projectDraftMode: false
        )
        let rebuildsBefore = home.botChatView.messagesRebuildCount
        for _ in 0..<5 {
            home.botChatView.apply(
                bot: StudioBotProfile.defaults[0],
                messages: stableMsgs,
                kanban: .empty,
                autopilot: .empty,
                isWorking: false,
                projects: [executingCoffee],
                activeProject: executingCoffee,
                projectDraftMode: false
            )
        }
        XCTAssertEqual(home.botChatView.messagesRebuildCount, rebuildsBefore)
        home.botChatView.apply(
            bot: StudioBotProfile.defaults[0],
            messages: stableMsgs + [StudioBotMessage(id: "stable-2", isUser: false, text: "Reply", badge: nil, timestamp: Date())],
            kanban: .empty,
            autopilot: .empty,
            isWorking: false,
            projects: [executingCoffee],
            activeProject: executingCoffee,
            projectDraftMode: false
        )
        XCTAssertEqual(home.botChatView.messagesRebuildCount, rebuildsBefore + 1)
    }

    @MainActor
    func testTouchlessDirectChatSessionsAndMethodClassification() {
        // 1. Direct Chat & Project rename RPC method classification prevents control/inspection misrouting.
        XCTAssertTrue(RuntimeClient.isInspectionMethod("direct.list"))
        XCTAssertTrue(RuntimeClient.isInspectionMethod("direct.thread"))
        XCTAssertTrue(RuntimeClient.isControlMethod("direct.archive"))
        XCTAssertTrue(RuntimeClient.isControlMethod("direct.rename"))
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.rename"))
        XCTAssertFalse(RuntimeClient.isInspectionMethod("direct.chat"))

        // 2. Touchless Direct Chat sessions: Turn 1 auto-creates & activates session without
        //    duplicate user messages, populates `Chats (N)` menu, and exposes live `Files (N)` pill.
        let runtime = SharedStudioRuntime(studioFolder: URL(fileURLWithPath: "/tmp/heav3ns-direct-sessions-test"))
        let home = StudioHomeContainerView(
            runtime: runtime,
            ideHubView: NSView(),
            orgSubtitle: "Test",
            startRuntimeImmediately: false
        )
        defer { home.dispose() }

        runtime.pendingDraftDirectPrompt = "Summarize my desktop screenshots"
        runtime.handleDirectSessionUpdatedEvent([
            "created": true,
            "session": [
                "id": "direct-sess-1",
                "title": "Summarize my desktop screenshots",
                "threadKey": "direct-direct-sess-1",
                "workspacePath": "/tmp/MAJO/Direct Chat",
                "archived": false,
                "createdAtMs": 1000,
                "updatedAtMs": 2000
            ]
        ])
        // Duplicate call with same prompt must be idempotent (never double-appends user bubble).
        runtime.consumePendingDraftDirectPrompt(
            for: "direct-sess-1",
            fallbackPrompt: "Summarize my desktop screenshots"
        )
        runtime.handleDirectThreadUpdatedEvent([
            "sessionId": "direct-sess-1",
            "reply": "I inspected your screenshots and saved summary.md in Desktop/MAJO/Direct Chat.",
            "outcome": "Completed",
            "fileCount": 3,
            "recentFiles": [
                [
                    "name": "summary.md",
                    "path": "/tmp/MAJO/Direct Chat/summary.md",
                    "sizeBytes": 4300,
                    "modifiedAtMs": 2000,
                    "isDir": false
                ]
            ]
        ])

        XCTAssertEqual(runtime.activeDirectSessionId, "direct-sess-1")
        XCTAssertEqual(runtime.directChatWorkspacePath, "/tmp/MAJO/Direct Chat")
        XCTAssertEqual(runtime.directChatFileCount, 3)
        XCTAssertEqual(runtime.directChatRecentFiles.count, 1)
        XCTAssertEqual(runtime.directThreads["direct-sess-1"]?.count, 2)
        XCTAssertFalse(runtime.workingDirectSessionIds.contains("direct-sess-1"))

        home.renderState()
        XCTAssertEqual(home.botChatView.openFolderBtn.title, "Files (3) ▾")
        let filesMenuTitles = home.botChatView.buildDeliverablesMenu().items.map { $0.title }
        XCTAssertTrue(filesMenuTitles.contains { $0.contains("summary.md") && $0.contains("4.2 KB") })
        XCTAssertTrue(filesMenuTitles.contains("Open Folder in Finder"))
        XCTAssertTrue(filesMenuTitles.contains("Copy Folder Path"))

        // Menu-bar / keyboard shortcuts switch cleanly between Direct Chat (⌘N) and Team Builder (⇧⌘N).
        home.startNewProjectFromShortcut()
        XCTAssertTrue(runtime.projectDraftMode)
        XCTAssertNil(runtime.activeProjectId)
        home.startNewDirectChatFromShortcut()
        XCTAssertFalse(runtime.projectDraftMode)
        XCTAssertNil(runtime.activeDirectSessionId)
        runtime.selectDirectSession("direct-sess-1")
        home.renderState()
        let directMenuTitles = home.botChatView.buildDirectChatsMenu().items.map { $0.title }
        XCTAssertTrue(directMenuTitles.contains("+ New Chat"))
        XCTAssertTrue(directMenuTitles.contains("Summarize my desktop screenshots"))
        XCTAssertTrue(directMenuTitles.contains("Rename 'Summarize my desktop screenshots'…"))
        XCTAssertTrue(directMenuTitles.contains("Open Files Folder in Finder"))
        XCTAssertTrue(directMenuTitles.contains("Archive 'Summarize my desktop screenshots'"))

        // 3. Discord-style Project rail: zero-flicker fingerprint stability + right-click context menu!
        let sampleProj = StudioProjectRecord(
            id: "proj-brand-1",
            title: "Brand Launch",
            phase: .proposed,
            brief: "Launch",
            workspacePath: "/tmp/MAJO/Projects/Brand Launch"
        )
        home.navRail.apply(
            destination: .bots,
            projects: [sampleProj],
            activeProjectId: nil,
            isProjectDraftActive: false,
            kanban: .empty,
            orgSubtitle: "Test"
        )
        let railRebuildsBefore = home.navRail.projectServerRebuildCount
        for _ in 0..<5 {
            home.navRail.apply(
                destination: .bots,
                projects: [sampleProj],
                activeProjectId: nil,
                isProjectDraftActive: false,
                kanban: .empty,
                orgSubtitle: "Test"
            )
        }
        XCTAssertEqual(
            home.navRail.projectServerRebuildCount,
            railRebuildsBefore,
            "Unchanged Projects rail ticks MUST NOT tear down/rebuild server icons"
        )

        let serverBtn = ProjectServerIconButton(
            projectId: sampleProj.id,
            title: sampleProj.title,
            monogram: sampleProj.serverMonogram,
            stageText: sampleProj.phase.displayLabel,
            accentHex: sampleProj.serverAccentHex,
            stageColor: StudioTheme.warmAccent,
            isSelected: false,
            isCollapsed: true,
            onTap: {},
            onOpenFolder: {},
            onRename: {},
            onArchive: {}
        )
        defer { serverBtn.dispose() }
        let ctxTitles = serverBtn.buildContextMenu()?.items.map { $0.title } ?? []
        XCTAssertTrue(ctxTitles.contains("Open Folder in Finder"))
        XCTAssertTrue(ctxTitles.contains("Rename Project…"))
        XCTAssertTrue(ctxTitles.contains("Archive 'Brand Launch'"))

        // Starting a fresh Direct Chat clears activeDirectSessionId cleanly without touching projects.
        runtime.startNewDirectChat()
        XCTAssertNil(runtime.activeDirectSessionId)
        XCTAssertNil(runtime.activeProjectId)
        XCTAssertFalse(runtime.projectDraftMode)

        // Archiving removes the session cleanly from the switcher AND evicts its cached thread!
        runtime.handleDirectSessionArchivedEvent(["sessionId": "direct-sess-1"])
        XCTAssertTrue(runtime.directSessions.isEmpty)
        XCTAssertNil(runtime.directThreads["direct-sess-1"])

        // 4. Double-submit creation barrier + bounded sweeper + project bridge & reconciliation verification:
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.sweep"))
        XCTAssertTrue(RuntimeClient.isControlMethod("projects.reconcile"))
        XCTAssertTrue(RuntimeClient.isInspectionMethod("projects.bridge"))
        runtime.isCreatingDirectSession = true
        for i in 1...6 {
            runtime.sendDirectSessionMessage(prompt: "Rapid message \(i)")
        }
        XCTAssertEqual(
            runtime.queuedDirectDraftPrompts.count,
            4,
            "Double-submit barrier must queue rapid Turn-1 messages and cap bursts at 4"
        )
        runtime.startNewDirectChat()
        XCTAssertFalse(runtime.isCreatingDirectSession)
        XCTAssertTrue(runtime.queuedDirectDraftPrompts.isEmpty)

        // Archiving a project evicts cached threads, file counts, and recent files!
        runtime.upsertProjectRecord(sampleProj)
        runtime.projectThreads[sampleProj.id] = [StudioBotMessage(id: "x1", isUser: true, text: "Hi", badge: nil, timestamp: Date())]
        runtime.projectFileCounts[sampleProj.id] = 2
        runtime.projectRecentFiles[sampleProj.id] = [StudioDeliverableFile(name: "a.md", path: "/tmp/a.md")]
        runtime.handleProjectArchivedEvent(["projectId": sampleProj.id])
        XCTAssertNil(runtime.projectThreads[sampleProj.id])
        XCTAssertNil(runtime.projectFileCounts[sampleProj.id])
        XCTAssertNil(runtime.projectRecentFiles[sampleProj.id])
    }
}
