// [LAYER: PLUMBING]
import AppKit
import XCTest
@testable import Heav3nsCode

final class WorkspaceHygieneTests: XCTestCase {
    func testDecodesSweepReportAndFormatsHumanReadableSummary() throws {
        let payload: [String: Any] = [
            "automatic": true,
            "status": [
                "enabled": true,
                "totalReclaimedBytes": UInt64(32_749_125_632),
                "sweepCount": UInt64(3),
                "policy": ["intervalSecs": 21_600]
            ],
            "report": [
                "workspaceRoot": "/tmp/demo-repo",
                "mode": "scheduled",
                "startedAtMs": 1_700_000_000_000.0,
                "durationMs": UInt64(420),
                "reclaimableBytes": UInt64(29_000_000_000),
                "reclaimedBytes": UInt64(29_056_000_000),
                "removedCount": 2,
                "gitGcRan": true,
                "gitLooseObjectsBefore": 5_140,
                "gitBytesBefore": UInt64(197_132_288),
                "gitBytesAfter": UInt64(138_412_032),
                "casReconciled": true,
                "diskFreeBytes": UInt64(180_000_000_000),
                "diskTotalBytes": UInt64(1_000_000_000_000),
                "diskPressure": "healthy",
                "walkBudgetReached": false,
                "removedItems": [
                    [
                        "relativePath": "target/",
                        "kind": "rust_target",
                        "sizeBytes": UInt64(28_991_029_248),
                        "fileCount": 121_000,
                        "ageSecs": UInt64(7_200),
                        "action": "sweep",
                        "reason": "Exceeds 2.0 GB cache ceiling"
                    ],
                    [
                        "relativePath": "frontend/tsconfig.tsbuildinfo",
                        "kind": "type_script_incremental",
                        "sizeBytes": UInt64(1_048_576),
                        "fileCount": 1,
                        "ageSecs": UInt64(3_600),
                        "action": "sweep",
                        "reason": "Ephemeral incremental/OS metadata file"
                    ]
                ],
                "untouchedAdvisories": [
                    [
                        "relativePath": "frontend/node_modules/",
                        "kind": "protected_dependency",
                        "sizeBytes": UInt64(168_820_736),
                        "fileCount": 14_000,
                        "ageSecs": UInt64(86_400),
                        "action": "keep_protected",
                        "reason": "Kept so builds and tests work without reinstalling"
                    ]
                ],
                "skippedItems": [],
                "orphanProcessAdvisories": [
                    "PID 89802 running for 2-01:12:00: cargo test --test cms_suite (left untouched)"
                ],
                "nextScheduledAtMs": 1_700_021_600_000.0,
                "summary": "Reclaimed 27.1 GB (2 cache item(s) cleared + git gc compacted 188 MB -> 132 MB)."
            ]
        ]

        let details = try XCTUnwrap(WorkspaceHygieneDetails(payload))
        XCTAssertTrue(details.enabled)
        XCTAssertEqual(details.intervalHours, 6)
        XCTAssertEqual(details.sweepCount, 3)

        let notice = try XCTUnwrap(details.noticeSummary(automatic: true))
        XCTAssertTrue(notice.contains("Auto-Sweeper reclaimed"))
        XCTAssertTrue(notice.contains("git status clean"))

        let text = details.text
        XCTAssertTrue(text.contains("Auto-Sweeper Schedule"))
        XCTAssertTrue(text.contains("target/"))
        XCTAssertTrue(text.contains("frontend/node_modules/"))
        XCTAssertTrue(text.contains("PID 89802"))
        XCTAssertTrue(text.contains("Git Object Compaction"))
    }

    func testLowDiskPressureProducesUrgentNotice() throws {
        let payload: [String: Any] = [
            "report": [
                "workspaceRoot": "/tmp/full-disk",
                "mode": "audit",
                "startedAtMs": 1_700_000_000_000.0,
                "durationMs": UInt64(50),
                "reclaimableBytes": UInt64(0),
                "reclaimedBytes": UInt64(0),
                "removedCount": 0,
                "gitGcRan": false,
                "gitLooseObjectsBefore": 0,
                "gitBytesBefore": UInt64(0),
                "gitBytesAfter": UInt64(0),
                "casReconciled": false,
                "diskFreeBytes": UInt64(1_500_000_000),
                "diskTotalBytes": UInt64(500_000_000_000),
                "diskPressure": "critical",
                "walkBudgetReached": false,
                "removedItems": [],
                "untouchedAdvisories": [],
                "skippedItems": [],
                "orphanProcessAdvisories": [],
                "nextScheduledAtMs": 0.0,
                "summary": "Disk pressure critical."
            ]
        ]
        let details = try XCTUnwrap(WorkspaceHygieneDetails(payload))
        let notice = try XCTUnwrap(details.noticeSummary(automatic: true))
        XCTAssertTrue(notice.contains("Low disk space"))
    }

    func testSurgicalPruneAndInlineActionsFormatCleanly() throws {
        let payload: [String: Any] = [
            "status": [
                "enabled": false,
                "policy": ["intervalSecs": 43_200]
            ],
            "report": [
                "workspaceRoot": "/tmp/warm-repo",
                "mode": "audit",
                "startedAtMs": 1_700_000_000_000.0,
                "durationMs": UInt64(18),
                "reclaimableBytes": UInt64(900_000_000),
                "reclaimedBytes": UInt64(0),
                "removedCount": 2,
                "gitGcRan": false,
                "gitLooseObjectsBefore": 12,
                "gitBytesBefore": UInt64(10_000_000),
                "gitBytesAfter": UInt64(10_000_000),
                "casReconciled": false,
                "diskFreeBytes": UInt64(100_000_000_000),
                "diskTotalBytes": UInt64(500_000_000_000),
                "diskPressure": "healthy",
                "walkBudgetReached": false,
                "removedItems": [
                    [
                        "relativePath": "target/",
                        "kind": "rust_target",
                        "sizeBytes": UInt64(850_000_000),
                        "fileCount": 420,
                        "ageSecs": UInt64(600),
                        "action": "prune_surgical",
                        "reason": "Surgical prune of stale incremental & superseded deps",
                        "sizeEstimated": true
                    ],
                    [
                        "relativePath": ".heav3ns-sweep-trash-1-2/",
                        "kind": "stale_trash_recovery",
                        "sizeBytes": UInt64(50_000_000),
                        "fileCount": 10,
                        "ageSecs": UInt64(900),
                        "action": "sweep",
                        "reason": "Completing interrupted sweep cleanup",
                        "sizeEstimated": false
                    ]
                ],
                "untouchedAdvisories": [],
                "skippedItems": [],
                "orphanProcessAdvisories": [],
                "nextScheduledAtMs": 0.0,
                "summary": "Found 858 MB across 2 reclaimable cache item(s)."
            ]
        ]

        let details = try XCTUnwrap(WorkspaceHygieneDetails(payload))
        XCTAssertFalse(details.enabled)
        XCTAssertEqual(details.intervalHours, 12)
        XCTAssertTrue(details.inlineActionTitles.contains("Enable Auto-Sweeper"))
        XCTAssertTrue(details.inlineActionTitles.contains("Sweep Stale Caches (Safe)"))
        XCTAssertTrue(details.text.contains("[Surgical warm prune]"))
        XCTAssertTrue(details.text.contains("[Crash recovery]"))
        XCTAssertTrue(details.text.contains("~"))
    }
}
