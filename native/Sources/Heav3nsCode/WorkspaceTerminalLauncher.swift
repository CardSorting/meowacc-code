// [LAYER: PLUMBING]
import AppKit
import Foundation

/// Stateless helper for macOS TCC protected-folder diagnostics (`~/Documents`, `~/Desktop`, `~/Downloads`),
/// Privacy & Security deep links, and launching the active workspace cleanly in a terminal app without
/// triggering raw Mach-O `open ./binary` handoff rejections.
enum WorkspaceTerminalLauncher {
    enum FolderAccessStatus: Equatable {
        case accessible
        case permissionDenied(folderName: String, message: String, privacyURL: URL)
    }

    static let filesAndFoldersPrivacyURL = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")!
    static let automationPrivacyURL = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation")!

    /// Returns the macOS TCC protected folder name (`Documents`, `Desktop`, or `Downloads`)
    /// if `url` resides inside one of those directories under `homeDirectory`.
    static func protectedFolderName(
        for url: URL,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String? {
        let normalizedTarget = url.resolvingSymlinksInPath().standardizedFileURL.path
        let normalizedHome = homeDirectory.resolvingSymlinksInPath().standardizedFileURL.path
        for folder in ["Documents", "Desktop", "Downloads"] {
            let root = normalizedHome.hasSuffix("/") ? "\(normalizedHome)\(folder)" : "\(normalizedHome)/\(folder)"
            if normalizedTarget == root || normalizedTarget.hasPrefix(root + "/") {
                return folder
            }
        }
        return nil
    }

    /// Returns true if an `Error` represents a macOS TCC / POSIX permission or AppleEvents authorization denial.
    static func isPermissionError(_ error: Error) -> Bool {
        let ns = error as NSError
        if ns.domain == NSCocoaErrorDomain && (ns.code == NSFileReadNoPermissionError || ns.code == NSFileWriteNoPermissionError) {
            return true
        }
        if ns.domain == NSPOSIXErrorDomain && (ns.code == Int(EPERM) || ns.code == Int(EACCES)) {
            return true
        }
        if ns.code == -1743 { // errAEEventNotPermitted
            return true
        }
        if let underlying = ns.userInfo[NSUnderlyingErrorKey] as? NSError, isPermissionError(underlying) {
            return true
        }
        let lower = error.localizedDescription.lowercased()
        return lower.contains("operation not permitted")
            || lower.contains("not allowed")
            || lower.contains("not authorized")
            || lower.contains("permission")
    }

    /// Selects the exact macOS System Settings privacy pane for a given failure (`Automation` vs `Files and Folders`).
    static func privacyURL(for error: Error) -> URL {
        let ns = error as NSError
        let lower = error.localizedDescription.lowercased()
        if ns.code == -1743 || lower.contains("apple event") || lower.contains("automation") {
            return automationPrivacyURL
        }
        if let underlying = ns.userInfo[NSUnderlyingErrorKey] as? NSError, underlying.code == -1743 {
            return automationPrivacyURL
        }
        return filesAndFoldersPrivacyURL
    }

    /// Probes whether the current process can list `folder` without hitting macOS TCC (`EPERM`/`EACCES`).
    static func checkFolderAccess(
        _ folder: URL,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser,
        listDirectory: (String) throws -> [String] = { try FileManager.default.contentsOfDirectory(atPath: $0) }
    ) -> FolderAccessStatus {
        let path = folder.resolvingSymlinksInPath().standardizedFileURL.path
        do {
            _ = try listDirectory(path)
            return .accessible
        } catch {
            guard isPermissionError(error) else { return .accessible }
            let protected = protectedFolderName(for: folder, homeDirectory: homeDirectory) ?? "workspace"
            let message = "macOS denied access to your \(protected) folder. Enable MEOWACC (and Terminal, if opening an external shell) under System Settings → Privacy & Security → Files and Folders."
            return .permissionDenied(folderName: protected, message: message, privacyURL: filesAndFoldersPrivacyURL)
        }
    }

    /// Resolves the terminal application bundle: honors `HEAV3NS_TERMINAL` override if it points to an
    /// existing `.app` bundle (or valid bundle identifier), then `com.apple.Terminal`, then the standard path.
    static func resolveTerminalApplication(
        overrideURL: URL? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        bundleResolver: (String) -> URL? = { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) },
        exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> URL {
        if let overrideURL { return overrideURL }
        if let custom = environment["HEAV3NS_TERMINAL"]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !custom.isEmpty {
            if custom.hasPrefix("/"), custom.lowercased().hasSuffix(".app"), exists(custom) {
                return URL(fileURLWithPath: custom)
            }
            if let resolvedByBundle = bundleResolver(custom),
               resolvedByBundle.path.lowercased().hasSuffix(".app"),
               exists(resolvedByBundle.path) {
                return resolvedByBundle
            }
        }
        if let appleTerminal = bundleResolver("com.apple.Terminal"), exists(appleTerminal.path) {
            return appleTerminal
        }
        return URL(fileURLWithPath: "/System/Applications/Utilities/Terminal.app")
    }

    /// Resolves the directory to open in Terminal for a file or folder entry.
    static func targetDirectory(for url: URL, isDirectory: Bool) -> URL {
        let canonical = url.resolvingSymlinksInPath().standardizedFileURL
        return isDirectory ? canonical : canonical.deletingLastPathComponent()
    }

    /// Opens `folder` directly as a directory in Terminal (never via raw Mach-O `open ./binary` handoffs).
    static func openInTerminal(
        folder: URL,
        terminalAppURL: URL? = nil,
        openWithApp: (URL, URL, @escaping (Error?) -> Void) -> Void = { target, appURL, done in
            let config = NSWorkspace.OpenConfiguration()
            config.activates = true
            NSWorkspace.shared.open([target], withApplicationAt: appURL, configuration: config) { _, error in
                done(error)
            }
        },
        completion: @escaping (Result<Void, Error>) -> Void
    ) {
        let canonical = folder.resolvingSymlinksInPath().standardizedFileURL
        guard canonical.isFileURL else {
            completion(.failure(BridgeError.message("Workspace path is not a local folder.")))
            return
        }
        let resolvedTerminal = resolveTerminalApplication(overrideURL: terminalAppURL)
        openWithApp(canonical, resolvedTerminal) { error in
            if let error {
                completion(.failure(error))
            } else {
                completion(.success(()))
            }
        }
    }

    /// Formats a clear remediation message when Terminal fails to open a protected folder.
    static func terminalFailureMessage(
        for folder: URL,
        error: Error,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String {
        if let protected = protectedFolderName(for: folder, homeDirectory: homeDirectory) {
            return "Could not open Terminal in \(protected): \(error.localizedDescription) Check System Settings → Privacy & Security → Files and Folders (and Automation) for MEOWACC and Terminal."
        }
        return "Could not open Terminal: \(error.localizedDescription)"
    }

    @discardableResult
    static func openPrivacySettings(
        url: URL = filesAndFoldersPrivacyURL,
        opener: (URL) -> Bool = { NSWorkspace.shared.open($0) }
    ) -> Bool {
        opener(url)
    }

    @discardableResult
    static func openFilesAndFoldersPrivacySettings(
        opener: (URL) -> Bool = { NSWorkspace.shared.open($0) }
    ) -> Bool {
        openPrivacySettings(url: filesAndFoldersPrivacyURL, opener: opener)
    }
}
