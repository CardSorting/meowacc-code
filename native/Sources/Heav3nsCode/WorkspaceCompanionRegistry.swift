// [LAYER: INFRASTRUCTURE]
import AppKit
import Foundation

extension Notification.Name {
    static let companionPreferencesDidChange = Notification.Name("meowacc.companionPreferencesDidChange")
    static let companionWorkstationsDidChange = Notification.Name("meowacc.companionWorkstationsDidChange")
}

/// Bounded, failure-tolerant asset loader for Meow/ACC companion portraits.
/// Never crashes or leaks memory; missing assets yield `nil` for programmatic fallback rendering.
final class CompanionAssetResolver {
    static let shared = CompanionAssetResolver()

    private let lock = NSLock()
    private var cache = [String: NSImage]()
    private let maxCachedImages = 24
    private let bundleOverride: Bundle?

    init(bundleOverride: Bundle? = nil) {
        self.bundleOverride = bundleOverride
    }

    func portrait(for profile: CompanionProfile, expression: CompanionExpression) -> NSImage? {
        if profile.id == .kuroha {
            switch expression {
            case .working, .verifying, .inspecting, .planning:
                if let img = loadImage(named: profile.codingAssetName ?? profile.portraitAssetName) { return img }
            case .signalingAttention, .sympathetic, .uncertain:
                if let img = loadImage(named: profile.guardianAssetName ?? profile.portraitAssetName) { return img }
            default:
                if let img = loadImage(named: profile.portraitAssetName) { return img }
            }
        }
        return loadImage(named: profile.portraitAssetName)
    }

    func loadImage(named relativeName: String) -> NSImage? {
        lock.lock()
        if let hit = cache[relativeName] {
            lock.unlock()
            return hit
        }
        lock.unlock()

        let loaded = resolveBundleImage(relativeName)
        if let loaded, loaded.isValid {
            lock.lock()
            if cache.count >= maxCachedImages, let firstKey = cache.keys.first {
                cache.removeValue(forKey: firstKey)
            }
            cache[relativeName] = loaded
            lock.unlock()
            return loaded
        }
        return nil
    }

    func clearCache() {
        lock.lock()
        cache.removeAll()
        lock.unlock()
    }

    private func resolveBundleImage(_ relativeName: String) -> NSImage? {
        let components = relativeName.split(separator: "/").map(String.init)
        guard let fileName = components.last, !fileName.isEmpty else { return nil }
        let subdirParts = ["Brand"] + components.dropLast()
        let subdirectory = subdirParts.joined(separator: "/")

        let bundle: Bundle?
        if let bundleOverride {
            bundle = bundleOverride
        } else if Bundle.main.bundleURL.pathExtension == "app" {
            bundle = Bundle.main.url(forResource: "HEAV3NS-CODE_Heav3nsCode", withExtension: "bundle")
                .flatMap { Bundle(url: $0) }
        } else {
            bundle = Bundle.module
        }

        guard let url = bundle?.url(forResource: fileName, withExtension: "png", subdirectory: subdirectory),
              let image = NSImage(contentsOf: url),
              image.isValid else {
            return nil
        }
        return image
    }

    func dispose() {
        clearCache()
    }
}

/// Versioned, atomic persistence store for companion customization and attention preferences.
/// Failure-contained: corrupt JSON or I/O errors fall back cleanly to defaults without impacting execution.
final class CompanionPreferencesStore {
    static let shared = CompanionPreferencesStore()

    private let lock = NSLock()
    private let storageURL: URL?
    private let persist: Bool
    private var _preferences: CompanionPreferences
    private(set) var lastPersistenceError: String?

    var preferences: CompanionPreferences {
        lock.lock()
        defer { lock.unlock() }
        return _preferences
    }

    init(storageURL: URL? = nil, persist: Bool = true) {
        self.persist = persist
        if let storageURL {
            self.storageURL = storageURL
        } else if persist {
            let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            self.storageURL = base?.appendingPathComponent("MEOWACC/companion-preferences.json")
        } else {
            self.storageURL = nil
        }
        self._preferences = CompanionPreferences()
        loadFromDisk()
    }

    private func loadFromDisk() {
        guard persist, let url = storageURL, FileManager.default.fileExists(atPath: url.path) else { return }
        do {
            let data = try Data(contentsOf: url)
            guard data.count <= 256 * 1024 else {
                lastPersistenceError = "Saved companion preferences exceeded size limit; using defaults."
                return
            }
            let decoded = try JSONDecoder().decode(CompanionPreferences.self, from: data).sanitized()
            lock.lock()
            _preferences = decoded
            lock.unlock()
            lastPersistenceError = nil
        } catch {
            lastPersistenceError = "Saved companion preferences could not be decoded; using defaults."
            lock.lock()
            _preferences = CompanionPreferences()
            lock.unlock()
        }
    }

    @discardableResult
    func update(_ mutate: (inout CompanionPreferences) -> Void) -> CompanionPreferences {
        lock.lock()
        var next = _preferences
        mutate(&next)
        next = next.sanitized()
        let changed = next != _preferences
        _preferences = next
        lock.unlock()

        if changed {
            saveToDisk(next)
            notifyChange(next)
        }
        return next
    }

    func resetToDefaults() {
        update { $0 = CompanionPreferences() }
    }

    private func saveToDisk(_ prefs: CompanionPreferences) {
        guard persist, let url = storageURL else { return }
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            let data = try encoder.encode(prefs)
            try data.write(to: url, options: .atomic)
            lastPersistenceError = nil
        } catch {
            lastPersistenceError = "Could not save companion preferences: \(error.localizedDescription)"
        }
    }

    private func notifyChange(_ prefs: CompanionPreferences) {
        let post = {
            NotificationCenter.default.post(
                name: .companionPreferencesDidChange,
                object: self,
                userInfo: ["preferences": prefs]
            )
        }
        if Thread.isMainThread { post() } else { DispatchQueue.main.async(execute: post) }
    }

    func dispose() {}
}

/// Isolated workstation record for a single open project/workspace.
struct WorkspaceCompanionEntry {
    let workspaceID: String
    let workspaceName: String
    let folderPath: String
    let snapshot: ExecutionTelemetrySnapshot
    let updatedAt: Date
    let onFocus: (() -> Void)?
    let onStop: (() -> Void)?
    let onReviewApproval: (() -> Void)?
}

/// Multi-agent workspace coordinator. Keeps execution histories strictly isolated per workspace
/// and caps visual workstation counts so large concurrent workloads stay clear and legible.
final class WorkspaceCompanionRegistry {
    static let shared = WorkspaceCompanionRegistry()

    private let lock = NSLock()
    private var entries = [String: WorkspaceCompanionEntry]()
    private var insertionOrder = [String]()
    private let maxTrackedWorkspaces = 32

    func registerOrUpdate(_ entry: WorkspaceCompanionEntry) {
        lock.lock()
        if entries[entry.workspaceID] == nil {
            insertionOrder.append(entry.workspaceID)
            while insertionOrder.count > maxTrackedWorkspaces {
                let oldest = insertionOrder.removeFirst()
                entries.removeValue(forKey: oldest)
            }
        }
        entries[entry.workspaceID] = entry
        lock.unlock()
        notifyChange()
    }

    func unregister(workspaceID: String) {
        lock.lock()
        let removed = entries.removeValue(forKey: workspaceID) != nil
        insertionOrder.removeAll { $0 == workspaceID }
        lock.unlock()
        if removed { notifyChange() }
    }

    var allEntries: [WorkspaceCompanionEntry] {
        lock.lock()
        defer { lock.unlock() }
        return insertionOrder.compactMap { entries[$0] }
    }

    func entry(for workspaceID: String) -> WorkspaceCompanionEntry? {
        lock.lock()
        defer { lock.unlock() }
        return entries[workspaceID]
    }

    /// Returns bounded visible workstations prioritizing tasks needing attention or actively running,
    /// along with the honest count of additional hidden workstations.
    func boundedWorkstations(limit: Int) -> (visible: [WorkspaceCompanionEntry], overflowCount: Int) {
        let cappedLimit = max(1, min(6, limit))
        let ordered = allEntries.sorted { lhs, rhs in
            let lScore = priorityScore(lhs.snapshot)
            let rScore = priorityScore(rhs.snapshot)
            if lScore != rScore { return lScore > rScore }
            return lhs.workspaceName.localizedCaseInsensitiveCompare(rhs.workspaceName) == .orderedAscending
        }
        let visible = Array(ordered.prefix(cappedLimit))
        let overflow = max(0, ordered.count - visible.count)
        return (visible, overflow)
    }

    var activeWorkCount: Int {
        allEntries.filter { $0.snapshot.lifecyclePhase.isLiveWork || $0.snapshot.lifecyclePhase == .queued }.count
    }

    var attentionNeededCount: Int {
        allEntries.filter { $0.snapshot.requiresUserAttention }.count
    }

    private func priorityScore(_ snapshot: ExecutionTelemetrySnapshot) -> Int {
        if snapshot.requiresUserAttention { return 4 }
        if snapshot.lifecyclePhase.isLiveWork { return 3 }
        if snapshot.lifecyclePhase == .queued { return 2 }
        if snapshot.lifecyclePhase == .completed { return 1 }
        return 0
    }

    private func notifyChange() {
        let post = {
            NotificationCenter.default.post(name: .companionWorkstationsDidChange, object: self)
        }
        if Thread.isMainThread { post() } else { DispatchQueue.main.async(execute: post) }
    }

    func dispose() {
        lock.lock()
        entries.removeAll()
        insertionOrder.removeAll()
        lock.unlock()
    }
}
