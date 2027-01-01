// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

final class StudioHomeTests: XCTestCase {
    @MainActor
    func testStudioHomeDefaultsToBotChatAndSwitchesAcrossKanbanIdeAndOverlay() {
        _ = NSApplication.shared
        let runtime = SharedStudioRuntime(client: RuntimeClient())
        defer { runtime.dispose() }
        let ideStub = NSView()
        let home = StudioHomeContainerView(
            runtime: runtime,
            ideHubView: ideStub,
            orgSubtitle: "Northstar · Studio",
            showSwarmRadar: true,
            startRuntimeImmediately: false
        )
        defer { home.dispose() }

        XCTAssertEqual(home.activeDestination, .bots)
        XCTAssertEqual(home.activeBotId, "ceo-parent")
        XCTAssertEqual(StudioBotProfile.defaults.first?.name, "MAJO")
        XCTAssertFalse(home.botChatView.isHidden)
        XCTAssertTrue(home.kanbanBoardView.isHidden)
        XCTAssertTrue(ideStub.isHidden)
        XCTAssertTrue(home.overlayStudioView.isHidden)

        // Switching to Kanban exposes 4-column board
        home.selectDestination(.board)
        XCTAssertEqual(home.activeDestination, .board)
        XCTAssertFalse(home.kanbanBoardView.isHidden)
        XCTAssertTrue(home.botChatView.isHidden)

        // Switching to IDE exposes IDE Project Hub
        home.selectDestination(.ide)
        XCTAssertEqual(home.activeDestination, .ide)
        XCTAssertFalse(ideStub.isHidden)
        XCTAssertTrue(home.kanbanBoardView.isHidden)

        // Switching to Overlay exposes Hands-Free & Window Overlay Studio without auto-launching HUD
        home.selectDestination(.overlay)
        XCTAssertEqual(home.activeDestination, .overlay)
        XCTAssertFalse(home.overlayStudioView.isHidden)
        XCTAssertNil(runtime.overlayCoordinator, "OverlayCoordinator must stay lazy until explicitly engaged")

        // Selecting a bot switches back to Bots Home focused on that bot
        home.selectBot("code-architect")
        XCTAssertEqual(home.activeDestination, .bots)
        XCTAssertEqual(home.activeBotId, "code-architect")
        XCTAssertFalse(home.botChatView.isHidden)
    }

    @MainActor
    func testKanbanSnapshotAndBotModelsParseSharedMacLocksAndReviewCards() {
        let payload: [String: Any] = [
            "revision": 7,
            "total": 2,
            "guiQueuePaused": false,
            "humanOverrideActive": false,
            "guiLockHolder": [
                "resource": "computer:gui",
                "owner": "bot:desktop-automator:job:j1",
                "expiresAtMs": 9_999_999
            ],
            "locks": [
                ["resource": "computer:gui", "owner": "bot:desktop-automator:job:j1", "expiresAtMs": 9_999_999]
            ],
            "cards": [
                [
                    "id": "j1",
                    "botId": "desktop-automator",
                    "botName": "Desktop Automator",
                    "title": "Submit invoice in browser",
                    "column": "review",
                    "queueState": "active",
                    "priority": 10,
                    "requiresGui": true,
                    "tags": ["gui"],
                    "pendingApprovalId": "appr-99"
                ],
                [
                    "id": "j2",
                    "botId": "code-architect",
                    "botName": "Code Architect",
                    "title": "Run cargo test",
                    "column": "in_progress",
                    "queueState": "active",
                    "priority": 0,
                    "requiresGui": false,
                    "tags": ["ci"]
                ]
            ]
        ]

        let snap = StudioKanbanSnapshot(payload)
        XCTAssertNotNil(snap)
        XCTAssertEqual(snap?.revision, 7)
        XCTAssertEqual(snap?.guiLockHolder?.resource, "computer:gui")
        XCTAssertEqual(snap?.cards.count, 2)
        XCTAssertEqual(snap?.cards.first?.column, .review)
        XCTAssertEqual(snap?.cards.first?.pendingApprovalId, "appr-99")
        XCTAssertEqual(snap?.cards.last?.column, .inProgress)

        let bbPayload: [String: Any] = [
            "blackboard": [
                "epoch": 4,
                "codeMutationsSinceDocSync": 2,
                "dirtyCodePaths": ["src/core/engine.rs", "src/ui/rpc_bots.rs"],
                "contracts": [
                    [
                        "id": "ct-1",
                        "botId": "code-architect",
                        "category": "api",
                        "title": "Blackboard RPC contract",
                        "summary": "Added blackboard.snapshot & post",
                        "files": ["src/ui/rpc_bots.rs"]
                    ]
                ]
            ],
            "activeLocks": [
                ["resource": "file:src/core/engine.rs", "owner": "bot:code-architect", "expiresAtMs": 9_999_999]
            ]
        ]
        let bb = StudioBlackboardSnapshot(bbPayload)
        XCTAssertNotNil(bb)
        XCTAssertEqual(bb?.epoch, 4)
        XCTAssertEqual(bb?.codeMutationsSinceDocSync, 2)
        XCTAssertEqual(bb?.contracts.count, 1)
        XCTAssertEqual(bb?.contracts.first?.title, "Blackboard RPC contract")
        XCTAssertEqual(bb?.activeLocks.first?.resource, "file:src/core/engine.rs")

        let apPayload: [String: Any] = [
            "autopilot": [
                "epoch": 3,
                "activeMissionId": "mission-1-42",
                "missions": [
                    [
                        "id": "mission-1-42",
                        "objective": "Ship dark mode theme",
                        "status": "awaiting_user_gate",
                        "hiredBotIds": ["swift-ui-specialist"],
                        "activeJobIds": ["j-1"],
                        "completedJobIds": ["j-0"],
                        "handoffLedger": [
                            [
                                "id": "hl-1",
                                "targetBotId": "swift-ui-specialist",
                                "title": "Implement dark studio tokens",
                                "status": "active",
                                "docsDigest": "wiki-deadbeef",
                                "scope": [
                                    "ownedFiles": ["native/Sources/Heav3nsCode/Home/StudioTheme.swift"],
                                    "allowedZones": ["UI"],
                                    "maxContextTokens": 12000
                                ],
                                "scopeViolations": []
                            ]
                        ],
                        "phasePlan": [
                            "planId": "pplan-mission-1-42",
                            "autoRollEnabled": true,
                            "totalRolls": 1,
                            "phases": [
                                [
                                    "id": "phase-1",
                                    "index": 1,
                                    "title": "Phase 1 · Discovery",
                                    "status": "passed",
                                    "passNumber": 1,
                                    "maxPasses": 3,
                                    "contextBudgetTokens": 48000,
                                    "allocatedContextTokens": 0,
                                    "milestones": [
                                        ["id": "M1.1", "title": "Docs Brief", "status": "completed"]
                                    ]
                                ],
                                [
                                    "id": "phase-2",
                                    "index": 2,
                                    "title": "Phase 2 · Implementation",
                                    "status": "active",
                                    "passNumber": 1,
                                    "maxPasses": 3,
                                    "contextBudgetTokens": 64000,
                                    "allocatedContextTokens": 12000,
                                    "milestones": [
                                        ["id": "M2.1", "title": "Theme Tokens", "status": "completed"],
                                        ["id": "M2.2", "title": "Kanban Strip", "status": "in_progress"]
                                    ]
                                ]
                            ]
                        ]
                    ]
                ],
                "escalations": [
                    [
                        "id": "esc-2-99",
                        "missionId": "mission-1-42",
                        "raisedByBotId": "ceo-parent",
                        "gateKind": "auth_required",
                        "title": "Provider OAuth Expired",
                        "detail": "Sign in to continue autonomous execution",
                        "status": "open"
                    ]
                ]
            ]
        ]
        let ap = StudioAutopilotSnapshot(apPayload)
        XCTAssertNotNil(ap)
        XCTAssertEqual(ap?.activeMission?.id, "mission-1-42")
        XCTAssertEqual(ap?.activeMission?.hiredBotIds, ["swift-ui-specialist"])
        XCTAssertEqual(ap?.activeMission?.activeLedgerScopesCount, 1)
        XCTAssertEqual(ap?.activeMission?.handoffLedger.first?.ownedFiles, ["native/Sources/Heav3nsCode/Home/StudioTheme.swift"])
        XCTAssertEqual(ap?.activeMission?.phasePlan?.activePhase?.id, "phase-2")
        XCTAssertEqual(ap?.activeMission?.phasePlan?.activePhase?.completedMilestones, 1)
        XCTAssertEqual(ap?.openEscalations.count, 1)
        XCTAssertEqual(ap?.openEscalations.first?.gateKind, "auth_required")

        let stepper = HomePhaseStepperView()
        defer { stepper.dispose() }
        if let ap { stepper.apply(autopilot: ap) }
        XCTAssertFalse(stepper.isHidden)

        let fw = StudioFirewallStatus([
            "active": true,
            "totalInspected": 14,
            "blockedCount": 2,
            "quarantinedCount": 1,
            "antiCheatCatches": 1,
            "prodDbCatches": 1,
            "autoRewindsTriggered": 1,
            "frozenBots": ["rogue-specialist"],
            "pendingBypasses": [
                [
                    "id": "byp-7",
                    "agentId": "rogue-specialist",
                    "action": "EXECUTE_BASH",
                    "targetPreview": "wrangler d1 execute --remote",
                    "category": "production_data_or_db_destruction",
                    "reason": "Blocked prod DB command",
                    "bypassable": true,
                    "status": "pending_user_confirmation"
                ]
            ],
            "cacheHitCount": 6
        ])
        XCTAssertEqual(fw?.blockedCount, 2)
        XCTAssertEqual(fw?.antiCheatCatches, 1)
        XCTAssertEqual(fw?.prodDbCatches, 1)
        XCTAssertEqual(fw?.frozenBots, ["rogue-specialist"])
        XCTAssertEqual(fw?.pendingBypasses.first?.id, "byp-7")
    }

    func testArbiterTriangulationRosterAndMissionDecode() {
        let arbiter = StudioBotProfile.defaults.first(where: { $0.id == "arbiter" })
        XCTAssertEqual(arbiter?.tier, "arbiter")
        XCTAssertEqual(arbiter?.reportsTo, "ceo-parent")

        let mission = StudioAutopilotMission([
            "id": "mission-arb-1",
            "objective": "Ship triangulated subsystem",
            "status": "running",
            "arbiterState": [
                "openingStatus": "approved",
                "closingStatus": "approved",
                "remediationCycles": 1,
                "maxRemediationCycles": 2,
                "arbiterDoctrineDetected": true,
                "closingRecord": [
                    "meowJoyClean": true,
                    "dogfoodQaPassed": true,
                    "verificationLevel": 4
                ]
            ]
        ])
        XCTAssertEqual(mission?.arbiterState?.openingStatus, "approved")
        XCTAssertEqual(mission?.arbiterState?.closingStatus, "approved")
        XCTAssertEqual(mission?.arbiterState?.closingMeowJoyClean, true)
        XCTAssertEqual(mission?.arbiterState?.closingVerificationLevel, 4)
    }

    func testLoopingEngineerBuiltInBotPresentInDefaultRoster() {
        let looping = StudioBotProfile.defaults.first(where: { $0.id == "looping-engineer" })
        XCTAssertNotNil(looping)
        XCTAssertEqual(looping?.name, "Looping Engineer")
        XCTAssertEqual(looping?.reportsTo, "ceo-parent")
        XCTAssertTrue(looping?.skills.contains("convergence-gate") == true)
        XCTAssertEqual(HomeDestination.allCases.count, 4)
    }

    func testKanbanLineageAndBlackboardResolutionDecode() {
        let card = StudioKanbanCard([
            "id": "job-9",
            "botId": "code-architect",
            "botName": "Code Architect",
            "title": "Harden orchestration",
            "column": "in_progress",
            "queueState": "active",
            "missionId": "m-42",
            "phaseId": "phase-2",
            "milestoneId": "M2.1",
            "handedOffFromBotId": "project-manager",
            "ownedFiles": ["src/core/orchestration_cohesion.rs"],
            "isArbiterGate": false,
            "summary": "Delivered cleanly"
        ])
        XCTAssertEqual(card?.missionId, "m-42")
        XCTAssertEqual(card?.phaseId, "phase-2")
        XCTAssertEqual(card?.handedOffFromBotId, "project-manager")
        XCTAssertEqual(card?.ownedFiles, ["src/core/orchestration_cohesion.rs"])

        let ctr = StudioBlackboardContract([
            "id": "ctr-5",
            "botId": "ops-watchdog",
            "category": "blocker",
            "title": "Port conflict",
            "summary": "Port 1455 busy",
            "resolved": true
        ])
        XCTAssertEqual(ctr?.resolved, true)
    }

    @MainActor
    func testTenantStreamTrackerDedupGapChainAndCrossTenantRejection() {
        let tracker = StudioTenantStreamTracker()
        defer { tracker.dispose() }

        let env1: [String: Any] = [
            "streamLane": "interactive",
            "tenantStream": [
                "tenantBotId": "code-architect",
                "streamLane": "interactive",
                "streamSeq": 1,
                "prevHash": "0000",
                "entryHash": "hash-1"
            ]
        ]
        XCTAssertEqual(tracker.validateIncoming(botId: "code-architect", payload: env1), .accept(lane: "interactive", seq: 1))
        XCTAssertEqual(tracker.validateIncoming(botId: "code-architect", payload: env1), .dropDuplicate(lane: "interactive", seq: 1))
        XCTAssertEqual(tracker.duplicatesDropped, 1)

        let spoof: [String: Any] = [
            "streamLane": "interactive",
            "tenantStream": [
                "tenantBotId": "ops-watchdog",
                "streamLane": "interactive",
                "streamSeq": 2,
                "prevHash": "hash-1",
                "entryHash": "hash-2"
            ]
        ]
        XCTAssertEqual(
            tracker.validateIncoming(botId: "code-architect", payload: spoof),
            .rejectCrossTenant(expectedBotId: "code-architect", actualBotId: "ops-watchdog")
        )
        XCTAssertEqual(tracker.crossTenantRejections, 1)

        let env2: [String: Any] = [
            "streamLane": "interactive",
            "tenantStream": [
                "tenantBotId": "code-architect",
                "streamLane": "interactive",
                "streamSeq": 2,
                "prevHash": "hash-1",
                "entryHash": "hash-2"
            ]
        ]
        XCTAssertEqual(tracker.validateIncoming(botId: "code-architect", payload: env2), .accept(lane: "interactive", seq: 2))

        let gapEnv: [String: Any] = [
            "streamLane": "interactive",
            "tenantStream": [
                "tenantBotId": "code-architect",
                "streamLane": "interactive",
                "streamSeq": 5,
                "prevHash": "hash-4",
                "entryHash": "hash-5"
            ]
        ]
        XCTAssertEqual(
            tracker.validateIncoming(botId: "code-architect", payload: gapEnv),
            .gapOrChainBreak(lane: "interactive", afterSeq: 2, receivedSeq: 5, reason: "stream_seq_gap")
        )
        XCTAssertEqual(tracker.gapsDetected, 1)

        let brokenChain: [String: Any] = [
            "streamLane": "interactive",
            "tenantStream": [
                "tenantBotId": "code-architect",
                "streamLane": "interactive",
                "streamSeq": 6,
                "prevHash": "forged-prev",
                "entryHash": "hash-6"
            ]
        ]
        XCTAssertEqual(
            tracker.validateIncoming(botId: "code-architect", payload: brokenChain),
            .gapOrChainBreak(lane: "interactive", afterSeq: 5, receivedSeq: 6, reason: "prev_hash_mismatch")
        )
        XCTAssertEqual(tracker.chainMismatches, 1)
    }

    func testRestartPolicyExponentialBackoffBreakerAndRuntimeClientClassification() {
        var policy = StudioRuntimeRestartPolicy()
        let base = Date(timeIntervalSince1970: 1_700_000_000)
        XCTAssertEqual(policy.nextRestartDelay(now: base), 1)
        XCTAssertEqual(policy.nextRestartDelay(now: base.addingTimeInterval(2)), 2)
        XCTAssertEqual(policy.nextRestartDelay(now: base.addingTimeInterval(4)), 4)
        XCTAssertEqual(policy.nextRestartDelay(now: base.addingTimeInterval(6)), 8)
        XCTAssertEqual(policy.nextRestartDelay(now: base.addingTimeInterval(8)), 16)
        // 6th crash within 60s trips circuit breaker!
        XCTAssertNil(policy.nextRestartDelay(now: base.addingTimeInterval(10)))
        XCTAssertTrue(policy.circuitOpen)

        policy.recordHealthyConnect()
        XCTAssertFalse(policy.circuitOpen)
        XCTAssertEqual(policy.consecutiveFailures, 0)

        for method in [
            "orchestration.snapshot",
            "orchestration.streamIntegrity",
            "orchestration.replayStream",
            "blackboard.snapshot",
            "autopilot.status",
            "firewall.status",
            "looping.status",
            "looping.auditGen3"
        ] {
            XCTAssertTrue(RuntimeClient.isInspectionMethod(method), "Expected inspection classification for \(method)")
        }
        for method in [
            "orchestration.reconcile",
            "orchestration.sweepZombies",
            "orchestration.terminateJob",
            "orchestration.resetBotBreaker",
            "blackboard.resolve"
        ] {
            XCTAssertTrue(RuntimeClient.isControlMethod(method), "Expected control classification for \(method)")
        }
    }

    @MainActor
    func testStudioActionButtonPreservesColorOnTitleMutationAndScrollViewsAreFlipped() throws {
        _ = NSApplication.shared
        let btn = StudioActionButton(title: "TITAN", textColor: StudioTheme.mintStatus) {}
        defer { btn.dispose() }
        btn.title = "TITAN (2)"
        let fg = btn.attributedTitle.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? NSColor
        XCTAssertEqual(fg, StudioTheme.mintStatus)

        let iconBtn = StudioActionButton(title: "Intelligence Ops", symbol: "chart.bar.doc.horizontal", iconOnly: true) {}
        defer { iconBtn.dispose() }
        XCTAssertEqual(iconBtn.title, "Intelligence Ops")
        XCTAssertEqual(iconBtn.attributedTitle.string, "")
        XCTAssertEqual(iconBtn.imagePosition, .imageOnly)

        let runtime = SharedStudioRuntime(client: RuntimeClient())
        defer { runtime.dispose() }
        let ideStub = NSView()
        let home = StudioHomeContainerView(
            runtime: runtime,
            ideHubView: ideStub,
            orgSubtitle: "QA · Solo",
            showSwarmRadar: false,
            startRuntimeImmediately: false
        )
        defer { home.dispose() }

        func findScrollViews(in root: NSView) -> [NSScrollView] {
            var out = [NSScrollView]()
            if let sv = root as? NSScrollView { out.append(sv) }
            for sub in root.subviews { out.append(contentsOf: findScrollViews(in: sub)) }
            return out
        }

        let navScrolls = findScrollViews(in: home.navRail)
        XCTAssertFalse(navScrolls.isEmpty)
        XCTAssertTrue(navScrolls.allSatisfy { $0.documentView?.isFlipped == true })

        let kanbanScrolls = findScrollViews(in: home.kanbanBoardView)
        XCTAssertFalse(kanbanScrolls.isEmpty)
        XCTAssertTrue(kanbanScrolls.allSatisfy { $0.documentView?.isFlipped == true })

        // Verify StudioHome fits comfortably within standard 14" MacBook Pro widths without horizontal overflow
        home.layoutSubtreeIfNeeded()
        XCTAssertLessThanOrEqual(home.fittingSize.width, 1260, "StudioHome minimum width must not overflow a 1260pt window")

        // Verify collapsible icon rail defaults collapsed (72pt) and expands cleanly to 224pt
        XCTAssertTrue(home.navRail.isCollapsed)
        XCTAssertEqual(home.navRail.fittingSize.width, HomeNavigationRailView.collapsedWidth, accuracy: 2)
        func findButtons(in root: NSView) -> [NSButton] {
            var out = [NSButton]()
            if let b = root as? NSButton { out.append(b) }
            for sub in root.subviews { out.append(contentsOf: findButtons(in: sub)) }
            return out
        }
        let opsButton = try XCTUnwrap(findButtons(in: home.navRail).first { $0.title == "Intelligence Ops" })
        XCTAssertEqual(opsButton.imagePosition, .imageOnly)
        XCTAssertEqual(opsButton.attributedTitle.string, "")
        home.toggleSidebar()
        XCTAssertFalse(home.navRail.isCollapsed)
        home.layoutSubtreeIfNeeded()
        XCTAssertEqual(home.navRail.fittingSize.width, HomeNavigationRailView.expandedWidth, accuracy: 2)
        home.toggleSidebar()
        XCTAssertTrue(home.navRail.isCollapsed)

        // Project creation excludes .heav3ns/ in .git/info/exclude so runtime WAL/lock files stay out of git status
        let tmpParent = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-exclude-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmpParent, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpParent) }
        let created = try ProjectCreation.create(name: "CleanRepo", in: tmpParent)
        let excludeText = try String(contentsOf: created.appendingPathComponent(".git/info/exclude"), encoding: .utf8)
        XCTAssertTrue(excludeText.contains(".heav3ns/"))

        // Headless non-silent agent job replies route straight back into chat without leaving .bots;
        // silent internal sub-agent updates stay headless in jobThreads without spamming chat.
        home.selectDestination(.bots)
        runtime.handleIncomingBotThreadUpdate(botId: "code-architect", payload: [
            "streamLane": "job",
            "silent": true,
            "reply": "Internal specialist checkpoint"
        ])
        XCTAssertTrue(runtime.threads["code-architect"]?.isEmpty ?? true)
        XCTAssertEqual(runtime.jobThreads["code-architect"]?.last?.text, "Internal specialist checkpoint")

        runtime.handleIncomingBotThreadUpdate(botId: "ceo-parent", payload: [
            "streamLane": "job",
            "silent": false,
            "isCeoCloseout": true,
            "reply": "All checks passed and changes are ready."
        ])
        XCTAssertEqual(runtime.threads["ceo-parent"]?.last?.text, "All checks passed and changes are ready.")
        XCTAssertEqual(home.activeDestination, .bots)
    }

    @MainActor
    func testComposerPlaceholderFullWidthAndLiveModelEventHydration() {
        let chat = HomeBotChatView(frame: NSRect(x: 0, y: 0, width: 760, height: 520))
        chat.layoutSubtreeIfNeeded()
        func findLabels(in root: NSView) -> [NSTextField] {
            var out = [NSTextField]()
            if let tf = root as? NSTextField { out.append(tf) }
            for sub in root.subviews { out.append(contentsOf: findLabels(in: sub)) }
            return out
        }
        let placeholder = findLabels(in: chat).first { $0.stringValue.contains("Ask MAJO anything") }
        XCTAssertNotNil(placeholder)
        XCTAssertFalse(placeholder?.superview is NSScrollView, "Placeholder must live outside NSScrollView to avoid clip truncation")
        XCTAssertGreaterThan(placeholder?.frame.width ?? 0, 260)

        let sendBtn = StudioTheme.warmCTAButton("Send", symbol: "arrow.up") {}
        XCTAssertTrue(sendBtn.imageHugsTitle)
        sendBtn.dispose()

        let runtime = SharedStudioRuntime(client: RuntimeClient(), studioFolder: FileManager.default.temporaryDirectory.appendingPathComponent("studio-model-test-\(UUID().uuidString)"))
        defer { runtime.dispose() }
        runtime.client.onEvent?([
            "type": "models.changed",
            "payload": ["provider": "openai", "model": "gpt-6.3-astra", "revision": 1]
        ])
        let exp = expectation(description: "models.changed applied on main actor")
        DispatchQueue.main.async {
            XCTAssertEqual(runtime.activeProviderModel, "OpenAI API · gpt-6.3-astra")
            exp.fulfill()
        }
        wait(for: [exp], timeout: 2.0)

        // Empty or failed interactive reply must clear workingBotIds instead of spinning forever.
        runtime.sendBotChat(botId: "code-architect", prompt: "Test empty reply recovery")
        runtime.handleIncomingBotThreadUpdate(botId: "code-architect", payload: [
            "streamLane": "interactive",
            "reply": "",
            "outcome": "Cancelled"
        ])
        XCTAssertFalse(runtime.workingBotIds.contains("code-architect"))
        XCTAssertEqual(runtime.threads["code-architect"]?.last?.badge, "Cancelled")
    }
}
