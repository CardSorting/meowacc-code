// [LAYER: PLUMBING]
import XCTest
@testable import Heav3nsCode

final class CompanionTelemetryTests: XCTestCase {
    func testAllThirteenLifecyclePhasesHaveLabelsAndSymbols() {
        XCTAssertEqual(ExecutionLifecyclePhase.allCases.count, 13)
        for phase in ExecutionLifecyclePhase.allCases {
            XCTAssertFalse(phase.displayLabel.isEmpty, "Missing label for \(phase)")
            XCTAssertFalse(phase.symbolName.isEmpty, "Missing symbol for \(phase)")
        }
    }

    func testQueuedRunSeparatesQueueWaitFromExecution() {
        let nowMs = 20_000.0
        let run: [String: Any] = [
            "id": "run-q1",
            "state": "queued",
            "text": "Refactor parser module",
            "createdAt": 14_000.0,
            "submittedAt": 14_000.0,
            "activities": []
        ]
        let snap = ExecutionTelemetryProjector.project(
            workspaceID: "/tmp/ws",
            workspaceName: "Demo",
            runs: [run],
            connected: true,
            pendingSubmission: false,
            cancelRequested: false,
            uncertainSubmission: false,
            hasApprovalRequest: false,
            nowMs: nowMs
        )
        XCTAssertEqual(snap.lifecyclePhase, .queued)
        XCTAssertEqual(snap.activityKind, .queued)
        XCTAssertEqual(snap.timing.queueMs, 6_000.0)
        XCTAssertFalse(snap.activityKind.isConfirmedActiveWork)
        XCTAssertFalse(snap.narrativeSummary.contains("%"))
    }

    func testProviderWaitingNeverClaimsActiveLocalProcessing() {
        let nowMs = 50_000.0
        let run: [String: Any] = [
            "id": "run-wait",
            "state": "running",
            "text": "Explain architecture",
            "submittedAt": 40_000.0,
            "dispatchedAt": 41_500.0,
            "queueMs": 1_500.0,
            "activities": [[
                "activityId": "provider-r0-a1",
                "sequence": 1,
                "startedSequence": 1,
                "phase": "connecting",
                "status": "started",
                "message": "Requesting completion from gpt-5",
                "detail": "",
                "timestamp": 42_000.0,
                "metadata": ["scope": "turn", "source": "provider", "itemType": "provider", "operation": "execute", "files": []]
            ]]
        ]
        let snap = ExecutionTelemetryProjector.project(
            workspaceID: "/tmp/ws",
            workspaceName: "Demo",
            runs: [run],
            connected: true,
            pendingSubmission: false,
            cancelRequested: false,
            uncertainSubmission: false,
            hasApprovalRequest: false,
            nowMs: nowMs
        )
        XCTAssertEqual(snap.lifecyclePhase, .waiting)
        XCTAssertEqual(snap.activityKind, .waitingExternal)
        XCTAssertFalse(snap.activityKind.isConfirmedActiveWork)
        XCTAssertEqual(CompanionDialogueEngine.expression(for: snap.activityKind), .waitingCalmly)
        let compact = snap.timing.compactSummary(phase: snap.lifecyclePhase)
        XCTAssertTrue(compact.contains("Queued 1.5s"))
        XCTAssertFalse(compact.contains("%"))
    }

    func testCompletedRunDecomposesTimingFromReceiptOrchestration() {
        let run: [String: Any] = [
            "id": "run-done",
            "state": "completed",
            "text": "Run tests",
            "submittedAt": 10_000.0,
            "dispatchedAt": 11_000.0,
            "finishedAt": 20_000.0,
            "timing": [
                "submittedAtMs": 10_000.0,
                "dispatchedAtMs": 11_000.0,
                "finishedAtMs": 20_000.0,
                "queueMs": 1_000.0,
                "processingMs": 300.0,
                "toolExecMs": 2_200.0,
                "externalWaitMs": 6_500.0,
                "approvalWaitMs": 0.0,
                "totalElapsedMs": 10_000.0,
                "lastMeaningfulActivityAtMs": 19_800.0
            ],
            "activities": [[
                "activityId": "act-check",
                "sequence": 2,
                "startedSequence": 2,
                "phase": "verifying",
                "status": "completed",
                "message": "Run cargo test",
                "detail": "290 passed",
                "timestamp": 19_800.0,
                "elapsedMs": 2_200.0,
                "metadata": ["scope": "activity", "source": "scheduler", "itemType": "workspace_check", "operation": "verify", "files": []]
            ]]
        ]
        let snap = ExecutionTelemetryProjector.project(
            workspaceID: "/tmp/ws",
            workspaceName: "Demo",
            runs: [run],
            connected: true,
            pendingSubmission: false,
            cancelRequested: false,
            uncertainSubmission: false,
            hasApprovalRequest: false,
            nowMs: 25_000.0
        )
        XCTAssertEqual(snap.lifecyclePhase, .completed)
        XCTAssertEqual(snap.activityKind, .completed)
        XCTAssertEqual(snap.completedChecksCount, 1)
        XCTAssertEqual(snap.timing.queueMs, 1_000.0)
        XCTAssertEqual(snap.timing.externalWaitMs, 6_500.0)
        XCTAssertEqual(snap.timing.toolExecMs, 2_200.0)
        let summary = snap.timing.compactSummary(phase: .completed)
        XCTAssertTrue(summary.contains("Total 10.0s"))
        XCTAssertTrue(summary.contains("Queued 1.0s"))
        XCTAssertTrue(summary.contains("Provider wait 6.5s"))
        XCTAssertTrue(summary.contains("Tools 2.2s"))
    }

    func testDisconnectedLiveRunTransitionsHonestlyToDisconnected() {
        let run: [String: Any] = [
            "id": "run-live",
            "state": "running",
            "text": "Edit files",
            "startedAt": 10_000.0,
            "activities": [[
                "activityId": "a1",
                "sequence": 1,
                "phase": "writing",
                "status": "in_progress",
                "message": "Editing src/lib.rs",
                "timestamp": 11_000.0,
                "metadata": ["scope": "activity", "itemType": "edit_file", "operation": "write", "files": ["src/lib.rs"]]
            ]]
        ]
        let snap = ExecutionTelemetryProjector.project(
            workspaceID: "/tmp/ws",
            workspaceName: "Demo",
            runs: [run],
            connected: false,
            pendingSubmission: false,
            cancelRequested: false,
            uncertainSubmission: false,
            hasApprovalRequest: false,
            nowMs: 15_000.0
        )
        XCTAssertEqual(snap.lifecyclePhase, .disconnected)
        XCTAssertEqual(snap.activityKind, .disconnected)
        XCTAssertTrue(snap.isUncertain)
        XCTAssertEqual(CompanionDialogueEngine.expression(for: snap.activityKind), .disconnected)
    }

    func testInspectingVerifyingApprovalFailureAndInterruptedStates() {
        // Inspecting
        let inspectRun: [String: Any] = [
            "id": "r-inspect",
            "state": "running",
            "text": "Read src/main.rs",
            "activities": [[
                "activityId": "a1",
                "sequence": 3,
                "phase": "inspecting",
                "status": "in_progress",
                "message": "read_file src/main.rs",
                "timestamp": 1000.0,
                "metadata": ["scope": "activity", "itemType": "read_file", "operation": "read", "files": ["src/main.rs"]]
            ]]
        ]
        let inspectSnap = ExecutionTelemetryProjector.project(
            workspaceID: "w", workspaceName: "W", runs: [inspectRun],
            connected: true, pendingSubmission: false, cancelRequested: false,
            uncertainSubmission: false, hasApprovalRequest: false, nowMs: 2000.0
        )
        XCTAssertEqual(inspectSnap.activityKind, .inspecting)
        XCTAssertEqual(CompanionDialogueEngine.expression(for: inspectSnap.activityKind), .inspecting)

        // Approval
        let approvalRun: [String: Any] = [
            "id": "r-apr",
            "state": "awaiting_approval",
            "text": "Run deploy",
            "approval": ["tool": "run_command", "reason": "Shell execution requires confirmation"]
        ]
        let aprSnap = ExecutionTelemetryProjector.project(
            workspaceID: "w", workspaceName: "W", runs: [approvalRun],
            connected: true, pendingSubmission: false, cancelRequested: false,
            uncertainSubmission: false, hasApprovalRequest: true, nowMs: 2000.0
        )
        XCTAssertEqual(aprSnap.lifecyclePhase, .awaitingInput)
        XCTAssertTrue(aprSnap.requiresUserAttention)

        // Failure
        let failRun: [String: Any] = ["id": "r-fail", "state": "failed", "text": "Build", "error": "Compilation error in main.rs"]
        let failSnap = ExecutionTelemetryProjector.project(
            workspaceID: "w", workspaceName: "W", runs: [failRun],
            connected: true, pendingSubmission: false, cancelRequested: false,
            uncertainSubmission: false, hasApprovalRequest: false, nowMs: 2000.0
        )
        XCTAssertEqual(failSnap.lifecyclePhase, .failed)
        XCTAssertEqual(CompanionDialogueEngine.expression(for: failSnap.activityKind), .sympathetic)
        XCTAssertTrue(failSnap.technicalDetail.contains("Compilation error"))

        // Interrupted
        let interruptedRun: [String: Any] = ["id": "r-int", "state": "interrupted", "text": "Build"]
        let intSnap = ExecutionTelemetryProjector.project(
            workspaceID: "w", workspaceName: "W", runs: [interruptedRun],
            connected: true, pendingSubmission: false, cancelRequested: false,
            uncertainSubmission: false, hasApprovalRequest: false, nowMs: 2000.0
        )
        XCTAssertEqual(intSnap.lifecyclePhase, .interrupted)
        XCTAssertTrue(intSnap.requiresUserAttention)
    }

    func testOutOfOrderAndDuplicateEventsAndQuietStallHonesty() {
        // Activities arrive out of order (seq 4 before seq 2) plus duplicate seq 4, and 45s of quiet
        let run: [String: Any] = [
            "id": "r-ooo",
            "state": "running",
            "text": "Investigate latency",
            "submittedAt": 10_000.0,
            "dispatchedAt": 10_500.0,
            "activities": [
                [
                    "activityId": "a2",
                    "sequence": 4,
                    "phase": "verifying",
                    "status": "in_progress",
                    "message": "workspace_check",
                    "timestamp": 15_000.0,
                    "metadata": ["scope": "activity", "itemType": "workspace_check", "operation": "verify", "files": []]
                ],
                [
                    "activityId": "a1",
                    "sequence": 2,
                    "phase": "inspecting",
                    "status": "completed",
                    "message": "read_file src/lib.rs",
                    "timestamp": 12_000.0,
                    "metadata": ["scope": "activity", "itemType": "read_file", "operation": "read", "files": ["src/lib.rs"]]
                ],
                [
                    "activityId": "a2",
                    "sequence": 4,
                    "phase": "verifying",
                    "status": "in_progress",
                    "message": "workspace_check",
                    "timestamp": 15_000.0,
                    "metadata": ["scope": "activity", "itemType": "workspace_check", "operation": "verify", "files": []]
                ]
            ]
        ]
        let snap = ExecutionTelemetryProjector.project(
            workspaceID: "w", workspaceName: "W", runs: [run],
            connected: true, pendingSubmission: false, cancelRequested: false,
            uncertainSubmission: false, hasApprovalRequest: false, nowMs: 60_000.0
        )
        XCTAssertEqual(snap.lifecyclePhase, .verifying)
        XCTAssertEqual(snap.activityKind, .testing)
        XCTAssertEqual(snap.timing.timeSinceMeaningfulActivityMs, 45_000.0)
        XCTAssertTrue(snap.narrativeSummary.contains("quiet for 45s"))
        XCTAssertTrue(snap.timing.compactSummary(phase: .verifying).contains("Quiet 45.0s"))
    }

    func testImplausibleEpochTimestampsNeverDisplayDecadesLongDurations() {
        let nowMs = 1_797_274_800_000.0
        let bogusRun: [String: Any] = [
            "id": "r-bogus",
            "state": "running",
            "text": "Test",
            "createdAt": 1000.0, // Epoch-zero synthetic value
            "startedAt": nowMs - 4_000.0,
            "activities": []
        ]
        let snap = ExecutionTelemetryProjector.project(
            workspaceID: "w", workspaceName: "W", runs: [bogusRun],
            connected: true, pendingSubmission: false, cancelRequested: false,
            uncertainSubmission: false, hasApprovalRequest: false, nowMs: nowMs
        )
        XCTAssertNil(snap.timing.queueMs, "Implausible 50-year queue delta must be rejected")
        XCTAssertEqual(snap.timing.totalElapsedMs, 4_000.0)
    }
}
