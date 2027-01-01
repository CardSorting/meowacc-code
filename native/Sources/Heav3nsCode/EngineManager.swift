// [LAYER: PLUMBING]
import Foundation

/// High-performance launcher and runtime resolver for HEAV3NS-MICRO and legacy Node fallbacks.
/// Automatically detects and prioritizes the hyper-compressed Rust native agent binary.
final class EngineManager {
    static let shared = EngineManager()

    var bundledCLIURL: URL {
        let bundle = Bundle.main.resourceURL ?? Bundle.main.bundleURL
        let nativeMicro = bundle.appendingPathComponent("runtime/heav3ns-micro")
        if FileManager.default.isExecutableFile(atPath: nativeMicro.path) {
            return nativeMicro
        }
        return bundle.appendingPathComponent("runtime/dist/index.js")
    }

    var bundledNodeURL: URL {
        (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appendingPathComponent("runtime/node")
    }

    private func microArguments(environment: [String: String]) -> [String] {
        var args = ["--stdio"]
        if let profile = environment["HEAV3NS_RESOURCE_PROFILE"]?.trimmingCharacters(in: .whitespacesAndNewlines), !profile.isEmpty {
            args.append(contentsOf: ["--resource-profile", profile])
        }
        return args
    }

    /// Resolves the executable to launch. Prioritizes HEAV3NS_MICRO, then HEAV3NS_CLI,
    /// then workspace target/release/heav3ns-micro (and release-edge fallback), then bundled binary.
    func resolveExecutable(override: URL? = nil, environment: [String: String] = ProcessInfo.processInfo.environment) -> (url: URL, isDirectBinary: Bool, arguments: [String]) {
        let stdioArgs = microArguments(environment: environment)
        if let override {
            let isBinary = !override.path.hasSuffix(".js")
            return (override, isBinary, isBinary ? stdioArgs : ["--desktop-worker"])
        }
        if let microPath = environment["HEAV3NS_MICRO"], !microPath.isEmpty {
            let url = URL(fileURLWithPath: microPath)
            if FileManager.default.isExecutableFile(atPath: url.path) {
                return (url, true, stdioArgs)
            }
        }
        let bundled = bundledCLIURL
        let isInstalledApp = Bundle.main.bundleURL.path.hasPrefix("/Applications/")
        if isInstalledApp && !bundled.path.hasSuffix(".js") && FileManager.default.isExecutableFile(atPath: bundled.path) {
            return (bundled, true, stdioArgs)
        }
        // Check relative target release/release-edge/debug build from cwd and ancestors of the app/executable bundle.
        var candidates = [
            FileManager.default.currentDirectoryPath + "/target/release/heav3ns-micro",
            FileManager.default.currentDirectoryPath + "/target/release-edge/heav3ns-micro",
            FileManager.default.currentDirectoryPath + "/target/debug/heav3ns-micro"
        ]
        var probeURL = Bundle.main.bundleURL.deletingLastPathComponent()
        for _ in 0..<6 {
            let rel = probeURL.appendingPathComponent("target/release/heav3ns-micro").path
            let edge = probeURL.appendingPathComponent("target/release-edge/heav3ns-micro").path
            let dbg = probeURL.appendingPathComponent("target/debug/heav3ns-micro").path
            if !candidates.contains(rel) { candidates.append(rel) }
            if !candidates.contains(edge) { candidates.append(edge) }
            if !candidates.contains(dbg) { candidates.append(dbg) }
            let parent = probeURL.deletingLastPathComponent()
            if parent.path == probeURL.path { break }
            probeURL = parent
        }
        candidates.append(FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".cargo/bin/heav3ns-micro").path)
        for candidate in candidates {
            if FileManager.default.isExecutableFile(atPath: candidate) {
                return (URL(fileURLWithPath: candidate), true, stdioArgs)
            }
        }
        if let cliPath = environment["HEAV3NS_CLI"], !cliPath.isEmpty {
            let url = URL(fileURLWithPath: cliPath)
            if !url.path.hasSuffix(".js") && FileManager.default.isExecutableFile(atPath: url.path) {
                return (url, true, stdioArgs)
            }
            let node = resolveNode(environment: environment)
            return (node, false, [url.path, "--desktop-worker"])
        }
        if !bundled.path.hasSuffix(".js") && FileManager.default.isExecutableFile(atPath: bundled.path) {
            return (bundled, true, stdioArgs)
        }
        let node = resolveNode(environment: environment)
        return (node, false, [bundled.path, "--desktop-worker"])
    }

    func resolveCLI(override: URL? = nil, environment: [String: String] = ProcessInfo.processInfo.environment) -> URL {
        if let override { return override }
        if let path = environment["HEAV3NS_CLI"], !path.isEmpty { return URL(fileURLWithPath: path) }
        return bundledCLIURL
    }

    func resolveNode(override: URL? = nil, environment: [String: String] = ProcessInfo.processInfo.environment) -> URL {
        if let override { return override }
        if let path = environment["HEAV3NS_NODE"], !path.isEmpty { return URL(fileURLWithPath: path) }
        return bundledNodeURL
    }

    /// Resolves a native executable `heav3ns-micro` binary capable of running `heav3ns-micro mcp`.
    /// Never returns a legacy `.js` Node fallback because MCP JSON-RPC 2.0 is served natively by Rust.
    func resolveNativeMcpBinary(
        override: URL? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> URL? {
        let fm = FileManager.default
        let isValidNative: (URL) -> Bool = { url in
            let path = url.standardizedFileURL.path
            return !path.isEmpty && !path.hasSuffix(".js") && fm.isExecutableFile(atPath: path)
        }
        if let override {
            return isValidNative(override) ? override.standardizedFileURL : nil
        }
        if let microPath = environment["HEAV3NS_MICRO"], !microPath.isEmpty {
            let url = URL(fileURLWithPath: microPath)
            if isValidNative(url) { return url.standardizedFileURL }
        }
        let bundled = bundledCLIURL
        let isInstalledApp = Bundle.main.bundleURL.path.hasPrefix("/Applications/")
        if isInstalledApp && isValidNative(bundled) {
            return bundled.standardizedFileURL
        }
        var candidates: [String] = [
            fm.currentDirectoryPath + "/target/release/heav3ns-micro",
            fm.currentDirectoryPath + "/target/debug/heav3ns-micro"
        ]
        var probeURL = Bundle.main.bundleURL.deletingLastPathComponent()
        for _ in 0..<6 {
            let rel = probeURL.appendingPathComponent("target/release/heav3ns-micro").path
            let dbg = probeURL.appendingPathComponent("target/debug/heav3ns-micro").path
            if !candidates.contains(rel) { candidates.append(rel) }
            if !candidates.contains(dbg) { candidates.append(dbg) }
            let parent = probeURL.deletingLastPathComponent()
            if parent.path == probeURL.path { break }
            probeURL = parent
        }
        let home = fm.homeDirectoryForCurrentUser
        candidates.append(contentsOf: [
            home.appendingPathComponent(".cargo/bin/heav3ns-micro").path,
            home.appendingPathComponent(".local/bin/heav3ns-micro").path,
            "/opt/homebrew/bin/heav3ns-micro",
            "/usr/local/bin/heav3ns-micro"
        ])
        for candidate in candidates {
            let url = URL(fileURLWithPath: candidate)
            if isValidNative(url) { return url.standardizedFileURL }
        }
        if let cliPath = environment["HEAV3NS_CLI"], !cliPath.isEmpty {
            let url = URL(fileURLWithPath: cliPath)
            if isValidNative(url) { return url.standardizedFileURL }
        }
        if isValidNative(bundled) {
            return bundled.standardizedFileURL
        }
        return nil
    }
}
