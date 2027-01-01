// [LAYER: UI]
import Foundation

extension OverlayCoordinator {
    func refreshQueueOverview() {
        runtime.request("queue.overview") { [weak self] res in
            if case .success(let payload) = res {
                self?.state.setQueueOverview(from: payload)
            }
        }
        refreshResilienceOverview()
        refreshCuaContext()
    }

    func refreshCuaContext() {
        runtime.request("cua.context") { [weak self] res in
            if case .success(let payload) = res {
                let formatted = OverlayStateStore.formatCuaSessionSummary(from: payload)
                self?.state.setCuaSessionSummary(formatted)
            }
        }
    }

    func refreshResilienceOverview() {
        runtime.request("resilience.overview") { [weak self] res in
            if case .success(let payload) = res {
                self?.state.setResilienceOverview(from: payload)
            }
        }
    }

    func runQueueAction(_ op: String) {
        if op == "cuaContext" {
            refreshCuaContext()
            state.recordAudit(category: "cua", message: "Refreshed unified CUA Session Context packet")
            return
        }
        if op == "cuaReconcile" {
            runtime.request("cua.reconcile", params: ["forceAbort": false]) { [weak self] res in
                guard let self else { return }
                if case .success(let payload) = res {
                    let summary = OverlayStateStore.formatCuaSessionSummary(from: payload)
                    self.state.setCuaSessionSummary(summary)
                    self.state.recordAudit(category: "cua", message: "Reconciled CUA knowledge: \(summary)")
                }
            }
            return
        }
        if op == "cuaFinalize" {
            runtime.request("cua.finalize", params: ["summary": "Operator finalized CUA session"]) { [weak self] res in
                guard let self else { return }
                if case .success(let payload) = res {
                    let summary = OverlayStateStore.formatCuaSessionSummary(from: payload)
                    self.state.setCuaSessionSummary(summary)
                    self.state.recordAudit(category: "cua", message: "Finalized CUA session: \(summary)")
                    self.state.appendTranscript(isUser: false, text: "Finalized: \(summary)")
                }
            }
            return
        }
        if op == "toggleDrain" {
            let currentlyDraining = state.resilienceSummary.contains("Mode:DRAINING")
                || state.resilienceSummary.contains("Mode:MAINTENANCE")
            let nextMode = currentlyDraining ? "active" : "draining"
            runtime.request(
                "lifecycle.transition",
                params: ["mode": nextMode, "actor": "hud_operator", "reason": "hud_toggle"]
            ) { [weak self] res in
                guard let self else { return }
                if case .success = res {
                    self.state.recordAudit(category: "lifecycle", message: "Lifecycle mode -> \(nextMode.uppercased()) (flush-before-mark OK)")
                    self.refreshResilienceOverview()
                }
            }
            return
        }
        if op == "scrubDr" {
            runtime.request("dr.scrub", params: [:]) { [weak self] res in
                guard let self else { return }
                if case .success(let payload) = res {
                    let scanned = (payload["scannedFiles"] as? NSNumber)?.intValue ?? 0
                    let quarantined = (payload["quarantinedFiles"] as? NSNumber)?.intValue ?? 0
                    let swept = (payload["sweptTmpFiles"] as? NSNumber)?.intValue ?? 0
                    self.state.recordAudit(
                        category: "dr",
                        message: "DR scrub: \(scanned) scanned, \(quarantined) quarantined, \(swept) tmp swept"
                    )
                    self.refreshResilienceOverview()
                }
            }
            return
        }
        if op == "auditJournal" {
            runtime.request("journal.audit", params: [:]) { [weak self] res in
                guard let self else { return }
                if case .success(let payload) = res {
                    let valid = (payload["validEventFrames"] as? NSNumber)?.intValue ?? 0
                    let corrupt = (payload["corruptFrameOffsets"] as? [Any])?.count ?? 0
                    self.state.recordAudit(
                        category: "journal",
                        message: "CRC32 WAL audit: \(valid) valid frames, \(corrupt) corrupt offsets"
                    )
                    self.refreshResilienceOverview()
                }
            }
            return
        }
        if op == "obsFeed" {
            runtime.request("obs.summary", params: [:]) { [weak self] res in
                guard let self else { return }
                if case .success(let payload) = res {
                    let total = (payload["totalEmitted"] as? NSNumber)?.intValue ?? 0
                    let warns = (payload["warnCount"] as? NSNumber)?.intValue ?? 0
                    let errs = (payload["errorCount"] as? NSNumber)?.intValue ?? 0
                    self.state.recordAudit(
                        category: "obs",
                        message: "ObservabilityHub: \(total) emitted (\(warns) warn, \(errs) err)"
                    )
                    self.refreshResilienceOverview()
                }
            }
            return
        }

        let method: String
        let params: [String: Any]
        switch op {
        case "audit":
            method = "queue.audit"
            params = [:]
        case "retryFailed":
            method = "queue.retryFailed"
            params = ["limit": 100]
        case "prune":
            method = "queue.prune"
            params = ["batchSize": 500]
        default:
            method = "queue.overview"
            params = [:]
        }
        runtime.request(method, params: params) { [weak self] res in
            guard let self else { return }
            if case .success = res {
                self.state.recordAudit(category: "queue", message: "\(method) completed")
                self.refreshQueueOverview()
            }
        }
    }
}
