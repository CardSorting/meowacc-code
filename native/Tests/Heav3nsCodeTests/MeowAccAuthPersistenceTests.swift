// [LAYER: INFRASTRUCTURE]
import AppKit
import XCTest
@testable import Heav3nsCode

@MainActor
final class MeowAccAuthPersistenceTests: XCTestCase {
    override func tearDown() {
        MeowAccSession.shared.resetForTests()
        super.tearDown()
    }

    func testLauncherPresentDoesNotFlashOnboardingGateWhileCheckingLocalAuth() throws {
        _ = NSApplication.shared
        let suite = "MeowAccAuthPersistenceTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }

        // Stub CLI that sleeps briefly before returning an authenticated local session (sync: false)
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("meow-auth-stub-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let stub = dir.appendingPathComponent("stub-account.sh")
        let script = """
        #!/bin/sh
        while IFS= read -r line; do
          id=$(printf '%s' "$line" | sed -n 's/.*"id":"\\([^"]*\\)".*/\\1/p')
          sleep 0.15
          printf '{"v":1,"kind":"response","id":"%s","result":{"authenticated":true,"legalAccepted":true,"endpointUrl":"https://meowacc.com","displayName":"Egg","orgId":"org_1","orgName":"MEOW/ACC","planTier":"studio","seatRole":"owner","seatStatus":"active","telemetryOptIn":true,"currentMonthSpendUsd":0,"capBreached":false,"workspaces":[]}}\\n' "$id"
        done
        """
        try script.write(to: stub, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: stub.path)

        let client = AccountClient(cli: stub)
        let launcher = LauncherWindow(
            library: ProjectLibrary(defaults: defaults),
            defaults: defaults,
            accountClient: client
        )
        defer { launcher.dispose(); launcher.window?.close() }

        // Calling present() immediately after init (just like App.swift showLauncher()) must NOT flash OperationalGateView!
        launcher.present(account: false)
        func allViews(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(allViews) }
        let immediateViews = allViews(try XCTUnwrap(launcher.window?.contentView))
        XCTAssertTrue(
            immediateViews.compactMap { $0 as? OperationalGateView }.isEmpty,
            "present() must not flash OperationalGateView while checking persisted local auth"
        )

        // Wait for the local status response to arrive and unlock directly into Projects
        let unlocked = expectation(description: "Launcher unlocks from persisted local auth")
        launcher.onAuthUnlocked = { unlocked.fulfill() }
        wait(for: [unlocked], timeout: 3.0)

        XCTAssertTrue(launcher.isOperationalAccessUnlocked)
        let finalViews = allViews(try XCTUnwrap(launcher.window?.contentView))
        XCTAssertTrue(
            finalViews.compactMap { $0 as? OperationalGateView }.isEmpty,
            "Authenticated launcher must go straight to Projects without showing onboarding"
        )
    }

    func testStableDeviceIDIsConsistentAcrossReads() {
        let first = AccountClient.resolveStableDeviceID()
        let second = AccountClient.resolveStableDeviceID()
        XCTAssertNotNil(first)
        XCTAssertEqual(first, second)
        XCTAssertFalse((first ?? "").isEmpty)
    }
}
