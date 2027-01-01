// [LAYER: UI]
import AppKit

extension OverlayHUDContentView {
    /// Interactive 1-click live-service resilience operator controls (JoySwordCloud ADR-0022 & ADR-0023).
    func makeResilienceActionRow() -> NSStackView {
        let label = NSTextField(labelWithString: "Live-Service Ops:")
        label.font = NSFont.systemFont(ofSize: 10.5, weight: .semibold)
        label.textColor = .secondaryLabelColor

        let drainBtn = NSButton(title: "Drain / Active", target: self, action: #selector(handleResilienceToggleDrain))
        drainBtn.bezelStyle = .rounded; drainBtn.controlSize = .mini

        let scrubBtn = NSButton(title: "Scrub DR", target: self, action: #selector(handleResilienceScrubDr))
        scrubBtn.bezelStyle = .rounded; scrubBtn.controlSize = .mini

        let walBtn = NSButton(title: "Audit WAL", target: self, action: #selector(handleResilienceAuditJournal))
        walBtn.bezelStyle = .rounded; walBtn.controlSize = .mini

        let obsBtn = NSButton(title: "Obs Feed", target: self, action: #selector(handleResilienceObsFeed))
        obsBtn.bezelStyle = .rounded; obsBtn.controlSize = .mini

        let reconcileBtn = NSButton(title: "Reconcile", target: self, action: #selector(handleCuaReconcile))
        reconcileBtn.bezelStyle = .rounded; reconcileBtn.controlSize = .mini

        let finalizeBtn = NSButton(title: "Finalize", target: self, action: #selector(handleCuaFinalize))
        finalizeBtn.bezelStyle = .rounded; finalizeBtn.controlSize = .mini

        let row = NSStackView(views: [label, drainBtn, scrubBtn, walBtn, obsBtn, reconcileBtn, finalizeBtn])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = 6
        return row
    }

    @objc func handleResilienceToggleDrain() { onQueueAction?("toggleDrain") }
    @objc func handleResilienceScrubDr() { onQueueAction?("scrubDr") }
    @objc func handleResilienceAuditJournal() { onQueueAction?("auditJournal") }
    @objc func handleResilienceObsFeed() { onQueueAction?("obsFeed") }
    @objc func handleCuaReconcile() { onQueueAction?("cuaReconcile") }
    @objc func handleCuaFinalize() { onQueueAction?("cuaFinalize") }
}
