// [LAYER: INFRASTRUCTURE]
import Foundation

/// Persists `HEAV3NS-OVER` user preferences across restarts via `UserDefaults`
/// (with injectable suite support so unit tests run cleanly in isolation).
struct OverlayPersistedPreferences: Equatable {
    var anchorEdgeRaw: String
    var controlModeRaw: Int
    var speedTierRaw: String
    var visionDetail: String
    var ttsEnabled: Bool
    var reticleEnabled: Bool
    var autoHumanOverrideEnabled: Bool
    var sensitiveSurfaceGuardEnabled: Bool
    var privacyShieldEnabled: Bool
    var shieldedApps: [String]
    var deliveryModeRaw: String = CuaDeliveryMode.backgroundPreferred.rawValue
    var cursorMotionStyleRaw: String = CuaMotionStyle.signatureArc.rawValue
    var focusScreenModeRaw: String = OverlayFocusScreenMode.edgeGlow.rawValue
    var autoShowOnExternalPresence: Bool = true
}

final class OverlayPreferencesStore {
    private let defaults: UserDefaults
    private let prefix: String

    init(defaults: UserDefaults = .standard, prefix: String = "io.heav3ns.over.pref.") {
        self.defaults = defaults
        self.prefix = prefix
    }

    func load() -> OverlayPersistedPreferences {
        let apps = defaults.stringArray(forKey: key("shieldedApps")) ?? PrivacyShieldStore.defaultShieldedApps
        return OverlayPersistedPreferences(
            anchorEdgeRaw: defaults.string(forKey: key("anchorEdge")) ?? OverlayAnchorEdge.topCenter.rawValue,
            controlModeRaw: defaults.object(forKey: key("controlMode")) as? Int ?? OverlayControlMode.act.rawValue,
            speedTierRaw: defaults.string(forKey: key("speedTier")) ?? OverlaySpeedTierOption.balanced.rawValue,
            visionDetail: defaults.string(forKey: key("visionDetail")) ?? "original",
            ttsEnabled: defaults.object(forKey: key("ttsEnabled")) as? Bool ?? true,
            reticleEnabled: defaults.object(forKey: key("reticleEnabled")) as? Bool ?? true,
            autoHumanOverrideEnabled: defaults.object(forKey: key("autoHumanOverrideEnabled")) as? Bool ?? true,
            sensitiveSurfaceGuardEnabled: defaults.object(forKey: key("sensitiveGuard")) as? Bool ?? true,
            privacyShieldEnabled: defaults.object(forKey: key("privacyShieldEnabled")) as? Bool ?? true,
            shieldedApps: apps,
            deliveryModeRaw: defaults.string(forKey: key("deliveryMode")) ?? CuaDeliveryMode.backgroundPreferred.rawValue,
            cursorMotionStyleRaw: defaults.string(forKey: key("cursorMotionStyle")) ?? CuaMotionStyle.signatureArc.rawValue,
            focusScreenModeRaw: defaults.string(forKey: key("focusScreenMode")) ?? OverlayFocusScreenMode.edgeGlow.rawValue,
            autoShowOnExternalPresence: defaults.object(forKey: key("autoShowExternalPresence")) as? Bool ?? true
        )
    }

    func save(_ prefs: OverlayPersistedPreferences) {
        defaults.set(prefs.anchorEdgeRaw, forKey: key("anchorEdge"))
        defaults.set(prefs.controlModeRaw, forKey: key("controlMode"))
        defaults.set(prefs.speedTierRaw, forKey: key("speedTier"))
        defaults.set(prefs.visionDetail, forKey: key("visionDetail"))
        defaults.set(prefs.ttsEnabled, forKey: key("ttsEnabled"))
        defaults.set(prefs.reticleEnabled, forKey: key("reticleEnabled"))
        defaults.set(prefs.autoHumanOverrideEnabled, forKey: key("autoHumanOverrideEnabled"))
        defaults.set(prefs.sensitiveSurfaceGuardEnabled, forKey: key("sensitiveGuard"))
        defaults.set(prefs.privacyShieldEnabled, forKey: key("privacyShieldEnabled"))
        defaults.set(prefs.shieldedApps, forKey: key("shieldedApps"))
        defaults.set(prefs.deliveryModeRaw, forKey: key("deliveryMode"))
        defaults.set(prefs.cursorMotionStyleRaw, forKey: key("cursorMotionStyle"))
        defaults.set(prefs.focusScreenModeRaw, forKey: key("focusScreenMode"))
        defaults.set(prefs.autoShowOnExternalPresence, forKey: key("autoShowExternalPresence"))
    }

    private func key(_ suffix: String) -> String { "\(prefix)\(suffix)" }
}
