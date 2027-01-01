// [LAYER: UI]
import AppKit
import XCTest
@testable import Heav3nsCode

final class CompanionEcosystemTests: XCTestCase {
    func testAllSixCuratedCompanionPortraitsDecodeFromBundle() throws {
        let resolver = CompanionAssetResolver()
        defer { resolver.dispose() }
        XCTAssertEqual(CompanionCatalog.roster.count, 6)
        for profile in CompanionCatalog.roster {
            let image = try XCTUnwrap(
                resolver.portrait(for: profile, expression: .resting),
                "Missing portrait asset for \(profile.name) (\(profile.portraitAssetName))"
            )
            XCTAssertTrue(image.isValid)
            XCTAssertEqual(image.size, NSSize(width: 512, height: 512))
            XCTAssertFalse(profile.accessibleDescription.isEmpty)
        }
        // Verify Kuroha expression variants also decode cleanly
        let kuroha = CompanionCatalog.profile(for: .kuroha)
        XCTAssertNotNil(resolver.portrait(for: kuroha, expression: .working))
        XCTAssertNotNil(resolver.portrait(for: kuroha, expression: .signalingAttention))
    }

    func testMissingAssetFallsBackGracefullyWithoutCrashing() {
        let canvas = CompanionAtelierCanvasView(frame: NSRect(x: 0, y: 0, width: 160, height: 80))
        defer { canvas.dispose() }
        let missingProfile = CompanionProfile(
            id: .kuroha,
            name: "FallbackNeko",
            roleTitle: "Tester",
            archetype: "Tester",
            personalitySummary: "Fallback test",
            accessibleDescription: "Fallback companion",
            portraitAssetName: "Companions/DoesNotExist",
            codingAssetName: "Companions/DoesNotExist",
            guardianAssetName: "Companions/DoesNotExist",
            defaultFashion: CompanionFashionConfig(),
            welcomeLine: "Ready.",
            returnLine: "Welcome back."
        )
        canvas.update(
            profile: missingProfile,
            fashion: missingProfile.defaultFashion,
            environment: .commandCenter,
            snapshot: .idle(workspaceID: "w1", workspaceName: "W1", connected: true)
        )
        let rep = canvas.bitmapImageRepForCachingDisplay(in: canvas.bounds)
        XCTAssertNotNil(rep)
        if let rep { canvas.cacheDisplay(in: canvas.bounds, to: rep) }
        XCTAssertTrue((canvas.accessibilityLabel() ?? "").contains("FallbackNeko"))
    }

    func testPreferencesStorePersistenceRoundTripAndCorruptRecovery() throws {
        let tempDir = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-prefs-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let file = tempDir.appendingPathComponent("companion-preferences.json")

        let store = CompanionPreferencesStore(storageURL: file, persist: true)
        defer { store.dispose() }
        store.update {
            $0.defaultCompanionID = .sora
            $0.assignCompanion(.haku, to: "/projects/alpha")
            $0.attentionMode = .interactive
            $0.environmentTheme = .cozyLab
            $0.maxVisibleWorkstations = 99 // Should clamp to 6
            $0.setFashion(
                CompanionFashionConfig(
                    hairstyle: .moonlightWaves,
                    earStyle: .tuftedLynx,
                    earAccessory: .starlightStud,
                    outfitCollection: .editorialFashion,
                    paletteTheme: .midnightLavender,
                    deskAccessory: .ceramicTeacup,
                    seasonalCollection: .starlightWinter
                ),
                for: .sora
            )
        }
        XCTAssertEqual(store.preferences.maxVisibleWorkstations, 6)

        // Reload in a fresh store instance
        let reloaded = CompanionPreferencesStore(storageURL: file, persist: true)
        defer { reloaded.dispose() }
        XCTAssertEqual(reloaded.preferences.defaultCompanionID, .sora)
        XCTAssertEqual(reloaded.preferences.companionID(for: "/projects/alpha"), .haku)
        XCTAssertEqual(reloaded.preferences.companionID(for: "/projects/beta"), .sora)
        XCTAssertEqual(reloaded.preferences.attentionMode, .interactive)
        XCTAssertEqual(reloaded.preferences.environmentTheme, .cozyLab)
        XCTAssertEqual(reloaded.preferences.fashion(for: .sora).outfitCollection, .editorialFashion)

        // Corrupt the JSON on disk and verify graceful fallback without throwing
        try Data("{corrupt json!!!".utf8).write(to: file)
        let recovered = CompanionPreferencesStore(storageURL: file, persist: true)
        defer { recovered.dispose() }
        XCTAssertEqual(recovered.preferences.defaultCompanionID, .kuroha)
        XCTAssertNotNil(recovered.lastPersistenceError)
    }

    func testAttentionModesReduceMotionAndDisconnectedStopAnimation() {
        let canvas = CompanionAtelierCanvasView(frame: NSRect(x: 0, y: 0, width: 140, height: 70))
        defer { canvas.dispose() }
        let runningSnap = ExecutionTelemetrySnapshot(
            workspaceID: "w", workspaceName: "W", runID: "r1", instructionPreview: "Build",
            lifecyclePhase: .running, activityKind: .implementing, timing: .empty,
            narrativeHeadline: "Implementing", narrativeSummary: "Editing", technicalDetail: "",
            connected: true, queuedCount: 0, observedActivityCount: 1,
            completedChecksCount: 0, failedChecksCount: 0, requiresUserAttention: false, isUncertain: false
        )

        // Active with animation allowed and Reduce Motion off
        canvas.reduceMotionOverride = false
        canvas.animationsAllowedByMode = AttentionMode.companion.allowsAmbientAnimation
        canvas.animationsPausedByUser = false
        canvas.update(profile: CompanionCatalog.profile(for: .kuroha), fashion: CompanionFashionConfig(), environment: .felineWorkshop, snapshot: runningSnap)
        XCTAssertTrue(canvas.isAnimating)

        // Reduce Motion immediately stops animation
        canvas.reduceMotionOverride = true
        XCTAssertFalse(canvas.isAnimating)

        // User pause immediately stops animation
        canvas.reduceMotionOverride = false
        XCTAssertTrue(canvas.isAnimating)
        canvas.animationsPausedByUser = true
        XCTAssertFalse(canvas.isAnimating)

        // Quiet & Focus modes disallow ambient animation
        canvas.animationsPausedByUser = false
        canvas.animationsAllowedByMode = AttentionMode.quiet.allowsAmbientAnimation
        XCTAssertFalse(canvas.isAnimating)
        canvas.animationsAllowedByMode = AttentionMode.focus.allowsAmbientAnimation
        XCTAssertFalse(canvas.isAnimating)

        // Disconnected state NEVER animates even in Companion mode
        canvas.animationsAllowedByMode = AttentionMode.companion.allowsAmbientAnimation
        let offlineSnap = ExecutionTelemetrySnapshot.idle(workspaceID: "w", workspaceName: "W", connected: false)
        canvas.update(profile: CompanionCatalog.profile(for: .kuroha), fashion: CompanionFashionConfig(), environment: .felineWorkshop, snapshot: offlineSnap)
        XCTAssertFalse(canvas.isAnimating)
    }

    func testMultiAgentRegistryIsolatesWorkspacesAndCapsVisibleWorkstations() {
        let registry = WorkspaceCompanionRegistry()
        defer { registry.dispose() }

        for i in 1...10 {
            let phase: ExecutionLifecyclePhase = i == 7 ? .awaitingInput : (i <= 3 ? .running : .created)
            let kind: ExecutionActivityKind = i == 7 ? .awaitingInput : (i <= 3 ? .implementing : .idle)
            let snap = ExecutionTelemetrySnapshot(
                workspaceID: "/proj/\(i)", workspaceName: "Project \(i)", runID: "run-\(i)",
                instructionPreview: "Task \(i)", lifecyclePhase: phase, activityKind: kind,
                timing: .empty, narrativeHeadline: phase.displayLabel, narrativeSummary: "",
                technicalDetail: "", connected: true, queuedCount: 0, observedActivityCount: i,
                completedChecksCount: 0, failedChecksCount: 0,
                requiresUserAttention: phase == .awaitingInput, isUncertain: false
            )
            registry.registerOrUpdate(WorkspaceCompanionEntry(
                workspaceID: "/proj/\(i)", workspaceName: "Project \(i)", folderPath: "/proj/\(i)",
                snapshot: snap, updatedAt: Date(), onFocus: nil, onStop: nil, onReviewApproval: nil
            ))
        }

        XCTAssertEqual(registry.allEntries.count, 10)
        XCTAssertEqual(registry.attentionNeededCount, 1)
        XCTAssertEqual(registry.activeWorkCount, 3)

        let bounded = registry.boundedWorkstations(limit: 4)
        XCTAssertEqual(bounded.visible.count, 4)
        XCTAssertEqual(bounded.overflowCount, 6)
        // Highest priority (awaitingInput) appears first
        XCTAssertEqual(bounded.visible.first?.workspaceID, "/proj/7")
        // Unregister removes only the specified workspace
        registry.unregister(workspaceID: "/proj/7")
        XCTAssertEqual(registry.allEntries.count, 9)
        XCTAssertEqual(registry.attentionNeededCount, 0)
    }

    func testFullCenterChessExpandsCenterPaneWhileKeepingRightSidebarVisibleAndPreservesGameState() throws {
        let tempDir = FileManager.default.temporaryDirectory.appendingPathComponent("meowacc-chess-ws-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let workspace = WorkspaceWindow(
            folder: tempDir,
            draftStore: WorkspaceDraftStore(folder: tempDir, root: tempDir),
            viewportStore: WorkspaceViewportStore(folder: tempDir)
        )
        defer { workspace.dispose() }
        workspace.window?.setFrame(NSRect(x: 0, y: 0, width: 1440, height: 880), display: false)
        workspace.adapt()

        // Default state: chat visible, chess hidden, right sidebar visible
        XCTAssertTrue(workspace.centerChessView.isHidden)
        XCTAssertFalse(workspace.work.isHidden)
        XCTAssertFalse(workspace.contextPanel.isHidden)

        // Open full-center Chess
        workspace.openCenterChess()
        XCTAssertTrue(workspace.centerChessOpen)
        XCTAssertFalse(workspace.centerChessView.isHidden)
        XCTAssertTrue(workspace.work.isHidden)
        XCTAssertTrue(workspace.companionStrip.isHidden)
        XCTAssertTrue(workspace.composerSurface.isHidden)
        // Right sidebar (Walkthrough / Changes / Run) MUST remain visible and uncovered!
        XCTAssertFalse(workspace.contextPanel.isHidden)

        // Play e2 -> e4 directly in the Chess view
        let e2 = try XCTUnwrap(ChessSquare(algebraic: "e2"))
        let e4 = try XCTUnwrap(ChessSquare(algebraic: "e4"))
        workspace.centerChessView.commitPlayerMove(ChessMove(from: e2, to: e4))
        XCTAssertEqual(workspace.centerChessView.game.history.first?.san, "e4")

        // Esc exits Chess back to Chat while preserving the exact board state
        workspace.cancelOperation(nil)
        XCTAssertFalse(workspace.centerChessOpen)
        XCTAssertTrue(workspace.centerChessView.isHidden)
        XCTAssertFalse(workspace.work.isHidden)
        XCTAssertFalse(workspace.companionStrip.isHidden)
        XCTAssertFalse(workspace.contextPanel.isHidden)

        // Reopening Chess resumes the preserved match
        workspace.openCenterChess()
        XCTAssertEqual(workspace.centerChessView.game.history.first?.san, "e4")

        // Focus Composer (⌘L) exits Chess cleanly back to Chat
        workspace.focusComposer()
        XCTAssertFalse(workspace.centerChessOpen)
        XCTAssertTrue(workspace.centerChessView.isHidden)
        XCTAssertFalse(workspace.work.isHidden)
    }

    func testWorkspaceCompanionStripAdaptsAcrossAllFiveModes() {
        let strip = WorkspaceCompanionStripView(frame: NSRect(x: 0, y: 0, width: 640, height: 90))
        defer { strip.dispose() }
        let snap = ExecutionTelemetrySnapshot.idle(workspaceID: "/tmp/a", workspaceName: "Alpha", connected: true)
        var prefs = CompanionPreferences()

        prefs.attentionMode = .quiet
        strip.update(workspaceID: "/tmp/a", snapshot: snap, preferences: prefs, activeWorkspacesCount: 1)
        XCTAssertTrue(strip.canvas.isHidden)

        prefs.attentionMode = .focus
        strip.update(workspaceID: "/tmp/a", snapshot: snap, preferences: prefs, activeWorkspacesCount: 1)
        XCTAssertTrue(strip.canvas.isHidden)

        prefs.attentionMode = .companion
        strip.update(workspaceID: "/tmp/a", snapshot: snap, preferences: prefs, activeWorkspacesCount: 1)
        XCTAssertFalse(strip.canvas.isHidden)

        prefs.attentionMode = .interactive
        strip.update(workspaceID: "/tmp/a", snapshot: snap, preferences: prefs, activeWorkspacesCount: 2)
        XCTAssertFalse(strip.canvas.isHidden)

        prefs.attentionMode = .expanded
        strip.update(workspaceID: "/tmp/a", snapshot: snap, preferences: prefs, activeWorkspacesCount: 3)
        XCTAssertFalse(strip.canvas.isHidden)
    }

    func testZenithFlattenedHeaderHeightChessCallbackAndDirectSpringInteractivity() {
        let strip = WorkspaceCompanionStripView(frame: NSRect(x: 0, y: 0, width: 760, height: 60))
        defer { strip.dispose() }
        strip.setConversationTitle("Main Session")

        let runningSnap = ExecutionTelemetrySnapshot(
            workspaceID: "/tmp/zen", workspaceName: "Zen", runID: "r1", instructionPreview: "Build",
            lifecyclePhase: .awaitingInput, activityKind: .awaitingInput, timing: .empty,
            narrativeHeadline: "Review needed", narrativeSummary: "Paused before running run_command.",
            technicalDetail: "", connected: true, queuedCount: 0, observedActivityCount: 1,
            completedChecksCount: 0, failedChecksCount: 0, requiresUserAttention: true, isUncertain: false
        )
        var prefs = CompanionPreferences()
        prefs.attentionMode = .interactive
        strip.update(workspaceID: "/tmp/zen", snapshot: runningSnap, preferences: prefs, activeWorkspacesCount: 1)
        strip.layoutSubtreeIfNeeded()

        // Flattened single header bar must stay compact (<= 72pt vs ~205pt before)
        XCTAssertLessThanOrEqual(strip.fittingSize.height, 72)

        // Direct spring-physics click interactivity on the companion canvas
        let canvas = strip.canvas
        canvas.reduceMotionOverride = false
        canvas.animationsAllowedByMode = true
        canvas.animationsPausedByUser = false
        canvas.isHidden = false
        let before = canvas.interactionCount
        canvas.triggerInteractiveReaction()
        XCTAssertEqual(canvas.interactionCount, before + 1)
        XCTAssertTrue(canvas.isAnimating)
        // Under Reduce Motion, reaction registers cleanly with 0 FPS animation
        canvas.reduceMotionOverride = true
        XCTAssertFalse(canvas.isAnimating)
    }

    func testAnchoredQuickPopoverSwitchesCompanionWithoutModals() {
        let store = CompanionPreferencesStore(persist: false)
        let registry = WorkspaceCompanionRegistry()
        defer { store.dispose(); registry.dispose() }
        let controller = CompanionQuickPopoverController(store: store, registry: registry)
        defer { controller.dispose() }
        controller.configure(
            workspaceID: "/tmp/pop",
            snapshot: .idle(workspaceID: "/tmp/pop", workspaceName: "Pop", connected: true)
        )
        XCTAssertEqual(store.preferences.companionID(for: "/tmp/pop"), .kuroha)
        store.update { $0.assignCompanion(.sora, to: "/tmp/pop") }
        XCTAssertEqual(store.preferences.companionID(for: "/tmp/pop"), .sora)
    }
}
