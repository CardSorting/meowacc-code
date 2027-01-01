// [LAYER: UI]
import AppKit
import Foundation
import XCTest
@testable import Heav3nsCode

final class McpDeployTests: XCTestCase {
    private var tempRoot: URL!

    override func setUpWithError() throws {
        try super.setUpWithError()
        tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("heav3ns-mcp-deploy-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let tempRoot {
            try? FileManager.default.removeItem(at: tempRoot)
        }
        try super.tearDownWithError()
    }

    private func makeFakeExecutable(name: String = "heav3ns-micro") throws -> URL {
        let dir = tempRoot.appendingPathComponent("bin with spaces", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent(name)
        try "#!/bin/sh\nexit 0\n".write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
        return url
    }

    func testSnippetRenderingHandlesSpacesInPathAndAllFormats() throws {
        let binPath = "/Users/dev/HEAV3NS-MICRO copy/target/release/heav3ns-micro"
        let wsPath = "/Users/dev/My Workspace/app's dir"
        let opts = McpLaunchOptions(
            binaryPath: binPath,
            workspacePath: wsPath,
            scopeToWorkspace: true,
            localOnly: true
        )

        // 1. Universal JSON
        let universal = McpDeployService.renderSnippet(format: .universalJSON, options: opts)
        let universalObj = try XCTUnwrap(
            try JSONSerialization.jsonObject(with: Data(universal.utf8)) as? [String: Any]
        )
        let mcpServers = try XCTUnwrap(universalObj["mcpServers"] as? [String: Any])
        let entry = try XCTUnwrap(mcpServers["heav3ns-micro"] as? [String: Any])
        XCTAssertEqual(entry["command"] as? String, binPath)
        XCTAssertEqual(entry["args"] as? [String], ["mcp", "--cwd", wsPath, "--local-only"])
        XCTAssertNil(entry["type"])

        // 2. VS Code JSON uses "servers" + "type": "stdio"
        let vsCode = McpDeployService.renderSnippet(format: .vsCodeJSON, options: opts)
        let vsCodeObj = try XCTUnwrap(
            try JSONSerialization.jsonObject(with: Data(vsCode.utf8)) as? [String: Any]
        )
        let servers = try XCTUnwrap(vsCodeObj["servers"] as? [String: Any])
        let vsEntry = try XCTUnwrap(servers["heav3ns-micro"] as? [String: Any])
        XCTAssertEqual(vsEntry["type"] as? String, "stdio")
        XCTAssertEqual(vsEntry["command"] as? String, binPath)

        // 3. Claude Code CLI & Shell properly POSIX-quote spaces and single quotes
        let claudeCLI = McpDeployService.renderSnippet(format: .claudeCodeCLI, options: opts)
        XCTAssertTrue(claudeCLI.hasPrefix("claude mcp add --transport stdio heav3ns-micro -- "))
        XCTAssertTrue(claudeCLI.contains("'/Users/dev/HEAV3NS-MICRO copy/target/release/heav3ns-micro'"))
        XCTAssertTrue(claudeCLI.contains("'/Users/dev/My Workspace/app'\\''s dir'"))

        let shell = McpDeployService.renderSnippet(format: .shellCommand, options: opts)
        XCTAssertTrue(shell.hasPrefix("'/Users/dev/HEAV3NS-MICRO copy/target/release/heav3ns-micro' mcp --cwd"))
    }

    func testAtomicDeployPreservesOtherServersCreatesBoundedBackupsAndRemovesCleanly() throws {
        let fakeBin = try makeFakeExecutable()
        let home = tempRoot.appendingPathComponent("home", isDirectory: true)
        let claudeURL = McpHostTarget.claudeDesktop.configFileURL(homeDirectory: home)
        try FileManager.default.createDirectory(at: claudeURL.deletingLastPathComponent(), withIntermediateDirectories: true)

        let existingJSON = """
        {
          "theme": "dark",
          "mcpServers": {
            "github": {
              "command": "/usr/local/bin/github-mcp",
              "args": ["stdio"]
            }
          }
        }
        """
        try existingJSON.write(to: claudeURL, atomically: true, encoding: .utf8)

        let opts = McpLaunchOptions(binaryPath: fakeBin.path)
        XCTAssertEqual(
            McpDeployService.inspectHost(.claudeDesktop, options: opts, homeDirectory: home),
            .notConfigured(appDetected: true)
        )

        // Deploy & verify preservation of unrelated keys and servers
        let written = try McpDeployService.deploy(to: .claudeDesktop, options: opts, homeDirectory: home)
        XCTAssertEqual(written, claudeURL)
        XCTAssertEqual(
            McpDeployService.inspectHost(.claudeDesktop, options: opts, homeDirectory: home),
            .installedCurrent
        )

        let parsed = try XCTUnwrap(
            try JSONSerialization.jsonObject(with: Data(contentsOf: claudeURL)) as? [String: Any]
        )
        XCTAssertEqual(parsed["theme"] as? String, "dark")
        let servers = try XCTUnwrap(parsed["mcpServers"] as? [String: Any])
        XCTAssertNotNil(servers["github"], "Deploy must preserve existing MCP servers")
        XCTAssertNotNil(servers["heav3ns-micro"])

        // Changing flags marks host as outdated
        let localOnlyOpts = McpLaunchOptions(binaryPath: fakeBin.path, localOnly: true)
        XCTAssertEqual(
            McpDeployService.inspectHost(.claudeDesktop, options: localOnlyOpts, homeDirectory: home),
            .installedOutdated(existingCommand: fakeBin.path)
        )

        // Multiple deploys keep backup count bounded <= 3
        for _ in 0..<5 {
            try McpDeployService.deploy(to: .claudeDesktop, options: localOnlyOpts, homeDirectory: home)
            Thread.sleep(forTimeInterval: 0.005)
        }
        let backups = try FileManager.default
            .contentsOfDirectory(at: claudeURL.deletingLastPathComponent(), includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "bak" }
        XCTAssertLessThanOrEqual(backups.count, 3)

        // Remove deletes only heav3ns-micro and keeps github intact
        try McpDeployService.remove(from: .claudeDesktop, homeDirectory: home)
        XCTAssertEqual(
            McpDeployService.inspectHost(.claudeDesktop, options: localOnlyOpts, homeDirectory: home),
            .notConfigured(appDetected: true)
        )
        let afterRemove = try XCTUnwrap(
            try JSONSerialization.jsonObject(with: Data(contentsOf: claudeURL)) as? [String: Any]
        )
        let remainingServers = try XCTUnwrap(afterRemove["mcpServers"] as? [String: Any])
        XCTAssertNotNil(remainingServers["github"])
        XCTAssertNil(remainingServers["heav3ns-micro"])
    }

    func testDeployFailsClosedOnCorruptedJsonOrMissingBinary() throws {
        let fakeBin = try makeFakeExecutable()
        let home = tempRoot.appendingPathComponent("home-corrupt", isDirectory: true)
        let cursorURL = McpHostTarget.cursor.configFileURL(homeDirectory: home)
        try FileManager.default.createDirectory(at: cursorURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        let corruptRaw = "{ not valid json"
        try corruptRaw.write(to: cursorURL, atomically: true, encoding: .utf8)

        let opts = McpLaunchOptions(binaryPath: fakeBin.path)
        if case .configCorrupted = McpDeployService.inspectHost(.cursor, options: opts, homeDirectory: home) {
            // expected
        } else {
            XCTFail("Expected .configCorrupted for invalid JSON")
        }

        XCTAssertThrowsError(try McpDeployService.deploy(to: .cursor, options: opts, homeDirectory: home))
        // File must remain completely untouched
        XCTAssertEqual(try String(contentsOf: cursorURL, encoding: .utf8), corruptRaw)

        // Missing binary fails closed
        let missingOpts = McpLaunchOptions(binaryPath: "/nonexistent/path/heav3ns-micro")
        XCTAssertThrowsError(
            try McpDeployService.deploy(to: .windsurf, options: missingOpts, homeDirectory: home)
        ) { err in
            XCTAssertEqual(err as? McpDeployError, .binaryNotFound)
        }
    }

    func testHandshakeParserAndEngineManagerNativeBinaryFilter() throws {
        let validStdout = """
        {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","serverInfo":{"name":"heav3ns-micro","version":"0.2.0"}}}
        {"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"heav3ns_delegate"},{"name":"heav3ns_status"}]}}
        """
        let parsed = McpDeployService.parseHandshakeOutput(Data(validStdout.utf8), latencyMs: 24)
        XCTAssertEqual(
            parsed,
            .verified(protocolVersion: "2025-03-26", serverVersion: "0.2.0", toolCount: 2, latencyMs: 24)
        )

        if case .failed = McpDeployService.parseHandshakeOutput(Data("garbage".utf8), latencyMs: 10) {
            // expected
        } else {
            XCTFail("Expected handshake failure on non-JSON-RPC output")
        }

        // EngineManager.resolveNativeMcpBinary must reject .js files and accept native executables
        let fakeJs = try makeFakeExecutable(name: "index.js")
        XCTAssertNil(EngineManager.shared.resolveNativeMcpBinary(override: fakeJs, environment: [:]))
        let fakeBin = try makeFakeExecutable(name: "heav3ns-micro")
        XCTAssertEqual(
            EngineManager.shared.resolveNativeMcpBinary(override: fakeBin, environment: [:]),
            fakeBin.standardizedFileURL
        )

        // End-to-end live probeHandshake test against a hermetic mock MCP server script
        let mockDir = tempRoot.appendingPathComponent("mock mcp", isDirectory: true)
        try FileManager.default.createDirectory(at: mockDir, withIntermediateDirectories: true)
        let mockServer = mockDir.appendingPathComponent("mock-heav3ns-micro")
        let script = """
        #!/bin/sh
        cat >/dev/null
        echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","serverInfo":{"name":"heav3ns-micro","version":"0.2.0"}}}'
        echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"heav3ns_delegate"},{"name":"heav3ns_status"},{"name":"heav3ns_doctor"}]}}'
        """
        try script.write(to: mockServer, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: mockServer.path)

        final class ResultBox: @unchecked Sendable {
            private let lock = NSLock()
            private var storage: McpHandshakeResult?
            func set(_ v: McpHandshakeResult) { lock.lock(); storage = v; lock.unlock() }
            func get() -> McpHandshakeResult? { lock.lock(); defer { lock.unlock() }; return storage }
        }
        let exp = expectation(description: "MCP probeHandshake completes")
        let box = ResultBox()
        McpDeployService.probeHandshake(options: McpLaunchOptions(binaryPath: mockServer.path), timeoutSeconds: 3.0) { res in
            box.set(res)
            exp.fulfill()
        }
        wait(for: [exp], timeout: 5.0)
        if case .verified(let proto, let ver, let tools, let ms) = box.get() {
            XCTAssertEqual(proto, "2025-03-26")
            XCTAssertEqual(ver, "0.2.0")
            XCTAssertEqual(tools, 3)
            XCTAssertGreaterThan(ms, 0)
        } else {
            XCTFail("Expected verified handshake result, got: \(String(describing: box.get()))")
        }
    }

    @MainActor
    func testTopBarMcpControlsAndOneClickCopyOnMainChatPage() throws {
        _ = NSApplication.shared
        let runtime = SharedStudioRuntime(client: RuntimeClient())
        defer { runtime.dispose() }
        let home = StudioHomeContainerView(
            runtime: runtime,
            ideHubView: NSView(),
            orgSubtitle: "Northstar · Studio",
            showSwarmRadar: true,
            startRuntimeImmediately: false
        )
        defer { home.dispose() }

        XCTAssertEqual(home.topBar.mcpAnchorView.identifier?.rawValue, "topbar.mcpButton")
        XCTAssertEqual(home.topBar.mcpQuickCopyButton.identifier?.rawValue, "topbar.mcpCopyButton")
        XCTAssertFalse(home.topBar.mcpAnchorView.isHidden)
        XCTAssertFalse(home.topBar.mcpQuickCopyButton.isHidden)

        let copied = home.copyMcpConfigToClipboard()
        let pasteboardText = NSPasteboard.general.string(forType: .string)
        XCTAssertEqual(pasteboardText, copied)
        let obj = try XCTUnwrap(
            try JSONSerialization.jsonObject(with: Data(copied.utf8)) as? [String: Any]
        )
        let servers = try XCTUnwrap(obj["mcpServers"] as? [String: Any])
        XCTAssertNotNil(servers["heav3ns-micro"])
    }
}
