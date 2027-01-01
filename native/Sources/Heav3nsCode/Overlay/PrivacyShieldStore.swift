// [LAYER: INFRASTRUCTURE]
import Foundation

/// Zero-Trust OS-Level Privacy Shield governing which macOS applications are hardware-excluded
/// from `ScreenCaptureKit` (`SCContentFilter` / `SCScreenshotManager`) pixel buffers AND skipped
/// by `MacOSAccessibilityObserver` before a single pixel or AX string ever enters agent memory.
///
/// Surpasses policy-only privacy promises by excluding sensitive vaults and private apps directly
/// inside the macOS WindowServer compositor.
final class PrivacyShieldStore: @unchecked Sendable {
    static let defaultShieldedApps: [String] = [
        "1Password",
        "Passwords",
        "Keychain Access",
        "Bitwarden",
        "Proton Pass",
        "Keeper",
        "Dashlane",
        "Signal"
    ]

    private let lock = NSLock()
    private var enabled: Bool = true
    private var shieldedNames: [String]
    /// Pre-lowercased parallel list updated only on mutation (eliminates 8x `lowercased()` per app check).
    private var shieldedLowered: [String]

    init(initialApps: [String] = PrivacyShieldStore.defaultShieldedApps) {
        self.shieldedNames = initialApps
        self.shieldedLowered = initialApps
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
            .filter { !$0.isEmpty }
    }

    var isEnabled: Bool {
        lock.lock()
        defer { lock.unlock() }
        return enabled
    }

    func setEnabled(_ value: Bool) {
        lock.lock()
        enabled = value
        lock.unlock()
    }

    func shieldedApps() -> [String] {
        lock.lock()
        defer { lock.unlock() }
        return shieldedNames
    }

    func addShieldedApp(_ name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let lowered = trimmed.lowercased()
        lock.lock()
        defer { lock.unlock() }
        if !shieldedLowered.contains(lowered) {
            shieldedNames.append(trimmed)
            shieldedLowered.append(lowered)
        }
    }

    func removeShieldedApp(_ name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let lowered = trimmed.lowercased()
        lock.lock()
        defer { lock.unlock() }
        shieldedNames.removeAll { $0.caseInsensitiveCompare(trimmed) == .orderedSame }
        shieldedLowered.removeAll { $0 == lowered }
    }

    /// Returns `true` when an application's name or bundle identifier matches the active Privacy Shield.
    func shouldExclude(appName: String, bundleIdentifier: String = "") -> Bool {
        lock.lock()
        let active = enabled
        let needles = shieldedLowered
        lock.unlock()
        guard active, !needles.isEmpty else { return false }
        let lowerName = appName.lowercased()
        let lowerBundle = bundleIdentifier.isEmpty ? "" : bundleIdentifier.lowercased()
        for needle in needles {
            if lowerName.contains(needle) || (!lowerBundle.isEmpty && lowerBundle.contains(needle)) {
                return true
            }
        }
        return false
    }
}
