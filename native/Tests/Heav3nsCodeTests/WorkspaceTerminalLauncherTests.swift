// [LAYER: UI]
import Foundation
import XCTest
@testable import Heav3nsCode

final class WorkspaceTerminalLauncherTests: XCTestCase {
    func testProtectedFolderNameIdentifiesDocumentsDesktopDownloads() {
        let home = URL(fileURLWithPath: "/Users/tester", isDirectory: true)
        XCTAssertEqual(
            WorkspaceTerminalLauncher.protectedFolderName(
                for: URL(fileURLWithPath: "/Users/tester/Documents/excite-bike", isDirectory: true),
                homeDirectory: home
            ),
            "Documents"
        )
        XCTAssertEqual(
            WorkspaceTerminalLauncher.protectedFolderName(
                for: URL(fileURLWithPath: "/Users/tester/Desktop/project", isDirectory: true),
                homeDirectory: home
            ),
            "Desktop"
        )
        XCTAssertEqual(
            WorkspaceTerminalLauncher.protectedFolderName(
                for: URL(fileURLWithPath: "/Users/tester/Downloads/archive", isDirectory: true),
                homeDirectory: home
            ),
            "Downloads"
        )
        XCTAssertNil(
            WorkspaceTerminalLauncher.protectedFolderName(
                for: URL(fileURLWithPath: "/Users/tester/Projects/app", isDirectory: true),
                homeDirectory: home
            )
        )
    }

    func testCheckFolderAccessFlagsTCCPermissionDeniedInDocuments() {
        let home = URL(fileURLWithPath: "/Users/tester", isDirectory: true)
        let docsProject = URL(fileURLWithPath: "/Users/tester/Documents/excite-bike", isDirectory: true)
        let denied = WorkspaceTerminalLauncher.checkFolderAccess(docsProject, homeDirectory: home) { _ in
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(EPERM), userInfo: nil)
        }
        guard case .permissionDenied(let folderName, let message, let privacyURL) = denied else {
            return XCTFail("Expected permissionDenied for EPERM in Documents")
        }
        XCTAssertEqual(folderName, "Documents")
        XCTAssertTrue(message.contains("Privacy & Security → Files and Folders"))
        XCTAssertEqual(privacyURL, WorkspaceTerminalLauncher.filesAndFoldersPrivacyURL)

        let ok = WorkspaceTerminalLauncher.checkFolderAccess(docsProject, homeDirectory: home) { _ in ["Makefile"] }
        XCTAssertEqual(ok, .accessible)
    }

    func testPrivacyURLDistinguishesAutomationFromFilesAndFolders() {
        let aeError = NSError(domain: NSOSStatusErrorDomain, code: -1743, userInfo: [NSLocalizedDescriptionKey: "Not authorized to send Apple events to Terminal."])
        XCTAssertTrue(WorkspaceTerminalLauncher.isPermissionError(aeError))
        XCTAssertEqual(WorkspaceTerminalLauncher.privacyURL(for: aeError), WorkspaceTerminalLauncher.automationPrivacyURL)

        let fsError = NSError(domain: NSPOSIXErrorDomain, code: Int(EPERM), userInfo: [NSLocalizedDescriptionKey: "Operation not permitted"])
        XCTAssertTrue(WorkspaceTerminalLauncher.isPermissionError(fsError))
        XCTAssertEqual(WorkspaceTerminalLauncher.privacyURL(for: fsError), WorkspaceTerminalLauncher.filesAndFoldersPrivacyURL)
    }

    func testResolveTerminalApplicationHonorsOverrideAndBundleFallback() {
        let ghostty = WorkspaceTerminalLauncher.resolveTerminalApplication(
            environment: ["HEAV3NS_TERMINAL": "/Applications/Ghostty.app"],
            bundleResolver: { _ in nil },
            exists: { $0 == "/Applications/Ghostty.app" }
        )
        XCTAssertEqual(ghostty.path, "/Applications/Ghostty.app")

        let itermByBundle = WorkspaceTerminalLauncher.resolveTerminalApplication(
            environment: ["HEAV3NS_TERMINAL": "com.googlecode.iterm2"],
            bundleResolver: { $0 == "com.googlecode.iterm2" ? URL(fileURLWithPath: "/Applications/iTerm.app") : nil },
            exists: { $0 == "/Applications/iTerm.app" }
        )
        XCTAssertEqual(itermByBundle.path, "/Applications/iTerm.app")

        let nonAppOverride = WorkspaceTerminalLauncher.resolveTerminalApplication(
            environment: ["HEAV3NS_TERMINAL": "/bin/zsh"],
            bundleResolver: { _ in nil },
            exists: { $0 == "/bin/zsh" }
        )
        XCTAssertEqual(nonAppOverride.path, "/System/Applications/Utilities/Terminal.app")

        let fileURL = URL(fileURLWithPath: "/Users/tester/Documents/excite-bike/main.c")
        XCTAssertEqual(
            WorkspaceTerminalLauncher.targetDirectory(for: fileURL, isDirectory: false).path,
            "/Users/tester/Documents/excite-bike"
        )
        let dirURL = URL(fileURLWithPath: "/Users/tester/Documents/excite-bike", isDirectory: true)
        XCTAssertEqual(
            WorkspaceTerminalLauncher.targetDirectory(for: dirURL, isDirectory: true).path,
            "/Users/tester/Documents/excite-bike"
        )

        let fallback = WorkspaceTerminalLauncher.resolveTerminalApplication(
            environment: [:],
            bundleResolver: { _ in nil },
            exists: { _ in false }
        )
        XCTAssertEqual(fallback.path, "/System/Applications/Utilities/Terminal.app")
    }

    func testOpenInTerminalTargetsDirectoryAndFormatsProtectedFolderErrors() {
        let home = URL(fileURLWithPath: "/Users/tester", isDirectory: true)
        let docsProject = URL(fileURLWithPath: "/Users/tester/Documents/excite-bike", isDirectory: true)
        let fakeTerminal = URL(fileURLWithPath: "/System/Applications/Utilities/Terminal.app", isDirectory: true)
        var openedTarget: URL?
        var openedApp: URL?
        var succeeded = false

        WorkspaceTerminalLauncher.openInTerminal(
            folder: docsProject,
            terminalAppURL: fakeTerminal,
            openWithApp: { target, app, done in
                openedTarget = target
                openedApp = app
                done(nil)
            }
        ) { result in
            if case .success = result { succeeded = true }
        }

        XCTAssertTrue(succeeded)
        XCTAssertEqual(openedTarget?.path, docsProject.standardizedFileURL.path)
        XCTAssertEqual(openedApp?.path, fakeTerminal.path)

        let msg = WorkspaceTerminalLauncher.terminalFailureMessage(
            for: docsProject,
            error: NSError(domain: NSPOSIXErrorDomain, code: Int(EPERM), userInfo: [NSLocalizedDescriptionKey: "Operation not permitted"]),
            homeDirectory: home
        )
        XCTAssertTrue(msg.contains("Documents"))
        XCTAssertTrue(msg.contains("Files and Folders"))
    }

    func testSnakeCasePostureSlugsParseCorrectly() {
        XCTAssertEqual(ExecutionPostureStop.parse("accept_edits"), .acceptEdits)
        XCTAssertEqual(ExecutionPostureStop.parse("auto_review"), .autoReview)
        XCTAssertEqual(ExecutionPostureStop.parse("full_access"), .fullAccess)
    }

    func testNativeInfoPlistAndEntitlementsDeclareTCCAndAppleEvents() throws {
        let nativeRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let plistData = try Data(contentsOf: nativeRoot.appendingPathComponent("Info.plist"))
        let plist = try XCTUnwrap(
            try PropertyListSerialization.propertyList(from: plistData, format: nil) as? [String: Any]
        )
        for key in [
            "NSDocumentsFolderUsageDescription",
            "NSDesktopFolderUsageDescription",
            "NSDownloadsFolderUsageDescription",
            "NSAppleEventsUsageDescription",
        ] {
            let value = plist[key] as? String
            XCTAssertNotNil(value, "Info.plist must declare \(key)")
            XCTAssertFalse(value?.isEmpty ?? true, "\(key) must not be empty")
        }

        let entData = try Data(contentsOf: nativeRoot.appendingPathComponent("App.entitlements"))
        let entitlements = try XCTUnwrap(
            try PropertyListSerialization.propertyList(from: entData, format: nil) as? [String: Any]
        )
        XCTAssertEqual(entitlements["com.apple.security.automation.apple-events"] as? Bool, true)
    }
}
