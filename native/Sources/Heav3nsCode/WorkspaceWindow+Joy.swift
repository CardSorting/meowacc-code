// [LAYER: UI]
import AppKit

extension WorkspaceWindow {
    private func presentJoyInspector(title: String, subtitle: String, body: String) {
        prepareInspection(title: title, file: nil, contextSummary: true)
        pageLabel.stringValue = subtitle
        inspection.font = .monospacedSystemFont(ofSize: 12, weight: .regular)
        inspection.string = body
        inspection.scrollToBeginningOfDocument(nil)
        showingInspector = true
        adapt()
    }

    func runJoyCiGate() {
        guard client.isReady else { return }
        let source = client
        showNotice("Running native MEOW-JOY CI gate…")
        source.request("ci_gate.run", params: [:]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let passed = data["passed"] as? Bool == true
                let theme = data["theme"] as? String ?? "strict"
                let phase = data["phase"] as? String ?? "ci"
                let blocking = data["blockingCount"] as? Int ?? 0
                let advisory = data["advisoryCount"] as? Int ?? 0
                let ms = data["durationMs"] as? Int ?? 0
                let summary = data["summary"] as? String ?? ""
                var meta = ["theme=\(theme)", "phase=\(phase)", "\(blocking) blocking", "\(advisory) advisory"]
                if let stab = data["stabilityScore"] as? Double { meta.append(String(format: "stability=%.1f%%", stab)) }
                if let rot = data["rotIndex"] as? Double { meta.append(String(format: "rot=%.1f%%", rot)) }
                if let docsOk = data["docsCheckPassed"] as? Bool { meta.append("docs=\(docsOk ? "pass" : "fail")") }
                if let ver = data["engineVersion"] as? String, !ver.isEmpty { meta.append("v\(ver)") }
                meta.append("\(ms)ms")
                self.showNotice("MEOW-JOY CI Gate \(passed ? "PASSED" : "FAILED") · \(blocking) blocking · \(advisory) advisory (\(ms)ms)")
                if !passed || !summary.isEmpty {
                    self.presentJoyInspector(
                        title: "MEOW-JOY CI Gate (\(passed ? "PASS" : "FAIL"))",
                        subtitle: meta.joined(separator: " · "),
                        body: summary.isEmpty ? "CI gate passed with 0 blocking violations." : summary
                    )
                }
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyDocsCheck() {
        guard client.isReady else { return }
        let source = client
        showNotice("Running MEOW-JOY Documentation Sovereignty check…")
        source.request("joy.docsCheck", params: [:]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let report = data["report"] as? [String: Any] ?? [:]
                let passed = report["passed"] as? Bool == true
                let files = report["markdownFilesScanned"] as? Int ?? 0
                let links = report["linksChecked"] as? Int ?? 0
                let ms = report["durationMs"] as? Double ?? 0
                let vr = report["visualReadiness"] as? [String: Any] ?? [:]
                let visualReady = vr["visualTriggerReady"] as? Bool == true
                let sweepReady = vr["archiveSweepRecommended"] as? Bool == true
                let text = data["text"] as? String ?? ""
                var flags = [String]()
                if visualReady { flags.append("visual-docs ready") }
                if sweepReady { flags.append("archive sweep ready") }
                let flagSuffix = flags.isEmpty ? "" : " · " + flags.joined(separator: " · ")
                self.showNotice("MEOW-JOY Docs Check \(passed ? "PASSED" : "FAILED") · \(files) docs · \(links) links\(flagSuffix)")
                self.presentJoyInspector(
                    title: "MEOW-JOY Docs Check (\(passed ? "PASS" : "FAIL"))",
                    subtitle: String(format: "%d markdown files · %d links verified · %.1fms%@", files, links, ms, flagSuffix),
                    body: text.isEmpty ? "Documentation Sovereignty verified." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyRotDoctorAudit() {
        guard client.isReady else { return }
        let source = client
        showNotice("Running MEOW-JOY Repo Rot & StabilityDoctor audit…")
        source.request("joy.check", params: ["rot": true, "doctor": true]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let passed = data["passed"] as? Bool == true
                let summary = data["summary"] as? [String: Any] ?? [:]
                let stab = summary["stabilityScore"] as? Double ?? 0
                let rot = summary["rotIndex"] as? Double ?? 0
                let files = summary["totalFiles"] as? Int ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice(String(format: "MEOW-JOY Audit %@ · stability=%.1f%% · rot=%.1f%%", passed ? "PASS" : "FAIL", stab, rot))
                self.presentJoyInspector(
                    title: "MEOW-JOY Repo Rot & Doctor (\(passed ? "PASS" : "FAIL"))",
                    subtitle: String(format: "%d files · stability=%.1f%% · rot=%.1f%%", files, stab, rot),
                    body: text.isEmpty ? "Zero architectural or Repo Rot findings." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyArchBaseline() {
        guard client.isReady else { return }
        let source = client
        showNotice("Building MEOW-JOY Architectural Intelligence baseline…")
        source.request("joy.arch", params: ["action": "baseline"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let text = data["text"] as? String ?? ""
                let transport = data["transport"] as? String ?? "native"
                self.showNotice("MEOW-JOY Architectural Baseline ready.")
                self.presentJoyInspector(
                    title: "MEOW-JOY Architectural Baseline",
                    subtitle: "protocol=meow-joy/v1 · transport=\(transport)",
                    body: text.isEmpty ? "Architectural baseline completed." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyHealPreview() {
        guard client.isReady else { return }
        let source = client
        showNotice("Previewing MEOW-JOY surgical heal (dry-run)…")
        source.request("joy.heal", params: ["headers": true, "rot": true, "dryRun": true]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY surgical heal preview ready (dry-run, no files modified).")
                self.presentJoyInspector(
                    title: "MEOW-JOY Surgical Heal Preview (Dry-Run)",
                    subtitle: "Non-destructive preview · headers + unused JS/TS imports (SPI-112)",
                    body: text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "No header alignments or unused imports needed." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyVisualPlan() {
        guard client.isReady else { return }
        let source = client
        showNotice("Planning versioned MEOW-JOY visual documentation plates…")
        source.request("joy.visual", params: ["action": "plan"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let plan = data["plan"] as? [String: Any] ?? [:]
                let ready = plan["triggerReady"] as? Bool == true
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY Visual Plan \(ready ? "TRIGGER READY" : "UP TO DATE").")
                self.presentJoyInspector(
                    title: "MEOW-JOY Visual Documentation Plan",
                    subtitle: "Show, Less Tell · 4-Tier Fallback Ladder (AI -> SVG -> UI -> Mermaid)",
                    body: text.isEmpty ? "Visual documentation plan completed." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyVisualSweepPreview() {
        guard client.isReady else { return }
        let source = client
        showNotice("Previewing superseded doc/visual archive sweep (dry-run)…")
        source.request("joy.visual", params: ["action": "sweep", "apply": false]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let report = data["report"] as? [String: Any] ?? [:]
                let count = report["candidatesFound"] as? Int ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY Visual Archive Sweep Preview: \(count) superseded candidate(s) (non-destructive).")
                self.presentJoyInspector(
                    title: "MEOW-JOY Archive & Seal Sweep Preview (Dry-Run)",
                    subtitle: "Archives & seals superseded docs/visuals in .meow-joy-archive · NEVER deletes",
                    body: text.isEmpty ? "No superseded docs or visuals found." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyVerifyArchive() {
        guard client.isReady else { return }
        let source = client
        showNotice("Verifying cryptographically sealed doc/visual archives…")
        source.request("joy.visual", params: ["action": "verify_archive"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let report = data["report"] as? [String: Any] ?? [:]
                let passed = report["passed"] as? Bool == true
                let checked = report["bundlesChecked"] as? Int ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY Sealed Archive Verify \(passed ? "OK" : "FAILED") · \(checked) bundle(s)")
                self.presentJoyInspector(
                    title: "MEOW-JOY Sealed Archive Verification (\(passed ? "OK" : "FAILED"))",
                    subtitle: "BLAKE3 file digests · Merkle root · read-only seal integrity",
                    body: text.isEmpty ? "No sealed archive bundles present yet." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoySkillsCatalog() {
        guard client.isReady else { return }
        let source = client
        showNotice("Loading MEOW-JOY bundled skills over meow-joy/v1…")
        source.request("joy.skills", params: ["action": "list"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let count = data["count"] as? Int ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY Skills Catalog loaded (\(count) canonical skill(s)).")
                self.presentJoyInspector(
                    title: "MEOW-JOY Bundled Skills Catalog",
                    subtitle: "Protocol-served over meow-joy/v1 · zero duplicated skill files",
                    body: text.isEmpty ? "No bundled skills advertised." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyDoctor() {
        guard client.isReady else { return }
        let source = client
        showNotice("Running MEOW-JOY 5-pillar Workspace Doctor…")
        source.request("joy.doctor", params: [:]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let report = data["report"] as? [String: Any] ?? [:]
                let verdict = report["verdict"] as? String ?? "UNKNOWN"
                let passed = report["passCount"] as? Int ?? 0
                let warn = report["warnCount"] as? Int ?? 0
                let fail = report["failCount"] as? Int ?? 0
                let ms = report["durationMs"] as? Double ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice(String(format: "MEOW-JOY Doctor: %@ · %d pass, %d warn, %d fail (%.1fms)", verdict, passed, warn, fail, ms))
                self.presentJoyInspector(
                    title: "MEOW-JOY Workspace Doctor (\(verdict))",
                    subtitle: String(format: "%d pass · %d warn · %d fail · %.1fms", passed, warn, fail, ms),
                    body: text.isEmpty ? "Workspace doctor completed." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyTrustScan() {
        guard client.isReady else { return }
        let source = client
        showNotice("Running MEOW-JOY TRUST & INTEGRITY security scan…")
        source.request("joy.trust", params: ["action": "scan", "mode": "full-audit"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let report = data["report"] as? [String: Any] ?? [:]
                let status = report["assuranceStatus"] as? String ?? "QUALIFIED"
                let findings = report["findings"] as? [[String: Any]] ?? []
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY TRUST Scan: \(status) · \(findings.count) signal(s)")
                self.presentJoyInspector(
                    title: "MEOW-JOY TRUST & INTEGRITY Scan (\(status))",
                    subtitle: "Evidence-first security & supply-chain audit · \(findings.count) finding(s)",
                    body: text.isEmpty ? "TRUST & INTEGRITY scan completed with 0 findings." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyTrustZenithReview() {
        guard client.isReady else { return }
        let source = client
        showNotice("Running MEOW-JOY TRUST §43 Zenith Review…")
        source.request("joy.trust", params: ["action": "zenith-review"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let review = data["review"] as? [String: Any] ?? [:]
                let verdict = review["verdict"] as? String ?? "UNKNOWN"
                let blocking = review["blockingCount"] as? Int ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY TRUST §43 Zenith Review: \(verdict) · \(blocking) blocking")
                self.presentJoyInspector(
                    title: "MEOW-JOY TRUST §43 Zenith Review (\(verdict))",
                    subtitle: "8-point adversarial closure gate · \(blocking) blocking item(s)",
                    body: text.isEmpty ? "Zenith Review completed." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyTrustReport() {
        guard client.isReady else { return }
        let source = client
        showNotice("Generating MEOW-JOY TRUST Executive Assurance Report…")
        source.request("joy.trust", params: ["action": "report", "audience": "executive"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let status = data["assuranceStatus"] as? String ?? "QUALIFIED"
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY TRUST Executive Assurance Report ready (\(status)).")
                self.presentJoyInspector(
                    title: "MEOW-JOY TRUST Assurance Report (\(status))",
                    subtitle: "Zenith Edition · Executive Assurance Deliverable (§39)",
                    body: text.isEmpty ? "Executive assurance report generated." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyTrustDiff() {
        guard client.isReady else { return }
        let source = client
        showNotice("Computing MEOW-JOY TRUST security drift & §42 triggers…")
        source.request("joy.trust", params: ["action": "diff"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let diff = data["diff"] as? [String: Any] ?? [:]
                let newCount = (diff["newFindings"] as? [Any])?.count ?? 0
                let regressed = (diff["regressedFindings"] as? [Any])?.count ?? 0
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY TRUST Drift: \(newCount) new · \(regressed) regressed")
                self.presentJoyInspector(
                    title: "MEOW-JOY TRUST Security Drift & §42 Triggers",
                    subtitle: "new=\(newCount) · regressed=\(regressed) · BLAKE3 ledger baseline comparison",
                    body: text.isEmpty ? "No drift detected against saved TRUST ledger." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }

    func runJoyArchRemediate() {
        guard client.isReady else { return }
        let source = client
        showNotice("Generating MEOW-JOY Architectural Remediation proposals…")
        source.request("joy.arch", params: ["action": "remediate"]) { [weak self, weak source] result in
            guard let self, let source, self.client === source, !self.closing else { return }
            switch result {
            case .success(let data):
                let text = data["text"] as? String ?? ""
                self.showNotice("MEOW-JOY Architectural Remediation proposals ready.")
                self.presentJoyInspector(
                    title: "MEOW-JOY Architectural Remediation Proposals",
                    subtitle: "Complexity outliers · unbounded state · boundary violations · symbol-scoped",
                    body: text.isEmpty ? "No architectural remediation proposals." : text
                )
            case .failure(let err):
                self.showNotice(err.localizedDescription)
            }
        }
    }
}
