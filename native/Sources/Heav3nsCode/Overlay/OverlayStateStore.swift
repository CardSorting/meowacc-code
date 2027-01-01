// [LAYER: UI]
import AppKit
import Foundation

struct OverlayTranscriptEntry: Equatable, Identifiable {
    let id: String
    let isUser: Bool
    let text: String
    let detail: String?
    let timestamp: Date
}

struct OverlayPendingApproval: Equatable {
    let id: String
    let tool: String
    let reason: String
    let ruleKey: String
}

struct OverlayModelOption: Equatable {
    let provider: String
    let providerLabel: String
    let model: String
    let configured: Bool
    let category: String

    init(provider: String, providerLabel: String, model: String, configured: Bool = false, category: String = "gateway") {
        self.provider = provider
        self.providerLabel = providerLabel
        self.model = model
        self.configured = configured
        self.category = category
    }
}

enum OverlayProviderKeyVerifyState: Equatable {
    case idle
    case testing
    case verified
    case failed
}

struct OverlayProviderKeyStatus: Equatable {
    let provider: String
    let canonicalProvider: String
    let configured: Bool
    let saved: Bool
    let source: String // vault | env | oauth | none
    let envVar: String?
    let maskedKey: String?
    let warning: String?
    var verifyState: OverlayProviderKeyVerifyState = .idle
    var verifyDetail: String? = nil

    static func sanitizeApiKeyInput(_ raw: String) -> String {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        for prefix in ["Bearer ", "bearer ", "BEARER "] {
            if s.hasPrefix(prefix) {
                s = String(s.dropFirst(prefix.count)).trimmingCharacters(in: .whitespacesAndNewlines)
                break
            }
        }
        return s
    }

    static func parse(from payload: [String: Any], fallbackProvider: String) -> OverlayProviderKeyStatus {
        let provider = (payload["provider"] as? String) ?? fallbackProvider
        let canonical = (payload["canonicalProvider"] as? String) ?? provider
        let configured = (payload["configured"] as? Bool) ?? false
        let saved = (payload["saved"] as? Bool) ?? false
        let source = (payload["source"] as? String) ?? (saved ? "vault" : (configured ? "env" : "none"))
        let envVar = payload["envVar"] as? String
        let masked = payload["maskedKey"] as? String
        let warning = payload["warning"] as? String
        return OverlayProviderKeyStatus(
            provider: provider,
            canonicalProvider: canonical,
            configured: configured,
            saved: saved,
            source: source,
            envVar: envVar,
            maskedKey: masked,
            warning: warning
        )
    }

    var badgeText: String {
        if configured {
            let preview = maskedKey ?? "Configured"
            let origin: String
            switch source {
            case "vault": origin = "Saved"
            case "env": origin = envVar ?? "Env"
            case "oauth": origin = "OAuth"
            default: origin = "Active"
            }
            return "\(preview) · \(origin)"
        }
        return "Not Configured"
    }
}

struct OverlayPhaseItem: Equatable {
    let id: String
    let title: String
    let status: String // pending | active | verifying | passed | failed | skipped
    let passNumber: Int
    let maxPasses: Int
}

struct OverlayPhasePlanState: Equatable {
    let planId: String
    let goal: String
    let phases: [OverlayPhaseItem]
    let totalPassesExecuted: Int

    var activeIndex: Int? {
        phases.firstIndex { $0.status == "active" || $0.status == "verifying" }
    }

    var passedCount: Int {
        phases.filter { $0.status == "passed" }.count
    }

    var isCompleted: Bool {
        !phases.isEmpty && phases.allSatisfy { ["passed", "failed", "skipped"].contains($0.status) }
    }

    static func parse(from dict: [String: Any]) -> OverlayPhasePlanState? {
        let planObj = (dict["plan"] as? [String: Any]) ?? dict
        guard let planId = planObj["planId"] as? String,
              let rawPhases = planObj["phases"] as? [[String: Any]] else {
            return nil
        }
        let items: [OverlayPhaseItem] = rawPhases.compactMap { p in
            guard let id = p["id"] as? String, let title = p["title"] as? String else { return nil }
            return OverlayPhaseItem(
                id: id,
                title: title,
                status: (p["status"] as? String ?? "pending").lowercased(),
                passNumber: (p["passNumber"] as? NSNumber)?.intValue ?? 0,
                maxPasses: (p["maxPasses"] as? NSNumber)?.intValue ?? 3
            )
        }
        return OverlayPhasePlanState(
            planId: planId,
            goal: planObj["goal"] as? String ?? "",
            phases: items,
            totalPassesExecuted: (planObj["totalPassesExecuted"] as? NSNumber)?.intValue ?? 0
        )
    }
}

struct OverlayAuditEvent: Equatable {
    let timestamp: Date
    let category: String // desktop | phase | voice | override | shield | approval
    let message: String
}

/// Single authoritative UI state container for the `HEAV3NS-OVER` top-layer overlay.
final class OverlayStateStore {
    var onChanged: (() -> Void)?

    private(set) var isExpanded: Bool = false
    private(set) var isPinnedOpen: Bool = true
    private(set) var activeTab: OverlayTab = .operate
    private(set) var anchorEdge: OverlayAnchorEdge = .topCenter

    private(set) var connectionStatus: String = "Starting runtime…"
    private(set) var isRuntimeConnected: Bool = false
    private(set) var isAgentRunning: Bool = false
    private(set) var liveActionSummary: String = "Ready"
    var runtimeAlert: OverlayRuntimeAlert? = nil
    var runtimeWaitSeconds: Int = 0
    var lastSubmittedPrompt: String? = nil

    private(set) var humanOverrideActive: Bool = false
    private(set) var humanOverrideReason: String? = nil

    private(set) var handsFreeEnabled: Bool = false
    private(set) var voiceState: SpeechDictationState = .idle
    private(set) var partialTranscript: String = ""
    private(set) var audioLevel: Float = 0
    private(set) var ttsEnabled: Bool = true
    private(set) var ttsRate: Float = 1.0

    private(set) var activePosture: String = "accept_edits"
    private(set) var controlMode: OverlayControlMode = .act
    private(set) var speedTier: OverlaySpeedTierOption = .balanced
    private(set) var isLiveScreenStreaming: Bool = false
    private(set) var liveStreamFps: Int = 2
    private(set) var isRecordingScreen: Bool = false
    private(set) var recordingSessionId: String? = nil
    private(set) var activeProfileId: String = "computer-use-operator"
    private(set) var activeProvider: String = "openai"
    private(set) var activeModel: String = "gpt-6.3-astra"
    private(set) var reasoningEffort: String = "high"
    private(set) var visionDetail: String = "original"
    private(set) var availableModels: [OverlayModelOption] = []
    private(set) var selectedKeyProvider: String = "openai"
    private(set) var providerKeyStatuses: [String: OverlayProviderKeyStatus] = [:]
    private(set) var codexAccountList: ChatGPTAccountList? = nil
    private(set) var isCodexSigningIn: Bool = false
    private(set) var codexAuthMessage: String? = nil
    private(set) var xaiAccountList: ChatGPTAccountList? = nil
    private(set) var isXaiSigningIn: Bool = false
    private(set) var xaiAuthMessage: String? = nil
    var xaiPendingBrowserURL: URL? = nil
    private(set) var xaiUsageBadge: String? = nil
    var xaiPendingDeviceCode: String? = nil
    var xaiDevicePollWorkItem: DispatchWorkItem? = nil
    private(set) var claudeAuthMessage: String? = nil

    private(set) var showSomBadges: Bool = false
    private(set) var reticleEnabled: Bool = true
    private(set) var autoHumanOverrideEnabled: Bool = true
    private(set) var sensitiveSurfaceGuardEnabled: Bool = true
    private(set) var privacyShieldEnabled: Bool = true
    private(set) var shieldedApps: [String] = PrivacyShieldStore.defaultShieldedApps
    private(set) var deliveryMode: CuaDeliveryMode = .backgroundPreferred
    private(set) var cursorMotionStyle: CuaMotionStyle = .signatureArc
    private(set) var focusScreenMode: OverlayFocusScreenMode = .edgeGlow
    private(set) var autoShowOnExternalPresence: Bool = true
    private(set) var externalPresence: ExternalCuaPresenceSnapshot? = nil
    private(set) var pendingFieldPrompt: ExternalMissingFieldPrompt? = nil
    private(set) var activeControlStartedAt: Date? = nil
    private(set) var overlayCGBounds: CGRect? = nil
    private(set) var latestSnapshotId: String? = nil
    private(set) var latestUiTreeRevision: UInt64 = 0
    private(set) var visionSearchFilter: String = ""
    private(set) var activePhasePlan: OverlayPhasePlanState? = nil
    private(set) var storageSummary: String = "Storage: healthy · WAL + Gzip Snapshot"
    private(set) var queueSummary: String = "BroccoliQ: healthy · W:0 A:0 D:0 F:0 C:0 · Locks:0"
    private(set) var resilienceSummary: String = "Eq: NORMAL · A-p99:0µs · Shed:0 · Mode:ACTIVE · Bus:64sh · Guard:0blk"
    private(set) var cuaSessionSummary: String = "CUA Bridge: workspace:global · Chain OK · Dedup:0 · Facts:0 · Final:0"

    private(set) var permissions = MacOSPermissionsSnapshot(
        accessibility: .notDetermined,
        screenRecording: .notDetermined,
        microphone: .notDetermined,
        speechRecognition: .notDetermined
    )
    private(set) var latestScene: ObservedDesktopScene?
    private(set) var latestScreenshot: NSImage?
    private(set) var pendingApproval: OverlayPendingApproval?
    private(set) var transcript: [OverlayTranscriptEntry] = []
    private(set) var auditTrail: [OverlayAuditEvent] = []

    func setExpanded(_ expanded: Bool) {
        guard isExpanded != expanded else { return }
        isExpanded = expanded
        notify()
    }

    func toggleExpanded() { setExpanded(!isExpanded) }

    func setPinnedOpen(_ pinned: Bool) {
        isPinnedOpen = pinned
        if pinned { isExpanded = true }
        notify()
    }

    func setActiveTab(_ tab: OverlayTab) {
        activeTab = tab
        if !isExpanded { isExpanded = true }
        notify()
    }

    func setAnchorEdge(_ edge: OverlayAnchorEdge) {
        guard anchorEdge != edge else { return }
        anchorEdge = edge
        notify()
    }

    func setConnection(status: String, connected: Bool) {
        connectionStatus = status
        isRuntimeConnected = connected
        if connected && liveActionSummary == "Ready" {
            liveActionSummary = "Ready"
        }
        notify()
    }

    func setAgentRunning(_ running: Bool, summary: String? = nil) {
        if running && !isAgentRunning {
            activeControlStartedAt = Date()
        } else if !running && externalPresence?.active != true {
            activeControlStartedAt = nil
        }
        isAgentRunning = running
        if let summary { liveActionSummary = summary }
        else if !running && !humanOverrideActive { liveActionSummary = "Ready" }
        notify()
    }

    func setFocusScreenMode(_ mode: OverlayFocusScreenMode) {
        guard focusScreenMode != mode else { return }
        focusScreenMode = mode
        notify()
    }

    func cycleFocusScreenMode() {
        let all = OverlayFocusScreenMode.allCases
        let nextIdx = ((all.firstIndex(of: focusScreenMode) ?? 0) + 1) % all.count
        setFocusScreenMode(all[nextIdx])
    }

    func setAutoShowOnExternalPresence(_ enabled: Bool) {
        guard autoShowOnExternalPresence != enabled else { return }
        autoShowOnExternalPresence = enabled
        notify()
    }

    func setExternalPresence(_ snapshot: ExternalCuaPresenceSnapshot?) {
        guard externalPresence != snapshot else { return }
        externalPresence = snapshot
        if let snap = snapshot, snap.active {
            activeControlStartedAt = Date(timeIntervalSince1970: Double(snap.startedAtMs) / 1000.0)
        } else if !isAgentRunning {
            activeControlStartedAt = nil
        }
        notify()
    }

    func setPendingFieldPrompt(_ prompt: ExternalMissingFieldPrompt?) {
        guard pendingFieldPrompt != prompt else { return }
        pendingFieldPrompt = prompt
        notify()
    }

    func setLiveActionSummary(_ summary: String) {
        guard liveActionSummary != summary else { return }
        liveActionSummary = summary
        notify()
    }

    func setCuaSessionSummary(_ summary: String) {
        guard cuaSessionSummary != summary else { return }
        cuaSessionSummary = summary
        notify()
    }

    func setHumanOverride(active: Bool, reason: String?) {
        humanOverrideActive = active
        humanOverrideReason = active ? reason : nil
        if active {
            isAgentRunning = false
            liveActionSummary = "You have control"
        } else {
            liveActionSummary = "Ready"
        }
        notify()
    }

    func setHandsFreeEnabled(_ enabled: Bool) {
        handsFreeEnabled = enabled
        notify()
    }

    func setVoiceState(_ state: SpeechDictationState) {
        voiceState = state
        if state == .idle {
            audioLevel = 0
            partialTranscript = ""
        }
        notify()
    }

    func setPartialTranscript(_ text: String) {
        partialTranscript = text
        notify()
    }

    func setAudioLevel(_ level: Float) {
        let clamped = max(0, min(1, level))
        guard abs(audioLevel - clamped) >= 0.03 || (clamped == 0 && audioLevel != 0) else { return }
        audioLevel = clamped
        notify()
    }

    func setTts(enabled: Bool, rate: Float? = nil) {
        ttsEnabled = enabled
        if let rate { ttsRate = max(0.7, min(1.6, rate)) }
        notify()
    }

    func setPosture(_ slug: String) {
        activePosture = slug
        switch slug {
        case "plan": controlMode = .guide
        case "ask": controlMode = .confirm
        default: controlMode = .act
        }
        notify()
    }

    func setControlMode(_ mode: OverlayControlMode) {
        controlMode = mode
        activePosture = mode.postureSlug
        notify()
    }

    func setSpeedTier(_ tier: OverlaySpeedTierOption) {
        speedTier = tier
        reasoningEffort = tier.reasoningEffort
        visionDetail = tier.visionDetail
        liveStreamFps = tier.streamFps
        notify()
    }

    func setLiveScreenStreaming(_ active: Bool, fps: Int) {
        isLiveScreenStreaming = active
        liveStreamFps = fps
        notify()
    }

    func setRecordingScreen(_ active: Bool, sessionId: String? = nil) {
        isRecordingScreen = active
        recordingSessionId = active ? sessionId : nil
        notify()
    }

    func setProfile(_ profileId: String) {
        activeProfileId = profileId
        notify()
    }

    func setModelCatalog(provider: String, model: String, options: [OverlayModelOption], reasoning: String? = nil) {
        activeProvider = provider
        activeModel = model
        if let reasoning, !reasoning.isEmpty { reasoningEffort = reasoning }
        if !options.isEmpty { availableModels = options }
        notify()
    }

    func setReasoningEffort(_ effort: String) {
        reasoningEffort = effort
        notify()
    }

    func setVisionDetail(_ detail: String) {
        visionDetail = detail
        notify()
    }

    func setLatestScreenshot(_ image: NSImage?) {
        latestScreenshot = image
        notify()
    }

    func setShowSomBadges(_ show: Bool) {
        showSomBadges = show
        notify()
    }

    func setReticleEnabled(_ enabled: Bool) {
        reticleEnabled = enabled
        notify()
    }

    func setAutoHumanOverrideEnabled(_ enabled: Bool) {
        autoHumanOverrideEnabled = enabled
        notify()
    }

    func setSensitiveSurfaceGuardEnabled(_ enabled: Bool) {
        sensitiveSurfaceGuardEnabled = enabled
        notify()
    }

    func setPrivacyShield(enabled: Bool, apps: [String]) {
        privacyShieldEnabled = enabled
        shieldedApps = apps
        notify()
    }

    func setDeliveryMode(_ mode: CuaDeliveryMode) {
        guard deliveryMode != mode else { return }
        deliveryMode = mode
        notify()
    }

    func setCursorMotionStyle(_ style: CuaMotionStyle) {
        guard cursorMotionStyle != style else { return }
        cursorMotionStyle = style
        notify()
    }

    func setOverlayCGBounds(_ bounds: CGRect?) {
        if let a = overlayCGBounds, let b = bounds,
           abs(a.origin.x - b.origin.x) < 1, abs(a.origin.y - b.origin.y) < 1,
           abs(a.width - b.width) < 1, abs(a.height - b.height) < 1 {
            return
        }
        if overlayCGBounds == nil && bounds == nil { return }
        overlayCGBounds = bounds
        notify()
    }

    func setSnapshotTelemetry(snapshotId: String?, revision: UInt64) {
        if latestSnapshotId == snapshotId && latestUiTreeRevision == revision { return }
        latestSnapshotId = snapshotId
        latestUiTreeRevision = revision
        notify()
    }

    func setVisionSearchFilter(_ query: String) {
        guard visionSearchFilter != query else { return }
        visionSearchFilter = query
        notify()
    }

    func setActivePhasePlan(_ plan: OverlayPhasePlanState?) {
        activePhasePlan = plan
        notify()
    }

    func setStorageStatus(from payload: [String: Any]) {
        let rep = (payload["report"] as? [String: Any]) ?? payload
        let usedBytes = (rep["diskBytesUsed"] as? NSNumber)?.doubleValue ?? 0
        let quotaBytes = max(1, (rep["diskQuotaBytes"] as? NSNumber)?.doubleValue ?? (512 * 1024 * 1024))
        let usedMb = usedBytes / (1024.0 * 1024.0)
        let quotaMb = quotaBytes / (1024.0 * 1024.0)
        let objs = (rep["objectCount"] as? NSNumber)?.intValue ?? 0
        let wal = (rep["walRecords"] as? NSNumber)?.intValue ?? 0
        let shards = (rep["shardCount"] as? NSNumber)?.intValue ?? 16
        let fifoDepth = (rep["fifoQueueDepth"] as? NSNumber)?.intValue ?? 0
        let pressure = rep["pressure"] as? String ?? "healthy"
        let fmt = (rep["storageFormat"] as? String ?? "jsonb").contains("jsonb") ? "JSONB" : "JSON"
        let gz = (rep["snapshotCompressed"] as? Bool == true) ? "zlib" : "raw"
        storageSummary = String(format: "Vault: %.1f/%.0f MiB (%@) · %dsh %@/%@ · %d obj · FIFO:%d WAL:%d", usedMb, quotaMb, pressure, shards, fmt, gz, objs, fifoDepth, wal)
        notify()
    }

    func setQueueOverview(from payload: [String: Any]) {
        let status = payload["status"] as? String ?? "healthy"
        let totals = payload["totals"] as? [String: Any] ?? [:]
        let w = (totals["waiting"] as? NSNumber)?.intValue ?? 0
        let d = (totals["delayed"] as? NSNumber)?.intValue ?? 0
        let a = (totals["active"] as? NSNumber)?.intValue ?? 0
        let f = (totals["failed"] as? NSNumber)?.intValue ?? 0
        let c = (totals["completed"] as? NSNumber)?.intValue ?? 0
        let locks = (payload["activeLocks"] as? NSNumber)?.intValue ?? 0
        let claimLat = payload["claimLatency"] as? [String: Any] ?? [:]
        let p95 = (claimLat["p95Us"] as? NSNumber)?.intValue ?? 0
        queueSummary = "BroccoliQ: \(status) · W:\(w) D:\(d) A:\(a) F:\(f) C:\(c) · p95:\(p95)µs · Locks:\(locks)"
        notify()
    }

    func setResilienceOverview(from payload: [String: Any]) {
        resilienceSummary = Self.formatResilienceSummary(from: payload)
        notify()
    }

    func setPermissions(_ snap: MacOSPermissionsSnapshot) {
        guard permissions != snap else { return }
        permissions = snap
        notify()
    }

    func setSelectedKeyProvider(_ provider: String) {
        let clean = provider.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !clean.isEmpty, selectedKeyProvider != clean else { return }
        selectedKeyProvider = clean
        notify()
    }

    func setProviderKeyStatus(_ status: OverlayProviderKeyStatus) {
        let key = status.canonicalProvider.isEmpty ? status.provider : status.canonicalProvider
        if providerKeyStatuses[key] == status { return }
        providerKeyStatuses[key] = status
        notify()
    }

    func setProviderKeyVerification(provider: String, state: OverlayProviderKeyVerifyState, detail: String?) {
        let key = provider.lowercased()
        var current = providerKeyStatuses[key] ?? OverlayProviderKeyStatus(
            provider: key,
            canonicalProvider: key,
            configured: false,
            saved: false,
            source: "none",
            envVar: nil,
            maskedKey: nil,
            warning: nil
        )
        if current.verifyState == state && current.verifyDetail == detail { return }
        current.verifyState = state
        current.verifyDetail = detail
        providerKeyStatuses[key] = current
        notify()
    }

    func setCodexAccountList(_ list: ChatGPTAccountList?) {
        guard codexAccountList != list else { return }
        codexAccountList = list
        notify()
    }

    func setCodexSignInState(inProgress: Bool, message: String? = nil) {
        if isCodexSigningIn == inProgress && codexAuthMessage == message { return }
        isCodexSigningIn = inProgress
        codexAuthMessage = message
        notify()
    }

    func setXaiAccountList(_ list: ChatGPTAccountList?) {
        guard xaiAccountList != list else { return }
        xaiAccountList = list
        notify()
    }

    func setXaiSignInState(inProgress: Bool, message: String? = nil) {
        if !inProgress {
            xaiPendingBrowserURL = nil
            xaiPendingDeviceCode = nil
            xaiDevicePollWorkItem?.cancel()
            xaiDevicePollWorkItem = nil
        }
        if isXaiSigningIn == inProgress && xaiAuthMessage == message { return }
        isXaiSigningIn = inProgress
        xaiAuthMessage = message
        notify()
    }

    func setXaiUsageBadge(_ badge: String?) {
        guard xaiUsageBadge != badge else { return }
        xaiUsageBadge = badge
        notify()
    }

    func setXaiPendingBrowserURL(_ url: URL?) {
        guard xaiPendingBrowserURL != url else { return }
        xaiPendingBrowserURL = url
        notify()
    }

    func setClaudeAuthMessage(_ message: String?) {
        guard claudeAuthMessage != message else { return }
        claudeAuthMessage = message
        notify()
    }

    var selectedProviderKeyStatus: OverlayProviderKeyStatus? {
        if selectedKeyProvider == "claude-subscription" {
            return providerKeyStatuses["claude-subscription-directsdk-experimental"] ?? providerKeyStatuses["claude-subscription"]
        }
        let canon = selectedKeyProvider == "google" ? "gemini" : selectedKeyProvider
        return providerKeyStatuses[canon] ?? providerKeyStatuses[selectedKeyProvider]
    }

    var claudeSubscriptionKeyStatus: OverlayProviderKeyStatus? {
        providerKeyStatuses["claude-subscription-directsdk-experimental"]
            ?? providerKeyStatuses["claude-subscription"]
            ?? providerKeyStatuses["anthropic"]
    }

    var hasBothCodexAndOpenAIKey: Bool {
        codexAccountList?.active != nil && providerKeyStatuses["openai"]?.configured == true
    }

    var hasBothXaiOAuthAndApiKey: Bool {
        xaiAccountList?.active != nil && providerKeyStatuses["xai"]?.configured == true
    }

    var activeAuthRouteSummary: String {
        let low = activeProvider.lowercased()
        switch low {
        case "openai-codex": return "ChatGPT Codex OAuth · \(activeModel)"
        case "xai-auth": return "xAI Grok OAuth · \(activeModel)"
        case "claude-subscription", "claude-subscription-directsdk-experimental": return "Claude Subscription OAuth · \(activeModel)"
        default:
            let name = WorkspaceModelSelection.displayName(for: low)
            if WorkspaceModelSelection.defaultAuthKind(for: low) == .local { return "\(name) · \(activeModel)" }
            let label = name.hasSuffix(" API") ? "\(name) Key" : "\(name) API Key"
            return "\(label) · \(activeModel)"
        }
    }

    var activeProviderNeedsKey: Bool {
        guard isRuntimeConnected else { return false }
        let key = activeProvider.lowercased()
        if key == "openai-codex" {
            return codexAccountList?.active == nil
        }
        if key == "xai-auth" {
            return xaiAccountList?.active == nil
        }
        if key == "claude-subscription" || key == "claude-subscription-directsdk-experimental" {
            if let st = claudeSubscriptionKeyStatus { return !st.configured }
            return false
        }
        if let st = providerKeyStatuses[key] {
            return !st.configured
        }
        if key == "scripted" {
            if codexAccountList?.active != nil { return false }
            if xaiAccountList?.active != nil { return false }
            if claudeSubscriptionKeyStatus?.configured == true { return false }
            if let openai = providerKeyStatuses["openai"] {
                return !openai.configured
            }
        }
        return false
    }

    func setObservedScene(_ scene: ObservedDesktopScene) {
        if let prev = latestScene,
           prev.appName == scene.appName,
           prev.windowTitle == scene.windowTitle,
           prev.elements.count == scene.elements.count,
           prev.elements.first?.id == scene.elements.first?.id,
           prev.elements.last?.id == scene.elements.last?.id {
            latestScene = scene
            return
        }
        latestScene = scene
        notify()
    }

    func setPendingApproval(_ approval: OverlayPendingApproval?) {
        pendingApproval = approval
        if approval != nil {
            liveActionSummary = "Approval required"
        }
        notify()
    }

    func appendTranscript(isUser: Bool, text: String, detail: String? = nil) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        transcript.append(OverlayTranscriptEntry(
            id: UUID().uuidString,
            isUser: isUser,
            text: trimmed,
            detail: detail,
            timestamp: Date()
        ))
        if transcript.count > 80 {
            transcript.removeFirst(transcript.count - 80)
        }
        notify()
    }

    func clearTranscript() {
        transcript.removeAll()
        notify()
    }

    func recordAudit(category: String, message: String) {
        let trimmed = RuntimeClient.redactSensitiveText(message.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !trimmed.isEmpty else { return }
        auditTrail.append(OverlayAuditEvent(timestamp: Date(), category: category, message: trimmed))
        if auditTrail.count > 60 {
            auditTrail.removeFirst(auditTrail.count - 60)
        }
        notify()
    }

    func notify() { onChanged?() }

    func dispose() { onChanged = nil }
}
