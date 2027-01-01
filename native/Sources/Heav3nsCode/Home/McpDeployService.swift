// [LAYER: PLUMBING]
import Foundation

/// Supported MCP snippet formats for one-click copy across popular AI hosts and terminals.
enum McpConfigFormat: Int, CaseIterable, Equatable, Sendable {
    case universalJSON = 0
    case claudeCodeCLI = 1
    case vsCodeJSON = 2
    case shellCommand = 3

    var shortLabel: String {
        switch self {
        case .universalJSON: return "JSON"
        case .claudeCodeCLI: return "Claude CLI"
        case .vsCodeJSON: return "VS Code"
        case .shellCommand: return "Shell"
        }
    }

    var helperCaption: String {
        switch self {
        case .universalJSON:
            return "Paste into Claude Desktop, Cursor, Windsurf, Antigravity, or any MCP client."
        case .claudeCodeCLI:
            return "Run once in Terminal to register HEAV3NS-MICRO in Claude Code."
        case .vsCodeJSON:
            return "Paste into VS Code User mcp.json or .vscode/mcp.json."
        case .shellCommand:
            return "Launch the native JSON-RPC 2.0 MCP server directly over stdio."
        }
    }
}

/// Canonical options controlling how `heav3ns-micro mcp` is launched and deployed.
struct McpLaunchOptions: Equatable, Sendable {
    var binaryPath: String?
    var workspacePath: String?
    var scopeToWorkspace: Bool = false
    var localOnly: Bool = false
    var allowDirectTools: Bool = false
    var serverName: String = "heav3ns-micro"

    var effectiveCommandPath: String {
        let trimmed = binaryPath?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return trimmed.isEmpty ? "heav3ns-micro" : trimmed
    }

    var hasResolvedBinary: Bool {
        guard let path = binaryPath?.trimmingCharacters(in: .whitespacesAndNewlines), !path.isEmpty else {
            return false
        }
        return FileManager.default.isExecutableFile(atPath: path)
    }

    func resolvedArguments() -> [String] {
        var args = ["mcp"]
        if scopeToWorkspace,
           let ws = workspacePath?.trimmingCharacters(in: .whitespacesAndNewlines),
           !ws.isEmpty {
            args.append(contentsOf: ["--cwd", ws])
        }
        if localOnly {
            args.append("--local-only")
        }
        if allowDirectTools {
            args.append("--allow-direct-tools")
        }
        return args
    }
}

/// Industry-standard macOS MCP host targets that support one-click atomic JSON deployment.
enum McpHostTarget: String, CaseIterable, Equatable, Sendable {
    case claudeDesktop
    case cursor
    case vsCode
    case windsurf
    case antigravity

    var displayName: String {
        switch self {
        case .claudeDesktop: return "Claude Desktop"
        case .cursor: return "Cursor"
        case .vsCode: return "VS Code"
        case .windsurf: return "Windsurf"
        case .antigravity: return "Antigravity"
        }
    }

    var rootServersKey: String {
        switch self {
        case .vsCode: return "servers"
        case .claudeDesktop, .cursor, .windsurf, .antigravity: return "mcpServers"
        }
    }

    var includesStdioTypeField: Bool {
        self == .vsCode
    }

    func configFileURL(homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        switch self {
        case .claudeDesktop:
            return homeDirectory
                .appendingPathComponent("Library/Application Support/Claude/claude_desktop_config.json")
        case .cursor:
            return homeDirectory.appendingPathComponent(".cursor/mcp.json")
        case .vsCode:
            return homeDirectory
                .appendingPathComponent("Library/Application Support/Code/User/mcp.json")
        case .windsurf:
            return homeDirectory.appendingPathComponent(".codeium/windsurf/mcp_config.json")
        case .antigravity:
            return homeDirectory.appendingPathComponent(".gemini/antigravity/mcp_config.json")
        }
    }

    func isAppInstalled(
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        applicationsDirectory: URL = URL(fileURLWithPath: "/Applications", isDirectory: true)
    ) -> Bool {
        let fm = FileManager.default
        let configDir = configFileURL(homeDirectory: homeDirectory).deletingLastPathComponent()
        if fm.fileExists(atPath: configDir.path) { return true }
        let bundleNames: [String]
        switch self {
        case .claudeDesktop: bundleNames = ["Claude.app"]
        case .cursor: bundleNames = ["Cursor.app"]
        case .vsCode: bundleNames = ["Visual Studio Code.app", "Visual Studio Code - Insiders.app"]
        case .windsurf: bundleNames = ["Windsurf.app"]
        case .antigravity: bundleNames = ["Antigravity.app"]
        }
        return bundleNames.contains { fm.fileExists(atPath: applicationsDirectory.appendingPathComponent($0).path) }
    }
}

/// Live inspection state of `heav3ns-micro` inside a specific MCP host config file.
enum McpHostInstallState: Equatable, Sendable {
    case installedCurrent
    case installedOutdated(existingCommand: String)
    case notConfigured(appDetected: Bool)
    case configCorrupted(reason: String)

    var isInstalled: Bool {
        switch self {
        case .installedCurrent, .installedOutdated: return true
        case .notConfigured, .configCorrupted: return false
        }
    }
}

/// Result of a live JSON-RPC 2.0 `initialize` + `tools/list` probe against `heav3ns-micro mcp`.
enum McpHandshakeResult: Equatable, Sendable {
    case verified(protocolVersion: String, serverVersion: String, toolCount: Int, latencyMs: Int)
    case failed(message: String)
}

enum McpDeployError: LocalizedError, Equatable {
    case binaryNotFound
    case invalidExistingJSON(path: String, detail: String)
    case invalidRootContainer(path: String)
    case invalidServersSection(path: String, key: String)

    var errorDescription: String? {
        switch self {
        case .binaryNotFound:
            return "Native heav3ns-micro binary not found. Build release or install MEOWACC.app first."
        case .invalidExistingJSON(let path, let detail):
            return "Refused to overwrite malformed JSON at \(path): \(detail)"
        case .invalidRootContainer(let path):
            return "Refused to overwrite \(path): top-level JSON value must be an object."
        case .invalidServersSection(let path, let key):
            return "Refused to overwrite \(path): '\(key)' must be a JSON object."
        }
    }
}

/// Sovereign MCP config renderer, atomic backup-guarded host deployer, and live handshake prober.
enum McpDeployService {
    private static let maxBackupFiles = 3

    /// Safely single-quotes a POSIX shell argument so paths with spaces (e.g. `HEAV3NS-MICRO copy`)
    /// or metacharacters never break when pasted into Terminal.
    static func posixShellQuote(_ value: String) -> String {
        if value.isEmpty { return "''" }
        let safeCharset = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_@%+=:,./-")
        if value.unicodeScalars.allSatisfy({ safeCharset.contains($0) }) {
            return value
        }
        return "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }

    static func serverEntryObject(for options: McpLaunchOptions, includeStdioType: Bool) -> [String: Any] {
        var entry: [String: Any] = [
            "command": options.effectiveCommandPath,
            "args": options.resolvedArguments()
        ]
        if includeStdioType {
            entry["type"] = "stdio"
        }
        return entry
    }

    /// Renders a copy-ready configuration snippet for the chosen host format.
    static func renderSnippet(format: McpConfigFormat, options: McpLaunchOptions) -> String {
        let cmd = options.effectiveCommandPath
        let args = options.resolvedArguments()
        switch format {
        case .universalJSON:
            let root: [String: Any] = [
                "mcpServers": [
                    options.serverName: serverEntryObject(for: options, includeStdioType: false)
                ]
            ]
            return prettyJSON(root)
        case .vsCodeJSON:
            let root: [String: Any] = [
                "servers": [
                    options.serverName: serverEntryObject(for: options, includeStdioType: true)
                ]
            ]
            return prettyJSON(root)
        case .claudeCodeCLI:
            let quotedParts = ([cmd] + args).map(posixShellQuote).joined(separator: " ")
            return "claude mcp add --transport stdio \(posixShellQuote(options.serverName)) -- \(quotedParts)"
        case .shellCommand:
            return ([cmd] + args).map(posixShellQuote).joined(separator: " ")
        }
    }

    /// Inspects whether `heav3ns-micro` is currently configured in a host app's MCP config file.
    static func inspectHost(
        _ target: McpHostTarget,
        options: McpLaunchOptions,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        applicationsDirectory: URL = URL(fileURLWithPath: "/Applications", isDirectory: true)
    ) -> McpHostInstallState {
        let fileURL = target.configFileURL(homeDirectory: homeDirectory)
        let appDetected = target.isAppInstalled(
            homeDirectory: homeDirectory,
            applicationsDirectory: applicationsDirectory
        )
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return .notConfigured(appDetected: appDetected)
        }
        guard let data = try? Data(contentsOf: fileURL) else {
            return .configCorrupted(reason: "Unreadable config file")
        }
        let trimmed = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if trimmed.isEmpty {
            return .notConfigured(appDetected: appDetected)
        }
        let parsed: Any
        do {
            parsed = try JSONSerialization.jsonObject(with: data, options: [])
        } catch {
            return .configCorrupted(reason: "Malformed JSON")
        }
        guard let root = parsed as? [String: Any] else {
            return .configCorrupted(reason: "Top-level JSON is not an object")
        }
        guard let rawServers = root[target.rootServersKey] else {
            return .notConfigured(appDetected: appDetected)
        }
        guard let servers = rawServers as? [String: Any] else {
            return .configCorrupted(reason: "'\(target.rootServersKey)' is not an object")
        }
        guard let existing = servers[options.serverName] as? [String: Any] else {
            return .notConfigured(appDetected: appDetected)
        }
        let existingCommand = existing["command"] as? String ?? ""
        let existingArgs = existing["args"] as? [String] ?? []
        let expectedArgs = options.resolvedArguments()
        let typeMatches = !target.includesStdioTypeField || ((existing["type"] as? String) == "stdio")
        if existingCommand == options.effectiveCommandPath && existingArgs == expectedArgs && typeMatches {
            return .installedCurrent
        }
        return .installedOutdated(existingCommand: existingCommand)
    }

    /// Atomically deploys or updates `heav3ns-micro` inside the target host's MCP config file,
    /// preserving all unrelated keys/servers and creating a bounded `.bak` backup before mutation.
    @discardableResult
    static func deploy(
        to target: McpHostTarget,
        options: McpLaunchOptions,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        requireExecutableBinary: Bool = true
    ) throws -> URL {
        if requireExecutableBinary && !options.hasResolvedBinary {
            throw McpDeployError.binaryNotFound
        }
        let fileURL = target.configFileURL(homeDirectory: homeDirectory)
        var root = try loadMutableRootObject(at: fileURL)
        var servers: [String: Any]
        if let existingServers = root[target.rootServersKey] {
            guard let dict = existingServers as? [String: Any] else {
                throw McpDeployError.invalidServersSection(path: fileURL.path, key: target.rootServersKey)
            }
            servers = dict
        } else {
            servers = [:]
        }
        servers[options.serverName] = serverEntryObject(
            for: options,
            includeStdioType: target.includesStdioTypeField
        )
        root[target.rootServersKey] = servers
        try atomicWriteJSON(root, to: fileURL)
        return fileURL
    }

    /// Atomically removes `heav3ns-micro` from a host's MCP config file while keeping all other servers intact.
    static func remove(
        from target: McpHostTarget,
        serverName: String = "heav3ns-micro",
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) throws {
        let fileURL = target.configFileURL(homeDirectory: homeDirectory)
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return }
        var root = try loadMutableRootObject(at: fileURL)
        guard var servers = root[target.rootServersKey] as? [String: Any] else { return }
        guard servers.removeValue(forKey: serverName) != nil else { return }
        root[target.rootServersKey] = servers
        try atomicWriteJSON(root, to: fileURL)
    }

    /// Runs a real, bounded-timeout JSON-RPC 2.0 `initialize` + `tools/list` probe against `heav3ns-micro mcp`.
    static func probeHandshake(
        options: McpLaunchOptions,
        timeoutSeconds: TimeInterval = 4.0,
        completion: @escaping @Sendable (McpHandshakeResult) -> Void
    ) {
        guard options.hasResolvedBinary, let binPath = options.binaryPath else {
            completion(.failed(message: McpDeployError.binaryNotFound.localizedDescription))
            return
        }
        DispatchQueue.global(qos: .userInitiated).async {
            let start = Date()
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: binPath)
            proc.arguments = options.resolvedArguments()
            let stdinPipe = Pipe()
            let stdoutPipe = Pipe()
            let stderrPipe = Pipe()
            proc.standardInput = stdinPipe
            proc.standardOutput = stdoutPipe
            proc.standardError = stderrPipe

            do {
                try proc.run()
            } catch {
                completion(.failed(message: "Failed to launch binary: \(error.localizedDescription)"))
                return
            }

            let initReq = #"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"meowacc-studio","version":"1.0"}}}"# + "\n"
            let readyNotif = #"{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}"# + "\n"
            let listReq = #"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"# + "\n"
            if let payload = (initReq + readyNotif + listReq).data(using: .utf8) {
                stdinPipe.fileHandleForWriting.write(payload)
            }
            try? stdinPipe.fileHandleForWriting.close()

            let finished = DispatchSemaphore(value: 0)
            var outData = Data()
            DispatchQueue.global(qos: .utility).async {
                outData = stdoutPipe.fileHandleForReading.readDataToEndOfFile()
                finished.signal()
            }

            let waited = finished.wait(timeout: .now() + max(0.5, timeoutSeconds))
            if waited == .timedOut {
                if proc.isRunning { proc.terminate() }
                completion(.failed(message: "MCP handshake timed out after \(Int(timeoutSeconds))s"))
                return
            }
            if proc.isRunning { proc.terminate() }
            let elapsedMs = max(1, Int(Date().timeIntervalSince(start) * 1000))
            let result = parseHandshakeOutput(outData, latencyMs: elapsedMs)
            completion(result)
        }
    }

    static func parseHandshakeOutput(_ data: Data, latencyMs: Int) -> McpHandshakeResult {
        guard let text = String(data: data, encoding: .utf8) else {
            return .failed(message: "Server emitted non-UTF-8 stdout")
        }
        var protocolVersion: String?
        var serverVersion: String?
        var toolCount: Int?
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            guard line.hasPrefix("{"),
                  let lineData = line.data(using: .utf8),
                  let obj = (try? JSONSerialization.jsonObject(with: lineData)) as? [String: Any],
                  let result = obj["result"] as? [String: Any] else { continue }
            if let id = obj["id"] as? Int, id == 1 {
                protocolVersion = result["protocolVersion"] as? String
                if let info = result["serverInfo"] as? [String: Any] {
                    serverVersion = info["version"] as? String
                }
            } else if let id = obj["id"] as? Int, id == 2 {
                if let tools = result["tools"] as? [Any] {
                    toolCount = tools.count
                }
            }
        }
        guard let proto = protocolVersion else {
            return .failed(message: "No valid JSON-RPC initialize response received")
        }
        return .verified(
            protocolVersion: proto,
            serverVersion: serverVersion ?? "unknown",
            toolCount: toolCount ?? 0,
            latencyMs: latencyMs
        )
    }

    private static func loadMutableRootObject(at fileURL: URL) throws -> [String: Any] {
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return [:]
        }
        let data = try Data(contentsOf: fileURL)
        let trimmed = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if trimmed.isEmpty { return [:] }
        let parsed: Any
        do {
            parsed = try JSONSerialization.jsonObject(with: data, options: [])
        } catch {
            throw McpDeployError.invalidExistingJSON(path: fileURL.path, detail: error.localizedDescription)
        }
        guard let dict = parsed as? [String: Any] else {
            throw McpDeployError.invalidRootContainer(path: fileURL.path)
        }
        return dict
    }

    private static func atomicWriteJSON(_ root: [String: Any], to fileURL: URL) throws {
        let fm = FileManager.default
        let dir = fileURL.deletingLastPathComponent()
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        if fm.fileExists(atPath: fileURL.path) {
            createBoundedBackup(of: fileURL)
        }
        let jsonString = prettyJSON(root) + "\n"
        guard let data = jsonString.data(using: .utf8) else { return }
        try data.write(to: fileURL, options: .atomic)
    }

    private static func createBoundedBackup(of fileURL: URL) {
        let fm = FileManager.default
        let dir = fileURL.deletingLastPathComponent()
        let baseName = fileURL.lastPathComponent
        let stamp = Int(Date().timeIntervalSince1970 * 1000)
        let backupURL = dir.appendingPathComponent("\(baseName).heav3ns-\(stamp).bak")
        try? fm.copyItem(at: fileURL, to: backupURL)

        let prefix = "\(baseName).heav3ns-"
        if let siblings = try? fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: [.contentModificationDateKey]) {
            let backups = siblings
                .filter { $0.lastPathComponent.hasPrefix(prefix) && $0.pathExtension == "bak" }
                .sorted { $0.lastPathComponent > $1.lastPathComponent }
            if backups.count > maxBackupFiles {
                for stale in backups.dropFirst(maxBackupFiles) {
                    try? fm.removeItem(at: stale)
                }
            }
        }
    }

    private static func prettyJSON(_ object: [String: Any]) -> String {
        guard JSONSerialization.isValidJSONObject(object),
              let data = try? JSONSerialization.data(
                withJSONObject: object,
                options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
              ),
              let text = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return text
    }
}
