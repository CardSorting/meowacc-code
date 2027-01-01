// [LAYER: PLUMBING]
import Foundation
import CoreFoundation

enum BridgeError: LocalizedError {
    case message(String)
    var errorDescription: String? { if case .message(let text) = self { return text }; return nil }
}

struct RuntimeFailure: LocalizedError {
    let message: String
    let acceptanceUnknown: Bool
    var errorDescription: String? { message }
}

final class RuntimeClient {
    var onEvent: (([String: Any]) -> Void)?
    var onDesktopExec: (([String: Any], @escaping ([String: Any]) -> Void) -> Void)?
    var onBrowserAuthURL: ((URL) -> Void)?
    var onConnection: ((String) -> Void)?
    var onExit: (() -> Void)?
    var onNotice: ((String) -> Void)?

    private var connectionObservers = [UUID: (String) -> Void]()
    private var eventObservers = [UUID: ([String: Any]) -> Void]()
    private var exitObservers = [UUID: () -> Void]()
    private var noticeObservers = [UUID: (String) -> Void]()
    private var browserAuthObservers = [UUID: (URL) -> Void]()
    private(set) var lastConnectionMessage: String = "Starting runtime…"
    var lastFailureMessage: String? { failure }
    var lastDiagnosticTail: String {
        diagnosticLock.lock()
        let out = String(data: diagnosticTail, encoding: .utf8) ?? ""
        diagnosticLock.unlock()
        return out
    }

    @discardableResult
    func addObservers(
        onConnection: ((String) -> Void)? = nil,
        onEvent: (([String: Any]) -> Void)? = nil,
        onExit: (() -> Void)? = nil,
        onNotice: ((String) -> Void)? = nil,
        onBrowserAuthURL: ((URL) -> Void)? = nil
    ) -> UUID {
        let token = UUID()
        if let onConnection { connectionObservers[token] = onConnection }
        if let onEvent { eventObservers[token] = onEvent }
        if let onExit { exitObservers[token] = onExit }
        if let onNotice { noticeObservers[token] = onNotice }
        if let onBrowserAuthURL { browserAuthObservers[token] = onBrowserAuthURL }
        return token
    }

    func removeObservers(_ token: UUID) {
        connectionObservers.removeValue(forKey: token)
        eventObservers.removeValue(forKey: token)
        exitObservers.removeValue(forKey: token)
        noticeObservers.removeValue(forKey: token)
        browserAuthObservers.removeValue(forKey: token)
    }

    private func emitBrowserAuthURL(_ url: URL) {
        onBrowserAuthURL?(url)
        for observer in browserAuthObservers.values { observer(url) }
    }

    private func emitConnection(_ status: String) {
        lastConnectionMessage = status
        onConnection?(status)
        for observer in connectionObservers.values { observer(status) }
    }

    private func emitEvent(_ event: [String: Any]) {
        onEvent?(event)
        for observer in eventObservers.values { observer(event) }
    }

    private func emitExit() {
        onExit?()
        for observer in exitObservers.values { observer() }
    }

    private func emitNotice(_ notice: String) {
        onNotice?(notice)
        for observer in noticeObservers.values { observer(notice) }
    }

    /// Strict HTTPS + PKCE S256 allowlist for OAuth browser redirects emitted by the Rust runtime.
    static func validatedAuthorizationURL(_ text: String) -> URL? {
        guard text.count <= 2048,
              !text.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7F }),
              let url = URL(string: text),
              url.user == nil, url.password == nil else { return nil }
        if url.scheme == "https", url.host == "auth.openai.com",
           url.port == nil || url.port == 443,
           ["/oauth/authorize", "/api/accounts/authorize"].contains(url.path) {
            guard let comps = URLComponents(url: url, resolvingAgainstBaseURL: false),
                  let items = comps.queryItems else { return nil }
            let query = Dictionary(items.compactMap { item in item.value.map { (item.name, $0) } }, uniquingKeysWith: { _, last in last })
            guard query["response_type"] == "code",
                  query["code_challenge_method"] == "S256",
                  !(query["code_challenge"] ?? "").isEmpty,
                  !(query["state"] ?? "").isEmpty else { return nil }
            return url
        }
        if url.scheme == "https", (url.host == "auth.x.ai" || url.host == "accounts.x.ai"),
           url.port == nil || url.port == 443 {
            if url.host == "auth.x.ai", url.path == "/oauth2/authorize" {
                guard let comps = URLComponents(url: url, resolvingAgainstBaseURL: false),
                      let items = comps.queryItems else { return nil }
                let query = Dictionary(items.compactMap { item in item.value.map { (item.name, $0) } }, uniquingKeysWith: { _, last in last })
                guard query["response_type"] == "code",
                      query["code_challenge_method"] == "S256",
                      !(query["code_challenge"] ?? "").isEmpty,
                      !(query["state"] ?? "").isEmpty else { return nil }
                return url
            }
            if url.fragment == nil, !url.path.contains("..") {
                return url
            }
        }
        return nil
    }

    private static let redactionRegexes: [NSRegularExpression] = [
        "(?i)Bearer\\s+[A-Za-z0-9._~+/=-]{8,}",
        "sk-[A-Za-z0-9_-]{8,}",
        "AIza[A-Za-z0-9_-]{12,}",
        "xai-[A-Za-z0-9_-]{8,}",
        "ghp_[A-Za-z0-9]{20,}"
    ].compactMap { try? NSRegularExpression(pattern: $0) }

    static func redactSensitiveText(_ text: String) -> String {
        guard text.count >= 8 else { return text }
        var out = text
        for rx in redactionRegexes {
            let range = NSRange(out.startIndex..<out.endIndex, in: out)
            if rx.firstMatch(in: out, range: range) != nil {
                out = rx.stringByReplacingMatches(in: out, range: range, withTemplate: "[REDACTED]")
            }
        }
        return out
    }
    private(set) var workspace = ""
    private(set) var session = ""
    private(set) var runtime = ""
    private(set) var isReady = false
    private(set) var capabilities = Set<String>()
    private(set) var queueLimit = 3
    private(set) var instructionLimit = 1_048_576
    private(set) var process: Process?
    private let input = Pipe(), output = Pipe(), diagnostic = Pipe()
    private let io = DispatchQueue(label: "io.heav3ns.desktop.transport", autoreleaseFrequency: .workItem)
    private var writer: DispatchIO?
    private var reader: ControlFrameReader?
    private var exitStatus: Int32?
    private var exitNotified = false
    private var historyReservation: BroccoliGitAdmission.Reservation?
    private var historyCharge: Int?
    private var deadlineTimer: DispatchSourceTimer?
    private struct Pending {
        let method: String
        let completion: (Result<[String: Any], Error>) -> Void
        let deadline: DispatchTime
    }
    private var callbacks = [String: Pending]()
    private var diagnosticTail = Data()
    private let diagnosticLock = NSLock()
    private var closed = false
    private var failure: String?
    private var snapshotPending = false
    private var snapshotGeneration = 0
    private var snapshotCompletions = [() -> Void]()
    private var activeRunIDs = Set<String>()
    private let sleepAssertion: RunSleepAssertion
    private var runSequence = -1
    static let runEvents: Set<String> = ["run.state", "run.progress", "run.accepted", "approval.requested", "approval.resolved"]
    private static let controls: Set<String> = ["task.cancel", "task.cancelAll", "task.steer", "approval.resolve", "command.actionReconcile", "snapshot", "shutdown", "project.stop", "project.healing", "project.clearOutput", "posture.set", "posture.step", "turn.undo", "overlay.attachHost", "overlay.detachHost", "overlay.state", "overlay.humanOverride", "overlay.speedTier", "desktop.result", "desktop.syncObservation", "voice.control", "kanban.move", "kanban.takeOver", "kanban.resumeGui", "orchestration.reconcile", "orchestration.sweepZombies", "orchestration.terminateJob", "orchestration.resetBotBreaker", "blackboard.resolve", "projects.launch", "projects.abort", "projects.archive", "projects.rename", "projects.sweep", "projects.reconcile", "projects.setWorkspace", "direct.archive", "direct.rename", "signIn", "cancel", "switch", "rename", "remove", "signOut", "clearLimit", "setAuto", "xai.signIn", "xai.cancel", "xai.switch", "xai.rename", "xai.remove", "xai.signOut", "xai.clearLimit", "xai.setAuto", "xai.importGrokCli", "xai.deviceStart", "xai.devicePoll", "xai.completeRedirect", "xai.invoke"]
    private static let discoveries: Set<String> = ["models.discover", "files.search", "project.discover", "changes.list", "spider.check"]
    private static let inspections: Set<String> = ["workspace.branch", "models.list", "models.discover", "files.list", "files.search", "files.read", "files.readBinary", "changes.list", "changes.read", "git.init", "git.stage", "git.unstage", "git.commit", "git.discard", "git.generateCommitMessage", "git.push", "git.pull", "git.fetch", "git.sync", "git.log", "git.show", "git.branchList", "git.checkout", "git.stash", "git.stashPop", "git.addRemote", "git.connectRepo", "git.publishGitHub", "git.githubStatus", "git.githubSignIn", "artifact.read", "history.read", "history.list", "conversation.list", "activity.list", "checkpoint.list", "checkpoint.preview", "project.discover", "project.status", "project.tasks.list", "task.lookup", "task.deferStatus", "command.actionsList", "agentSwarm.formStatus", "agentSwarm.formHistory", "agentSwarm.formStream", "agentSwarm.classify", "side.query", "memory.list", "memory.read", "context.inspect", "context.history", "spider.check", "state.inspect", "posture.get", "receipts.list", "request.preview", "hygiene.status", "hygiene.audit", "joy.check", "joy.docsCheck", "joy.trust", "joy.doctor", "joy.visual", "joy.skills", "joy.explain", "joy.arch", "joy.sweep", "bots.list", "bots.thread", "projects.list", "projects.thread", "projects.bridge", "direct.list", "direct.thread", "kanban.snapshot", "kanban.locks", "queue.overview", "queue.status", "resilience.overview", "obs.summary", "journal.audit", "dr.scrub", "storage.status", "desktop.capabilities", "phase.status", "media.probe", "media.status", "orchestration.snapshot", "orchestration.streamIntegrity", "orchestration.replayStream", "blackboard.snapshot", "autopilot.status", "firewall.status", "looping.status", "looping.auditGen3", "accounts", "status", "xai.accounts", "xai.status", "xai.usage", "xai.tools"]
    static func isInspectionMethod(_ method: String) -> Bool { inspections.contains(method) }
    static func isControlMethod(_ method: String) -> Bool { controls.contains(method) }
    private var pendingWrites = 0
    private let nodeOverride: URL?
    private let cliOverride: URL?
    private let requestTimeout: TimeInterval
    var pid: Int32? { process?.isRunning == true ? process?.processIdentifier : nil }
    var pendingRequestCount: Int { callbacks.count }
    var pendingDeliveryBytes: Int { reader?.inbox.pendingBytes ?? 0 }
    var pendingSnapshotCount: Int { snapshotCompletions.count }
    static let snapshotWaiterLimit = 64

    init(node: URL? = nil, cli: URL? = nil, requestTimeout: TimeInterval = 15, sleepAssertion: RunSleepAssertion = RunSleepAssertion()) {
        self.sleepAssertion = sleepAssertion
        nodeOverride = node; cliOverride = cli; self.requestTimeout = requestTimeout
        sleepAssertion.onFailure = { [weak self] in self?.emitNotice("macOS could not prevent idle sleep while MEOWACC is working.") }
        reader = ControlFrameReader(receive: { [weak self] messages in self?.receive(messages) }, failure: { [weak self] message in
            guard let self else { return }
            self.diagnosticLock.lock()
            let reason = String(data: self.diagnosticTail, encoding: .utf8) ?? ""
            self.diagnosticLock.unlock()
            self.fail(message + (message.hasPrefix("Disconnected") && !reason.isEmpty ? " \(reason.suffix(1200))" : ""))
        })
    }
    convenience init(binaryOverride: URL?) {
        self.init(cli: binaryOverride)
    }

    func start(workingDirectory: URL = FileManager.default.homeDirectoryForCurrentUser) {
        start(folder: workingDirectory)
    }

    func sendDesktopResult(
        requestId: String,
        ok: Bool,
        payload: [String: Any] = [:],
        error: String? = nil,
        durationMs: Int = 0,
        observedApp: String? = nil,
        observedWindow: String? = nil
    ) {
        var params: [String: Any] = [
            "requestId": requestId,
            "ok": ok,
            "payload": payload,
            "durationMs": durationMs
        ]
        if let error { params["error"] = error }
        if let observedApp { params["observedApp"] = observedApp }
        if let observedWindow { params["observedWindow"] = observedWindow }
        request("desktop.result", params: params) { _ in }
    }

    func stop() { shutdown() }
    func dispose() { shutdown() }

    func start(folder: URL) {
        guard process == nil, !closed else { return }
        let environment = ProcessInfo.processInfo.environment
        let node = EngineManager.shared.resolveNode(override: nodeOverride, environment: environment)
        let cli = EngineManager.shared.resolveCLI(override: cliOverride, environment: environment)
        let child = Process()
        if let nodeOverride, FileManager.default.isExecutableFile(atPath: nodeOverride.path) {
            guard FileManager.default.fileExists(atPath: cli.path) else {
                fail("The specified runtime script is missing."); return
            }
            child.executableURL = nodeOverride; child.arguments = [cli.path, "--desktop-worker"]
        } else {
            let (execURL, isBinary, execArgs) = EngineManager.shared.resolveExecutable(override: cliOverride, environment: environment)
            if isBinary && FileManager.default.isExecutableFile(atPath: execURL.path) {
                child.executableURL = execURL; child.arguments = execArgs
            } else if FileManager.default.isExecutableFile(atPath: node.path) && FileManager.default.fileExists(atPath: cli.path) {
                child.executableURL = node; child.arguments = [cli.path, "--desktop-worker"]
            } else if FileManager.default.isExecutableFile(atPath: execURL.path) {
                child.executableURL = execURL; child.arguments = execArgs
            } else {
                fail("The bundled HEAV3NS runtime is missing. Rebuild or reinstall this application."); return
            }
        }
        child.currentDirectoryURL = folder
        let onDeviceEnv = OnDevicePlaygroundService.shared.workerEnvironment()
        var mergedEnv = onDeviceEnv.merging(environment) { _, existing in existing }.merging([
            "NO_COLOR": "1",
            "TERM": "dumb",
            "HEAV3NS_GZIP_REQUEST_BODIES": "1",
            "LUMI_GZIP_REQUEST_BODIES": "1"
        ]) { _, new in new }
        let runtimeDir = (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appendingPathComponent("runtime")
        let existingPath = mergedEnv["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin"
        let extraPaths = [runtimeDir.path, "/opt/homebrew/bin", "/usr/local/bin"]
            .filter { !$0.isEmpty && !existingPath.split(separator: ":").contains(Substring($0)) }
        if !extraPaths.isEmpty {
            mergedEnv["PATH"] = (extraPaths + [existingPath]).joined(separator: ":")
        }
        // Native MEOW-JOY is statically linked inside heav3ns-micro (zero Node.js / JOY_HOME runtime needed).
        child.environment = mergedEnv
        // Test peers do not own repository evidence or consume durable slots.
        if cliOverride == nil && environment["BROCCOLIGIT_MODE"] != "disabled" {
            historyReservation = BroccoliGitAdmission.reserve(folder)
            child.environment?["BROCCOLIGIT_ADMISSION"] = historyReservation != nil ? "macos-v1" : "unavailable"
            child.environment?["BROCCOLIGIT_DISK_BUDGET"] = historyReservation.map { String($0.bytes) }
        }
        child.standardInput = input; child.standardOutput = output; child.standardError = diagnostic
        let reader = reader
        output.fileHandleForReading.readabilityHandler = { [weak reader] handle in reader?.read(handle) }
        diagnostic.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil; return }
            guard let self else { return }
            self.diagnosticLock.lock()
            self.diagnosticTail.append(data.suffix(16_384))
            if self.diagnosticTail.count > 16_384 { self.diagnosticTail.removeFirst(self.diagnosticTail.count - 16_384) }
            self.diagnosticLock.unlock()
        }
        child.terminationHandler = { [weak self] child in
            let status = child.terminationStatus
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.exitStatus = status
                self.sleepAssertion.update(hasWork: false)
                self.diagnostic.fileHandleForReading.readabilityHandler = nil
                // Stdout's EOF drains the final bounded batches before disconnecting.
                // An intentional close has already stopped delivery and can finish now.
                self.notifyExitIfClosed()
            }
        }
        do {
            try child.run(); process = child
            let descriptor = dup(input.fileHandleForWriting.fileDescriptor)
            guard descriptor >= 0 else { throw BridgeError.message("Could not open MEOWACC's private input channel.") }
            writer = DispatchIO(type: .stream, fileDescriptor: descriptor, queue: io) { _ in close(descriptor) }
            try? input.fileHandleForWriting.close()
            try? input.fileHandleForReading.close(); try? output.fileHandleForWriting.close(); try? diagnostic.fileHandleForWriting.close()
            emitConnection("Connecting to MEOWACC…")
            request("hello") { [weak self] result in
                guard let self else { return }
                switch result {
                case .success(let hello):
                    guard hello["protocol"] as? Int == 1, let ws = hello["workspace"] as? String,
                          let session = hello["session"] as? String, let runtime = hello["runtime"] as? String else {
                        self.fail("This app and MEOWACC use incompatible protocols. Install a matching version pair."); return
                    }
                    self.workspace = ws; self.session = session; self.runtime = runtime
                    self.capabilities = Set(hello["capabilities"] as? [String] ?? [])
                    if let limits = hello["limits"] as? [String: Any] {
                        guard let queued = limits["queuedInstructions"] as? Int, (1...32).contains(queued),
                              let length = limits["instructionLength"] as? Int, (1...4_194_304).contains(length) else {
                            self.fail("MEOWACC reported incompatible input limits. Install a matching app and runtime."); return
                        }
                        self.queueLimit = queued; self.instructionLimit = length
                    }
                    self.requestSnapshot { [weak self] in
                        guard let self, !self.closed else { return }
                        self.isReady = true; self.emitConnection("Connected")
                    }
                case .failure(let error): self.fail(error.localizedDescription)
                }
            }
        } catch {
            if process == nil {
                try? input.fileHandleForReading.close()
                try? output.fileHandleForWriting.close()
                try? diagnostic.fileHandleForWriting.close()
                if let reservation = historyReservation {
                    BroccoliGitAdmission.finish(reservation, chargedBytes: nil, cleanExit: false)
                    historyReservation = nil
                }
            }
            fail("Could not start MEOWACC: \(error.localizedDescription)")
        }
    }
    func request(_ method: String, params: [String: Any] = [:], id: String = UUID().uuidString, completion: @escaping (Result<[String: Any], Error>) -> Void = { _ in }) {
        let control = Self.controls.contains(method)
        let discovery = Self.discoveries.contains(method)
        if discovery && callbacks.values.filter({ Self.discoveries.contains($0.method) }).count >= 40 {
            completion(.failure(RuntimeFailure(message: "Discovery is busy. Try again shortly; task controls and navigation remain available.", acceptanceUnknown: false))); return
        }
        guard process?.isRunning == true, !closed, callbacks.count < (control ? 64 : 56), callbacks[id] == nil, let writer else {
            completion(.failure(RuntimeFailure(message: "MEOWACC is unavailable or has too many pending requests. Your draft is preserved.", acceptanceUnknown: false))); return
        }
        do {
            var data = try JSONSerialization.data(withJSONObject: ["v": 1, "kind": "request", "id": id, "workspace": workspace, "session": session, "method": method, "params": params])
            guard !discovery || pendingWrites + data.count <= 2 * 1024 * 1024 else { throw BridgeError.message("Discovery is busy. Try again shortly; task controls and navigation remain available.") }
            guard data.count <= FrameParser.limit, pendingWrites + data.count < 4 * 1024 * 1024 - (control ? 0 : 64 * 1024) else { throw BridgeError.message("The input queue is full. Your draft is preserved; try again after MEOWACC catches up.") }
            data.append(10)
            let isSwarmForm = ["agentSwarm.form", "agentSwarm.formResume"].contains(method)
            let isOAuthFlow = ["signIn", "xai.signIn"].contains(method)
            let checkpointOperation = ["checkpoint.preview", "checkpoint.restore"].contains(method)
            let deadline = DispatchTime.now() + (method == "side.query" ? max(210, requestTimeout) : isSwarmForm ? max(300, requestTimeout) : isOAuthFlow ? max(180, requestTimeout) : checkpointOperation ? max(120, requestTimeout) : requestTimeout)
            callbacks[id] = Pending(method: method, completion: completion, deadline: deadline)
            scheduleDeadline()
            pendingWrites += data.count
            let count = data.count
            let bytes = data.withUnsafeBytes { DispatchData(bytes: $0) }
            writer.write(offset: 0, data: bytes, queue: io) { [weak self] done, _, error in
                if done { DispatchQueue.main.async { self?.pendingWrites -= count } }
                if error != 0 { DispatchQueue.main.async { self?.fail("The control channel closed. Reconnect to check the last confirmed outcome.") } }
            }
        } catch { completion(.failure(error)) }
    }
    private func scheduleDeadline() {
        guard !closed else { return }
        if deadlineTimer == nil {
            let timer = DispatchSource.makeTimerSource(queue: .main)
            timer.setEventHandler { [weak self] in self?.expireRequests() }
            deadlineTimer = timer; timer.resume()
        }
        deadlineTimer?.schedule(deadline: callbacks.values.map(\.deadline).min() ?? .distantFuture)
    }
    private func expireRequests() {
        let now = DispatchTime.now()
        for (id, pending) in callbacks where pending.deadline <= now {
            guard !closed, callbacks[id]?.deadline == pending.deadline else { continue }
            if Self.inspections.contains(pending.method) {
                callbacks.removeValue(forKey: id)
                pending.completion(.failure(RuntimeFailure(message: "This view took too long to load. Try Reload; MEOWACC's work is still running.", acceptanceUnknown: false)))
            } else {
                fail("MEOWACC did not confirm \(pending.method == "task.submit" ? "the instruction" : "the request") in time. It is stopping; reconnect to reconcile recorded state.")
                return
            }
        }
        scheduleDeadline()
    }
    func requestSnapshot(afterPending: Bool = false, completion: (() -> Void)? = nil) {
        // A conversation mutation needs a snapshot requested after its acknowledgement.
        // Joining an older in-flight snapshot can otherwise restore the prior thread.
        guard !closed else { return }
        if afterPending { snapshotGeneration &+= 1 }
        if let completion {
            guard snapshotCompletions.count < Self.snapshotWaiterLimit else {
                fail("Too many views are waiting for a refresh. Reconnect to inspect the recorded state."); return
            }
            snapshotCompletions.append(completion)
        }
        guard !snapshotPending else { return }; snapshotPending = true
        let generation = snapshotGeneration
        request("snapshot") { [weak self] result in
            guard let self else { return }; self.snapshotPending = false
            switch result {
            case .success(let snapshot):
                guard snapshot["workspace"] as? String == self.workspace, snapshot["session"] as? String == self.session, snapshot["runtime"] as? String == self.runtime else { self.fail("The snapshot belongs to another workspace. MEOWACC has been disconnected."); return }
                guard generation == self.snapshotGeneration else { self.requestSnapshot(); return }
                let sequence = snapshot["seq"] as? Int ?? 0
                if sequence >= self.runSequence {
                    self.activeRunIDs = Set((snapshot["runs"] as? [[String: Any]] ?? []).filter { !WalkthroughProjection.terminal.contains($0["state"] as? String ?? "") }.compactMap { $0["id"] as? String })
                    self.sleepAssertion.update(hasWork: self.exitStatus == nil && !self.activeRunIDs.isEmpty)
                    self.runSequence = sequence
                }
                let completions = self.snapshotCompletions; self.snapshotCompletions.removeAll()
                self.emitEvent(["kind": "snapshot", "payload": snapshot])
                for completion in completions {
                    guard !self.closed else { break }
                    completion()
                }
            case .failure(let error): self.fail(error.localizedDescription)
            }
        }
    }
    func receive(_ messages: [[String: Any]]) {
        for message in messages {
            guard !closed else { return }
            if (message["type"] as? String == "browser" || message["event"] as? String == "browser"),
               let rawURL = message["url"] as? String {
                if let safeURL = Self.validatedAuthorizationURL(rawURL) {
                    self.emitBrowserAuthURL(safeURL)
                } else {
                    self.emitNotice("Blocked unsupported OAuth sign-in URL returned by runtime.")
                }
                continue
            }
            if message["kind"] as? String == "event",
               message["type"] as? String == "desktop.exec",
               let payload = message["payload"] as? [String: Any] {
                let reqId = payload["requestId"] as? String ?? ""
                let started = Date()
                if let handler = self.onDesktopExec {
                    handler(payload) { [weak self] reply in
                        let elapsedMs = Int(Date().timeIntervalSince(started) * 1000)
                        let ok = reply["ok"] as? Bool ?? (reply["error"] == nil)
                        let outPayload = (reply["payload"] as? [String: Any]) ?? reply
                        let err = reply["error"] as? String
                        let app = reply["observedApp"] as? String ?? (outPayload["app"] as? String)
                        let win = reply["observedWindow"] as? String ?? (outPayload["windowTitle"] as? String)
                        self?.sendDesktopResult(requestId: reqId, ok: ok, payload: outPayload, error: err, durationMs: elapsedMs, observedApp: app, observedWindow: win)
                    }
                } else {
                    self.sendDesktopResult(requestId: reqId, ok: false, error: "overlay_desktop_driver_not_attached")
                }
                continue
            }
            if message["kind"] as? String == "response", let id = message["id"] as? String, let pending = self.callbacks[id] {
                if let error = message["error"] as? [String: Any], let explanation = error["message"] as? String {
                    self.callbacks.removeValue(forKey: id); self.scheduleDeadline()
                    pending.completion(.failure(RuntimeFailure(message: explanation, acceptanceUnknown: false)))
                } else if let result = message["result"] as? [String: Any], self.validResult(result, for: pending.method) {
                    self.callbacks.removeValue(forKey: id); self.scheduleDeadline(); pending.completion(.success(result))
                } else {
                    self.fail("MEOWACC sent an invalid response to \(pending.method). Execution is disconnected; recorded state must be reconciled."); return
                }
            } else if message["kind"] as? String == "event" {
                guard message["workspace"] as? String == self.workspace, message["session"] as? String == self.session, message["runtime"] as? String == self.runtime else { continue }
                if let sequence = message["seq"], !Self.validSequence(sequence) { fail("MEOWACC sent an invalid event sequence. Reconnect to recover recorded state."); return }
                if let type = message["type"] as? String, Self.runEvents.contains(type) {
                    guard let payload = message["payload"] as? [String: Any], self.validRun(payload), let sequence = message["seq"] as? Int else { self.fail("MEOWACC sent an invalid state event. Reconnect to recover recorded state."); return }
                    if sequence > runSequence, let id = payload["id"] as? String {
                        if WalkthroughProjection.terminal.contains(payload["state"] as? String ?? "") { activeRunIDs.remove(id) }
                        else { activeRunIDs.insert(id) }
                        guard activeRunIDs.count <= queueLimit + 1 else { fail("MEOWACC reported more active instructions than its queue allows. Reconnect to recover recorded state."); return }
                        sleepAssertion.update(hasWork: exitStatus == nil && !activeRunIDs.isEmpty)
                        runSequence = sequence
                    }
                }
                if ["activity", "activity.batch"].contains(message["type"] as? String ?? "") {
                    guard let payload = message["payload"] as? [String: Any], message["run"] is String,
                          let values = message["type"] as? String == "activity.batch" ? payload["activities"] as? [[String: Any]] : [payload],
                          values.count <= WalkthroughProjection.limit, values.allSatisfy({ WalkthroughActivity($0) != nil }) else {
                        fail("MEOWACC sent invalid activity. Reconnect to recover recorded state."); return
                    }
                }
                if message["type"] as? String == "models.changed" {
                    guard let payload = message["payload"] as? [String: Any], WorkspaceModelCatalog(payload) != nil else { self.fail("MEOWACC sent invalid model settings. Reconnect to recover the current selection."); return }
                }
                if message["type"] as? String == "project.state" {
                    guard let payload = message["payload"] as? [String: Any], self.validResult(payload, for: "project.status"), payload["revision"] is NSNumber else { self.fail("MEOWACC sent an invalid app state. Reconnect to check its status."); return }
                }
                if message["type"] as? String == "desktop.exec", let payload = message["payload"] as? [String: Any] {
                    let reqId = payload["requestId"] as? String ?? ""
                    let started = Date()
                    if let handler = self.onDesktopExec {
                        handler(payload) { [weak self] reply in
                            let elapsedMs = Int(Date().timeIntervalSince(started) * 1000)
                            let ok = reply["ok"] as? Bool ?? true
                            let outPayload = (reply["payload"] as? [String: Any]) ?? reply
                            let err = reply["error"] as? String
                            let app = reply["observedApp"] as? String ?? (outPayload["app"] as? String)
                            let win = reply["observedWindow"] as? String ?? (outPayload["windowTitle"] as? String)
                            self?.sendDesktopResult(requestId: reqId, ok: ok, payload: outPayload, error: err, durationMs: elapsedMs, observedApp: app, observedWindow: win)
                        }
                    } else {
                        self.sendDesktopResult(requestId: reqId, ok: false, error: "overlay_desktop_driver_not_attached")
                    }
                    continue
                }
                if message["type"] as? String == "auth.browserUrl",
                   let payload = message["payload"] as? [String: Any],
                   let raw = payload["url"] as? String {
                    if let url = Self.validatedAuthorizationURL(raw) {
                        self.emitBrowserAuthURL(url)
                    } else {
                        self.emitNotice("Blocked unsupported OAuth sign-in URL returned by runtime.")
                    }
                }
                if message["type"] as? String == "project.tasks_updated" {
                    guard let payload = message["payload"] as? [String: Any], let revision = payload["revision"], Self.validSequence(revision) else { self.fail("MEOWACC sent an invalid task update. Reconnect to refresh the task board."); return }
                }
                self.emitEvent(message)
            } else if message["kind"] as? String == "protocol.error" { self.fail("MEOWACC reported a protocol error. Reinstall a matching app and runtime pair.") }
        }
    }
    private static func validSequence(_ value: Any) -> Bool {
        guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID(),
              let integer = value as? Int, (0...9_007_199_254_740_991).contains(integer) else { return false }
        return true
    }
    private func validRun(_ run: [String: Any]) -> Bool {
        guard let id = run["id"] as? String, !id.isEmpty, id.utf8.count <= 128, run["text"] is String, run["session"] as? String == session,
              let state = run["state"] as? String, ["queued", "running", "awaiting_approval", "cancelling", "completed", "failed", "cancelled", "timed_out", "interrupted"].contains(state),
              run["createdAt"] is NSNumber else { return false }
        if state == "awaiting_approval" {
            guard let approval = run["approval"] as? [String: Any], approval["operation"] is String, approval["tool"] is String, approval["args"] is String, approval["scope"] is String else { return false }
        }
        for key in ["createdAt", "startedAt", "finishedAt"] where run[key] != nil && !(run[key] is NSNull) {
            guard let timestamp = run[key] as? Double, timestamp.isFinite, (0...9_007_199_254_740_991).contains(timestamp) else { return false }
        }
        if let activities = run["activities"] { guard let values = activities as? [[String: Any]], values.count <= WalkthroughProjection.limit else { return false } }
        return true
    }
    private func validResult(_ result: [String: Any], for method: String) -> Bool {
        switch method {
        case "models.list", "models.select": return WorkspaceModelCatalog(result) != nil
        case "models.discover": return WorkspaceModelDiscovery(result) != nil
        case "task.submit": return result["accepted"] as? Bool == true && (result["run"] as? [String: Any]).map(validRun) == true
        case "task.lookup":
            guard let found = result["found"] as? Bool else { return false }
            return !found || (result["run"] as? [String: Any]).map(validRun) == true
        case "command.actionsList":
            guard let actions = result["actions"] as? [[String: Any]], actions.count <= 100, let total = result["total"] as? Int, total >= actions.count, result["truncated"] as? Bool == (total > actions.count) else { return false }
            return actions.allSatisfy { ($0["actionId"] as? String).map { !$0.isEmpty && $0.utf8.count <= 256 } == true && ($0["commandFingerprint"] as? String).map { $0.count == 64 && $0.allSatisfy(\.isHexDigit) } == true && ["running", "unconfirmed"].contains($0["status"] as? String ?? "") && $0["updatedAt"] is NSNumber && $0["ownerActive"] is Bool }
        case "command.actionReconcile": return result["reconciled"] as? Bool == true && result["actionId"] is String && ["completed", "failed"].contains(result["outcome"] as? String ?? "")
        case "snapshot", "history.list":
            guard let runs = result["runs"] as? [[String: Any]], runs.count <= 64, runs.allSatisfy(validRun),
                  Set(runs.compactMap { $0["id"] as? String }).count == runs.count else { return false }
            if method == "snapshot" {
                if let sequence = result["seq"], !Self.validSequence(sequence) { return false }
                guard runs.filter({ !WalkthroughProjection.terminal.contains($0["state"] as? String ?? "") }).count <= queueLimit + 1 else { return false }
            }
            return true
        case "task.cancel", "task.cancelAll": return result["requested"] as? Bool == true
        case "task.edit": return result["updated"] as? Bool == true && (result["run"] as? [String: Any]).map(validRun) == true
        case "history.read": return (result["run"] as? [String: Any]).map(validRun) == true && result["outputAvailable"] is Bool
        case "activity.list": return result["run"] is String && (result["activities"] as? [[String: Any]]).map { $0.count <= WalkthroughProjection.limit && $0.allSatisfy { WalkthroughActivity($0) != nil } } == true && result["activitySequence"] is NSNumber && result["activityCount"] is NSNumber
        case "conversation.create", "conversation.select", "conversation.delete", "checkpoint.restore": return (result["conversation"] as? String).map { !$0.isEmpty && $0.utf8.count <= 128 } == true
        case "checkpoint.list": return result["checkpoints"] is [[String: Any]] && result["more"] is Bool
        case "checkpoint.preview": return result["token"] is String && result["changes"] is [[String: Any]] && result["total"] is NSNumber
        case "project.discover": return result["targets"] is [[String: Any]]
        case "project.tasks.list": return ProjectTaskSnapshot(result) != nil
        case "project.tasks.move": return result["updated"] as? Bool == true && result["revision"].map(Self.validSequence) == true
        case "project.status", "project.start", "project.stop", "project.healing", "project.clearOutput": return ["idle", "running", "stopping", "stopped", "completed", "failed"].contains(result["state"] as? String ?? "") && result["output"] is String
        case "files.search": return result["entries"] is [[String: Any]] && result["matched"] is NSNumber && result["more"] is Bool && result["scanLimited"] is Bool && ["git", "workspace"].contains(result["scope"] as? String ?? "")
        case "approval.resolve": return result["resolved"] as? Bool == true
        case "context.compact": return result["conversation"] is String && result["compacted"] is Bool && ["before", "after", "inputTokens", "outputTokens"].allSatisfy { result[$0] is NSNumber }
        case "side.query": return (result["conversation"] as? String).map { !$0.isEmpty && $0.utf8.count <= 128 } == true && (result["response"] as? String).map { !$0.isEmpty && $0.utf8.count <= 64 * 1024 } == true && result["contextLimited"] is Bool
        case "workspace.branch": return (result["branch"] as? String).map { !$0.isEmpty && $0.utf8.count <= 4105 && ($0 == "unversioned" || $0.hasPrefix("branch:") || $0.hasPrefix("detached:")) } == true
        case "files.readBinary": return result["data"] is String && result["revision"] is String && result["offset"] is NSNumber && result["nextOffset"] is NSNumber && result["size"] is NSNumber && result["more"] is Bool
        case "files.read", "artifact.read", "changes.read", "context.history": return result["text"] is String && result["revision"] is String && result["nextOffset"] is NSNumber && result["size"] is NSNumber
        case "files.list", "changes.list": return result["entries"] is [[String: Any]]
        case "agentSwarm.form", "agentSwarm.formResume":
            guard result["objective"] is String, ["completed", "deferred", "partial_failure"].contains(result["status"] as? String ?? ""), let reports = result["reports"] as? [[String: Any]], reports.count <= 8 else { return false }
            return reports.allSatisfy { ($0["id"] as? String).map { !$0.isEmpty && $0.utf8.count <= 64 } == true && ["completed", "failed", "skipped", "deferred"].contains($0["status"] as? String ?? "") }
        case "agentSwarm.formReconcile": return result["id"] is String && result["status"] as? String == "deferred" && result["reconciledAt"] is NSNumber
        case "agentSwarm.formStatus": return result["status"] is String && (result["id"] == nil || result["id"] is String)
        case "agentSwarm.formHistory": return (result["formations"] as? [[String: Any]]).map { $0.count <= 50 && $0.allSatisfy { ($0["id"] as? String) != nil && ($0["status"] as? String) != nil } } == true
        case "agentSwarm.formStream": return result["formationId"] is String && result["specialistId"] is String && result["childSessionId"] is String && result["messageCount"] is NSNumber && result["excerpt"] is String
        case "agentSwarm.classify": return result["intent"] is String && result["strategy"] is String && result["complexity"] is NSNumber && (result["assignments"] as? [[String: Any]]).map { !$0.isEmpty && $0.count <= 8 } == true
        case "task.deferStatus": return result["enabled"] is Bool && result["deferred"] is Bool && result["queued"] is NSNumber
        case "agentSwarm.settings": return result["enabled"] is Bool && result["criticalCompletionReview"] is Bool && result["hierarchicalDefer"] is Bool && result["legion"] is Bool && result["maxSpecialists"] is NSNumber
        case "profile.list": return result["activeProfile"] is [String: Any] && result["profiles"] is [[String: Any]]
        case "profile.get": return result["id"] is String && result["methodology"] is String
        case "profile.set": return result["activeProfile"] is [String: Any]
        case "ci_gate.run": return result["passed"] is Bool && result["gate"] is String && result["summary"] is String
        case "joy.check": return result["passed"] is Bool && result["summary"] is [String: Any] && result["text"] is String
        case "joy.docsCheck": return result["report"] is [String: Any] && result["text"] is String
        case "joy.doctor": return result["report"] is [String: Any] && result["text"] is String
        case "joy.init": return result["report"] is [String: Any] && result["text"] is String
        case "joy.trust": return result["text"] is String || result["report"] is [String: Any] || result["review"] is [String: Any] || result["diff"] is [String: Any] || result["rules"] is [[String: Any]] || result["ledger"] != nil || result["verification"] is [String: Any] || result["decision"] is [String: Any]
        case "joy.visual": return result["text"] is String && (result["plan"] is [String: Any] || result["report"] is [String: Any])
        case "joy.skills": return result["text"] is String && (result["skills"] is [[String: Any]] || result["skill"] is [String: Any] || result["report"] is [String: Any])
        case "joy.explain": return result["code"] is String && result["text"] is String
        case "joy.heal": return result["dryRun"] is Bool && result["text"] is String
        case "joy.arch": return result["text"] is String || result["baselines"] is [Any] || result["decision"] is [String: Any]
        case "joy.sweep": return result["text"] is String || result["history"] is [String: Any]
        default: return true
        }
    }
    private func fail(_ message: String) {
        let wasOpen = !closed
        isReady = false
        snapshotCompletions.removeAll(); snapshotPending = false
        activeRunIDs.removeAll()
        if failure == nil {
            let reason = lastDiagnosticTail.trimmingCharacters(in: .whitespacesAndNewlines)
            failure = (!reason.isEmpty && !message.contains(reason.prefix(24)))
                ? "\(message) (\(String(reason.suffix(240))))"
                : message
        }
        closeTransport()
        if wasOpen { emitConnection(failure ?? message) }
        let waiting = callbacks; callbacks.removeAll()
        for pending in waiting.values {
            pending.completion(.failure(RuntimeFailure(message: failure ?? message, acceptanceUnknown: pending.method == "task.submit")))
        }
        notifyExitIfClosed()
    }
    private func notifyExitIfClosed() {
        guard closed, exitStatus != nil, !exitNotified else { return }
        if let reservation = historyReservation {
            BroccoliGitAdmission.finish(reservation, chargedBytes: historyCharge, cleanExit: exitStatus == 0)
            historyReservation = nil
        }
        exitNotified = true; emitExit()
    }
    func closeInput() {
        guard !closed else { return }
        // An intentional pipe close has the same readiness and callback boundary
        // as a transport failure; waiting for process exit leaves stale controls.
        fail("Disconnected · Connection closed.")
    }
    private func closeTransport() {
        guard !closed else { return }; closed = true
        deadlineTimer?.cancel(); deadlineTimer = nil
        reader?.stop(); output.fileHandleForReading.readabilityHandler = nil
        try? output.fileHandleForReading.close()
        diagnostic.fileHandleForReading.readabilityHandler = nil
        try? diagnostic.fileHandleForReading.close()
        writer?.close(flags: .stop); writer = nil
        try? input.fileHandleForWriting.close()
    }
    func shutdown() {
        request("shutdown") { [weak self] result in
            guard let self else { return }
            if case .success(let response) = result, response["stopped"] as? Bool == true,
               let retention = response["broccoliRetention"] as? [String: Any],
               let charge = retention["chargedBytes"] as? NSNumber, CFGetTypeID(charge) != CFBooleanGetTypeID(),
               charge.doubleValue == Double(charge.int64Value), retention["durable"] as? Bool == true {
                self.historyCharge = Int(truncating: charge)
            }
            self.closeInput()
        }
    }
    func forceStop() {
        if let child = process, child.isRunning { kill(child.processIdentifier, SIGKILL) }
        closeInput()
    }
    deinit {
        deadlineTimer?.cancel()
        reader?.stop()
        if let reservation = historyReservation {
            BroccoliGitAdmission.finish(reservation, chargedBytes: historyCharge, cleanExit: false)
            historyReservation = nil
        }
        output.fileHandleForReading.readabilityHandler = nil; diagnostic.fileHandleForReading.readabilityHandler = nil
        writer?.close(flags: .stop); try? input.fileHandleForWriting.close()
    }
}
