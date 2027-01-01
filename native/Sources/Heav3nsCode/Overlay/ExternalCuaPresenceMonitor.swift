// [LAYER: INFRASTRUCTURE]
import Darwin
import Foundation

/// Single live action breadcrumb emitted by a Rust `heav3ns-micro` MCP/CLI/Studio CUA worker.
struct ExternalCuaPresenceStep: Codable, Equatable {
    let seq: UInt64
    let kind: String
    let title: String
    let detail: String
    let targetApp: String
    let atMs: UInt64
}

/// One recent simulated cursor waypoint rendered as a numbered ghost breadcrumb trail.
struct ExternalCuaCursorWaypoint: Codable, Equatable {
    let seq: UInt64
    let point: [Double]
    let kind: String
    let label: String
    let atMs: UInt64

    var cgPoint: CGPoint? {
        guard point.count >= 2 else { return nil }
        return CGPoint(x: point[0], y: point[1])
    }
}

/// Active keyboard focus ring descriptor (distinct from pointer coordinates).
struct ExternalCuaActiveFocusRing: Codable, Equatable {
    let elementId: String
    let role: String
    let label: String
    let bounds: [Double]?
    let inTrap: Bool

    var cgBounds: CGRect? {
        guard let b = bounds, b.count >= 4, b[2] >= 2, b[3] >= 2 else { return nil }
        return CGRect(x: b[0], y: b[1], width: b[2], height: b[3])
    }
}

/// Active Focus-Trap containment state emitted by Rust CUA observers & security guards.
struct ExternalCuaFocusTrapState: Codable, Equatable {
    let active: Bool
    let kind: String
    let label: String
    let containerBounds: [Double]?
    let trappedElementCount: Int
    let escapeHint: String
    let blockedAttempts: Int
    let focusEscaped: Bool

    var cgContainerBounds: CGRect? {
        guard let b = containerBounds, b.count >= 4, b[2] >= 16, b[3] >= 16 else { return nil }
        return CGRect(x: b[0], y: b[1], width: b[2], height: b[3])
    }

    var displayKindTitle: String {
        switch kind {
        case "aria_modal": return "ARIA MODAL"
        case "modal_dialog": return "MODAL TRAP"
        case "native_sheet": return "SHEET TRAP"
        case "dropdown_popover": return "POPOVER"
        case "inert_backdrop": return "INERT BACKDROP"
        case "privacy_shield": return "PRIVACY SHIELD"
        case "hs27_overlay_guard": return "HS-27 GUARD"
        case "human_override": return "HUMAN CONTROL"
        case "ambiguous_quarantine": return "AMBIGUOUS HOLD"
        case "plan_readonly_fence": return "PLAN READ-ONLY"
        default: return "FOCUS TRAP"
        }
    }
}

/// Cross-process live agent presence snapshot read from `~/.heav3ns/live_presence/presence.json`.
struct ExternalCuaPresenceSnapshot: Codable, Equatable {
    let version: Int
    let seq: UInt64
    let pid: Int32
    let source: String
    let active: Bool
    let agentId: String
    let agentName: String
    let phase: String
    let targetApp: String
    let targetWindow: String
    let targetWindowBounds: [Double]?
    let actionKind: String
    let actionTitle: String
    let actionDetail: String
    let cursorPoint: [Double]?
    let cursorFromPoint: [Double]?
    let cursorMode: String
    let cursorWaypoints: [ExternalCuaCursorWaypoint]
    let targetBounds: [Double]?
    let activeFocus: ExternalCuaActiveFocusRing?
    let focusTrap: ExternalCuaFocusTrapState?
    let sessionContextBadge: String
    let stepIndex: UInt64
    let startedAtMs: UInt64
    let updatedAtMs: UInt64
    let lastSyntheticActionMs: UInt64
    let recentSteps: [ExternalCuaPresenceStep]

    init(
        version: Int,
        seq: UInt64,
        pid: Int32,
        source: String,
        active: Bool,
        agentId: String,
        agentName: String,
        phase: String,
        targetApp: String,
        targetWindow: String,
        targetWindowBounds: [Double]?,
        actionKind: String,
        actionTitle: String,
        actionDetail: String,
        cursorPoint: [Double]?,
        cursorFromPoint: [Double]? = nil,
        cursorMode: String = "",
        cursorWaypoints: [ExternalCuaCursorWaypoint] = [],
        targetBounds: [Double]?,
        activeFocus: ExternalCuaActiveFocusRing? = nil,
        focusTrap: ExternalCuaFocusTrapState? = nil,
        sessionContextBadge: String = "",
        stepIndex: UInt64,
        startedAtMs: UInt64,
        updatedAtMs: UInt64,
        lastSyntheticActionMs: UInt64,
        recentSteps: [ExternalCuaPresenceStep]
    ) {
        self.version = version
        self.seq = seq
        self.pid = pid
        self.source = source
        self.active = active
        self.agentId = agentId
        self.agentName = agentName
        self.phase = phase
        self.targetApp = targetApp
        self.targetWindow = targetWindow
        self.targetWindowBounds = targetWindowBounds
        self.actionKind = actionKind
        self.actionTitle = actionTitle
        self.actionDetail = actionDetail
        self.cursorPoint = cursorPoint
        self.cursorFromPoint = cursorFromPoint
        self.cursorMode = cursorMode
        self.cursorWaypoints = cursorWaypoints
        self.targetBounds = targetBounds
        self.activeFocus = activeFocus
        self.focusTrap = focusTrap
        self.sessionContextBadge = sessionContextBadge
        self.stepIndex = stepIndex
        self.startedAtMs = startedAtMs
        self.updatedAtMs = updatedAtMs
        self.lastSyntheticActionMs = lastSyntheticActionMs
        self.recentSteps = recentSteps
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        version = try c.decodeIfPresent(Int.self, forKey: .version) ?? 1
        seq = try c.decodeIfPresent(UInt64.self, forKey: .seq) ?? 0
        pid = try c.decodeIfPresent(Int32.self, forKey: .pid) ?? 0
        source = try c.decodeIfPresent(String.self, forKey: .source) ?? "mcp"
        active = try c.decodeIfPresent(Bool.self, forKey: .active) ?? false
        agentId = try c.decodeIfPresent(String.self, forKey: .agentId) ?? "desktop-automator"
        agentName = try c.decodeIfPresent(String.self, forKey: .agentName) ?? "Desktop Automator"
        phase = try c.decodeIfPresent(String.self, forKey: .phase) ?? "acting"
        targetApp = try c.decodeIfPresent(String.self, forKey: .targetApp) ?? ""
        targetWindow = try c.decodeIfPresent(String.self, forKey: .targetWindow) ?? ""
        targetWindowBounds = try c.decodeIfPresent([Double].self, forKey: .targetWindowBounds)
        actionKind = try c.decodeIfPresent(String.self, forKey: .actionKind) ?? ""
        actionTitle = try c.decodeIfPresent(String.self, forKey: .actionTitle) ?? ""
        actionDetail = try c.decodeIfPresent(String.self, forKey: .actionDetail) ?? ""
        cursorPoint = try c.decodeIfPresent([Double].self, forKey: .cursorPoint)
        cursorFromPoint = try c.decodeIfPresent([Double].self, forKey: .cursorFromPoint)
        cursorMode = try c.decodeIfPresent(String.self, forKey: .cursorMode) ?? ""
        cursorWaypoints = try c.decodeIfPresent([ExternalCuaCursorWaypoint].self, forKey: .cursorWaypoints) ?? []
        targetBounds = try c.decodeIfPresent([Double].self, forKey: .targetBounds)
        activeFocus = try c.decodeIfPresent(ExternalCuaActiveFocusRing.self, forKey: .activeFocus)
        focusTrap = try c.decodeIfPresent(ExternalCuaFocusTrapState.self, forKey: .focusTrap)
        sessionContextBadge = try c.decodeIfPresent(String.self, forKey: .sessionContextBadge) ?? ""
        stepIndex = try c.decodeIfPresent(UInt64.self, forKey: .stepIndex) ?? 0
        startedAtMs = try c.decodeIfPresent(UInt64.self, forKey: .startedAtMs) ?? 0
        updatedAtMs = try c.decodeIfPresent(UInt64.self, forKey: .updatedAtMs) ?? 0
        lastSyntheticActionMs = try c.decodeIfPresent(UInt64.self, forKey: .lastSyntheticActionMs) ?? 0
        recentSteps = try c.decodeIfPresent([ExternalCuaPresenceStep].self, forKey: .recentSteps) ?? []
    }

    var cgWindowBounds: CGRect? {
        guard let b = targetWindowBounds, b.count >= 4, b[2] >= 32, b[3] >= 32 else { return nil }
        return CGRect(x: b[0], y: b[1], width: b[2], height: b[3])
    }

    var cgTargetBounds: CGRect? {
        guard let b = targetBounds, b.count >= 4, b[2] >= 4, b[3] >= 4 else { return nil }
        return CGRect(x: b[0], y: b[1], width: b[2], height: b[3])
    }

    var cgCursorPoint: CGPoint? {
        guard let p = cursorPoint, p.count >= 2 else { return nil }
        return CGPoint(x: p[0], y: p[1])
    }

    var cgCursorFromPoint: CGPoint? {
        guard let p = cursorFromPoint, p.count >= 2 else { return nil }
        return CGPoint(x: p[0], y: p[1])
    }
}

private struct ExternalHumanOverridePayload: Codable {
    let active: Bool
    let reason: String
    let updatedAtMs: UInt64
    let overlayPid: Int32
}

private struct ExternalOverlayBoundsPayload: Codable {
    let bounds: [Double]?
    let updatedAtMs: UInt64
    let overlayPid: Int32
}

/// Live missing-form-field prompt emitted when an agent encounters a form field absent from
/// both Keychain Vault and Form Knowledge Pool.
struct ExternalMissingFieldPrompt: Codable, Equatable {
    let version: Int
    let requestId: String
    let pid: Int32
    let domain: String
    let targetApp: String
    let canonicalKey: String
    let label: String
    let sensitivity: String // secret_vault | pii_vault | knowledge_pool
    let storageNote: String
    let question: String
    let required: Bool
    let scope: String
    let createdAtMs: UInt64
    let expiresAtMs: UInt64?

    init(
        version: Int,
        requestId: String,
        pid: Int32,
        domain: String,
        targetApp: String,
        canonicalKey: String,
        label: String,
        sensitivity: String,
        storageNote: String,
        question: String,
        required: Bool,
        scope: String,
        createdAtMs: UInt64,
        expiresAtMs: UInt64? = nil
    ) {
        self.version = version
        self.requestId = requestId
        self.pid = pid
        self.domain = domain
        self.targetApp = targetApp
        self.canonicalKey = canonicalKey
        self.label = label
        self.sensitivity = sensitivity
        self.storageNote = storageNote
        self.question = question
        self.required = required
        self.scope = scope
        self.createdAtMs = createdAtMs
        self.expiresAtMs = expiresAtMs
    }

    var isMaskedSecret: Bool { sensitivity == "secret_vault" }

    func remainingSeconds(nowMs: UInt64 = ExternalCuaPresenceMonitor.currentEpochMs()) -> Int? {
        guard let exp = expiresAtMs, exp > 0 else { return nil }
        if nowMs >= exp { return 0 }
        return Int((exp - nowMs + 999) / 1000)
    }
}

private struct ExternalMissingFieldActivityPayload: Codable {
    let requestId: String
    let userTyping: Bool
    let extendMs: UInt64
    let updatedAtMs: UInt64
}

private struct ExternalMissingFieldReplyPayload: Codable {
    let requestId: String
    let provided: Bool
    let skipped: Bool
    let value: String
    let scope: String
    let repliedAtMs: UInt64
}

/// Zero-CPU, crash-safe cross-process monitor watching `~/.heav3ns/live_presence/` so `MEOWACC`
/// instantly renders the Focus Screen Aura, Live Multiplayer Agent Cursor, and Reassurance Pill
/// whenever an external `heav3ns-micro mcp` or CLI agent operates the Mac, and propagates Human
/// Override + `HS-27` overlay bounds back to Rust atomically.
final class ExternalCuaPresenceMonitor {
    static let activeStalenessMs: UInt64 = 25_000
    static let completedHoldMs: UInt64 = 3_500

    private struct FileStatStamp: Equatable {
        let ino: UInt64
        let mtimeSec: Int
        let mtimeNsec: Int
        let size: Int64
    }

    let presenceDirectory: URL
    let presenceFileURL: URL
    let overrideFileURL: URL
    let boundsFileURL: URL
    let fieldPromptFileURL: URL
    let fieldReplyFileURL: URL
    let fieldActivityFileURL: URL

    var onPresenceChanged: ((ExternalCuaPresenceSnapshot?) -> Void)?
    var onMissingFieldPromptChanged: ((ExternalMissingFieldPrompt?) -> Void)?

    private var dirFD: Int32 = -1
    private var dirSource: DispatchSourceFileSystemObject?
    private var sweepTimer: Timer?
    private let ioQueue = DispatchQueue(label: "io.heav3ns.over.presence.monitor", qos: .userInteractive)
    private let jsonDecoder = JSONDecoder()
    private let jsonEncoder = JSONEncoder()
    private var lastPresenceStat: FileStatStamp?
    private var lastPromptStat: FileStatStamp?
    private var lastEmitted: ExternalCuaPresenceSnapshot?
    private var lastEmittedFieldPrompt: ExternalMissingFieldPrompt?
    private var isStarted = false

    init(presenceDirectory: URL? = nil) {
        let resolvedDir: URL
        if let dir = presenceDirectory {
            resolvedDir = dir
        } else if let explicit = ProcessInfo.processInfo.environment["HEAV3NS_LIVE_PRESENCE_DIR"],
                  !explicit.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            resolvedDir = URL(fileURLWithPath: explicit, isDirectory: true)
        } else {
            resolvedDir = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent(".heav3ns", isDirectory: true)
                .appendingPathComponent("live_presence", isDirectory: true)
        }
        self.presenceDirectory = resolvedDir
        self.presenceFileURL = resolvedDir.appendingPathComponent("presence.json")
        self.overrideFileURL = resolvedDir.appendingPathComponent("human_override.json")
        self.boundsFileURL = resolvedDir.appendingPathComponent("overlay_bounds.json")
        self.fieldPromptFileURL = resolvedDir.appendingPathComponent("field_prompt.json")
        self.fieldReplyFileURL = resolvedDir.appendingPathComponent("field_reply.json")
        self.fieldActivityFileURL = resolvedDir.appendingPathComponent("field_activity.json")
    }

    deinit { dispose() }

    private static func fileStatStamp(_ url: URL) -> FileStatStamp? {
        var st = stat()
        guard stat(url.path, &st) == 0 else { return nil }
        return FileStatStamp(
            ino: st.st_ino,
            mtimeSec: st.st_mtimespec.tv_sec,
            mtimeNsec: st.st_mtimespec.tv_nsec,
            size: st.st_size
        )
    }

    func start() {
        guard !isStarted else { return }
        isStarted = true
        ensurePrivateDirectory()
        // Publish live overlay PID immediately so Rust knows MEOWACC can surface interactive prompts
        // even if the floating pill is currently tucked away.
        if !FileManager.default.fileExists(atPath: boundsFileURL.path) {
            writeOverlayBounds(nil)
        }
        installDirectoryWatcher()
        reloadNow()
        DispatchQueue.main.async { [weak self] in
            guard let self, self.isStarted else { return }
            self.sweepTimer?.invalidate()
            self.sweepTimer = Timer.scheduledTimer(withTimeInterval: 0.35, repeats: true) { [weak self] _ in
                self?.reloadNow()
            }
        }
    }

    func stop() {
        isStarted = false
        sweepTimer?.invalidate()
        sweepTimer = nil
        if let src = dirSource {
            src.cancel()
            dirSource = nil
        } else if dirFD >= 0 {
            close(dirFD)
            dirFD = -1
        }
    }

    func dispose() {
        stop()
        writeOverlayBounds(nil)
        onPresenceChanged = nil
        onMissingFieldPromptChanged = nil
    }

    /// Reads and validates a pending missing-form-field prompt (PID alive + deadline/freshness check).
    func readValidatedFieldPrompt(nowMs: UInt64 = ExternalCuaPresenceMonitor.currentEpochMs(), checkPidAlive: Bool = true) -> ExternalMissingFieldPrompt? {
        guard let data = try? Data(contentsOf: fieldPromptFileURL),
              let prompt = try? jsonDecoder.decode(ExternalMissingFieldPrompt.self, from: data) else {
            return nil
        }
        return Self.validateFieldPrompt(prompt, nowMs: nowMs, checkPidAlive: checkPidAlive)
    }

    private static func validateFieldPrompt(
        _ prompt: ExternalMissingFieldPrompt,
        nowMs: UInt64,
        checkPidAlive: Bool
    ) -> ExternalMissingFieldPrompt? {
        if let exp = prompt.expiresAtMs, exp > 0 {
            if nowMs > exp + 6_000 { return nil }
        } else {
            let ageMs = nowMs >= prompt.createdAtMs ? (nowMs - prompt.createdAtMs) : 0
            if ageMs > 300_000 { return nil }
        }
        if checkPidAlive && prompt.pid > 0 && !Self.isProcessAlive(prompt.pid) { return nil }
        return prompt
    }

    /// Signals to Rust that the user is actively typing or clicked `+2m` so the agent pauses longer.
    func writeMissingFieldActivity(requestId: String, userTyping: Bool, extendMs: UInt64 = 0) {
        ensurePrivateDirectory()
        let payload = ExternalMissingFieldActivityPayload(
            requestId: requestId,
            userTyping: userTyping,
            extendMs: extendMs,
            updatedAtMs: Self.currentEpochMs()
        )
        writeAtomicPrivateJSON(payload, to: fieldActivityFileURL)
    }

    /// Atomically writes the user's answer (0o600) so Rust immediately vaults/stores it and shreds this file.
    func writeMissingFieldReply(requestId: String, provided: Bool, skipped: Bool, value: String, scope: String) {
        ensurePrivateDirectory()
        let payload = ExternalMissingFieldReplyPayload(
            requestId: requestId,
            provided: provided,
            skipped: skipped,
            value: value,
            scope: scope,
            repliedAtMs: Self.currentEpochMs()
        )
        writeAtomicPrivateJSON(payload, to: fieldReplyFileURL)
    }

    /// Reads, validates liveness (PID alive + freshness TTL), and returns the current external presence.
    func readValidatedPresence(nowMs: UInt64 = ExternalCuaPresenceMonitor.currentEpochMs(), checkPidAlive: Bool = true) -> ExternalCuaPresenceSnapshot? {
        guard let data = try? Data(contentsOf: presenceFileURL),
              let snap = try? jsonDecoder.decode(ExternalCuaPresenceSnapshot.self, from: data) else {
            return nil
        }
        return Self.validatePresence(snap, nowMs: nowMs, checkPidAlive: checkPidAlive)
    }

    private static func validatePresence(
        _ snap: ExternalCuaPresenceSnapshot,
        nowMs: UInt64,
        checkPidAlive: Bool
    ) -> ExternalCuaPresenceSnapshot? {
        let ageMs = nowMs >= snap.updatedAtMs ? (nowMs - snap.updatedAtMs) : 0
        if snap.active {
            if ageMs > Self.activeStalenessMs { return nil }
            if checkPidAlive && snap.pid > 0 && !Self.isProcessAlive(snap.pid) { return nil }
            return snap
        } else {
            // Brief completion hold so the user sees "Finished · You have control" before clean fade-out
            if ageMs > Self.completedHoldMs { return nil }
            return snap
        }
    }

    func reloadNow() {
        ioQueue.async { [weak self] in
            guard let self else { return }
            let nowMs = Self.currentEpochMs()

            // REAP stat() fast-path: idle 350ms sweeps perform 0 file opens and 0 JSON decodes
            // when presence.json has not changed on disk (inode + mtime + size identical).
            let pStat = Self.fileStatStamp(self.presenceFileURL)
            let next: ExternalCuaPresenceSnapshot?
            if pStat == nil {
                self.lastPresenceStat = nil
                next = nil
            } else if pStat == self.lastPresenceStat, let cached = self.lastEmitted {
                next = Self.validatePresence(cached, nowMs: nowMs, checkPidAlive: true)
            } else if pStat == self.lastPresenceStat {
                // File unchanged since it already expired/failed validation
                next = nil
            } else {
                self.lastPresenceStat = pStat
                next = self.readValidatedPresence(nowMs: nowMs)
            }
            if next != self.lastEmitted {
                self.lastEmitted = next
                DispatchQueue.main.async { [weak self] in
                    self?.onPresenceChanged?(next)
                }
            }

            let fStat = Self.fileStatStamp(self.fieldPromptFileURL)
            let nextPrompt: ExternalMissingFieldPrompt?
            if fStat == nil {
                self.lastPromptStat = nil
                nextPrompt = nil
            } else if fStat == self.lastPromptStat, let cachedPrompt = self.lastEmittedFieldPrompt {
                nextPrompt = Self.validateFieldPrompt(cachedPrompt, nowMs: nowMs, checkPidAlive: true)
            } else if fStat == self.lastPromptStat {
                nextPrompt = nil
            } else {
                self.lastPromptStat = fStat
                nextPrompt = self.readValidatedFieldPrompt(nowMs: nowMs)
            }
            if nextPrompt != self.lastEmittedFieldPrompt {
                self.lastEmittedFieldPrompt = nextPrompt
                DispatchQueue.main.async { [weak self] in
                    self?.onMissingFieldPromptChanged?(nextPrompt)
                }
            }
        }
    }

    /// Atomically publishes or clears Human Override so external MCP/CLI CUA bots yield immediately.
    func writeHumanOverride(active: Bool, reason: String?) {
        ensurePrivateDirectory()
        let payload = ExternalHumanOverridePayload(
            active: active,
            reason: reason ?? "",
            updatedAtMs: Self.currentEpochMs(),
            overlayPid: getpid()
        )
        writeAtomicPrivateJSON(payload, to: overrideFileURL)
    }

    /// Atomically publishes the floating Overlay HUD CG rect for cross-process `HS-27` self-click protection.
    func writeOverlayBounds(_ cgRect: CGRect?) {
        ensurePrivateDirectory()
        let arr: [Double]? = cgRect.map {
            [Double($0.origin.x), Double($0.origin.y), Double($0.size.width), Double($0.size.height)]
        }
        let payload = ExternalOverlayBoundsPayload(
            bounds: arr,
            updatedAtMs: Self.currentEpochMs(),
            overlayPid: getpid()
        )
        writeAtomicPrivateJSON(payload, to: boundsFileURL)
    }

    private func installDirectoryWatcher() {
        let fd = open(presenceDirectory.path, O_EVTONLY)
        guard fd >= 0 else { return }
        dirFD = fd
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd,
            eventMask: [.write, .rename, .extend, .attrib],
            queue: ioQueue
        )
        source.setEventHandler { [weak self] in
            self?.reloadNow()
        }
        source.setCancelHandler { [weak self] in
            if let fd = self?.dirFD, fd >= 0 {
                close(fd)
                self?.dirFD = -1
            }
        }
        dirSource = source
        source.resume()
    }

    private func ensurePrivateDirectory() {
        let fm = FileManager.default
        if !fm.fileExists(atPath: presenceDirectory.path) {
            try? fm.createDirectory(
                at: presenceDirectory,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
        }
    }

    private func writeAtomicPrivateJSON<T: Encodable>(_ value: T, to dest: URL) {
        guard let data = try? jsonEncoder.encode(value) else { return }
        let tmp = dest.appendingPathExtension("tmp.\(getpid()).\(UInt64.random(in: 1...999999))")
        do {
            try data.write(to: tmp, options: [])
            chmod(tmp.path, 0o600)
            _ = rename(tmp.path, dest.path)
        } catch {
            try? FileManager.default.removeItem(at: tmp)
        }
    }

    static func currentEpochMs() -> UInt64 {
        UInt64(max(0, Date().timeIntervalSince1970 * 1000.0))
    }

    static func isProcessAlive(_ pid: Int32) -> Bool {
        guard pid > 0 else { return true }
        let rc = kill(pid, 0)
        if rc == 0 { return true }
        return errno == EPERM
    }
}
