// [LAYER: UI]
import AppKit

/// Linear Cycles / GitHub Milestones-inspired visual Auto-Rolling Phase Stepper,
/// Milestone Checklist, Context Ledger Utilization Meter, and 1-click Gate Controls (`G65`, `G66`).
final class HomePhaseStepperView: NSView {
    var onVerifyPhaseGate: ((Bool) -> Void)?

    private let headerLabel = StudioTheme.label("AUTO-ROLLING PROJECT PHASES & CONTEXT LEDGER", size: 10.5, weight: .semibold, color: StudioTheme.warmAccent)
    private let phasesRow = NSStackView()
    private let milestonesLabel = StudioTheme.label("Milestones: standby — launches with 4-phase Sovereign Roadmap", size: 11.5, color: StudioTheme.secondaryText)
    private let contextLabel = StudioTheme.label("Context Ledger: 0k / 64k tok (0%) · Auto-Roll ON", size: 11.5, weight: .medium, color: StudioTheme.mintStatus)
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private var progressFillWidth: NSLayoutConstraint?
    private var verifyBtn: StudioActionButton!
    private var retryBtn: StudioActionButton!

    override init(frame: NSRect) {
        super.init(frame: frame)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = StudioTheme.cardBackground.cgColor
        layer?.cornerRadius = 10
        layer?.borderColor = StudioTheme.hairlineBorder.cgColor
        layer?.borderWidth = 1
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    private func buildLayout() {
        verifyBtn = StudioTheme.pillButton("Verify & Roll →", symbol: "checkmark.seal.fill", fill: StudioTheme.elevatedSurface, textColor: StudioTheme.mintStatus) { [weak self] in
            self?.onVerifyPhaseGate?(true)
        }
        retryBtn = StudioTheme.pillButton("Retry Pass", symbol: "arrow.counterclockwise", fill: .clear, textColor: StudioTheme.amberLock) { [weak self] in
            self?.onVerifyPhaseGate?(false)
        }
        let topRow = JourneyStyle.stack([headerLabel, NSView(), retryBtn, verifyBtn], vertical: false, spacing: 8)

        phasesRow.orientation = .horizontal
        phasesRow.alignment = .centerY
        phasesRow.spacing = 8
        phasesRow.translatesAutoresizingMaskIntoConstraints = false

        progressTrack.wantsLayer = true
        progressTrack.layer?.backgroundColor = StudioTheme.elevatedSurface.cgColor
        progressTrack.layer?.cornerRadius = 3
        progressTrack.translatesAutoresizingMaskIntoConstraints = false
        progressTrack.heightAnchor.constraint(equalToConstant: 6).isActive = true

        progressFill.wantsLayer = true
        progressFill.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
        progressFill.layer?.cornerRadius = 3
        progressFill.translatesAutoresizingMaskIntoConstraints = false
        progressTrack.addSubview(progressFill)
        let fillWidth = progressFill.widthAnchor.constraint(equalTo: progressTrack.widthAnchor, multiplier: 0.01)
        progressFillWidth = fillWidth
        NSLayoutConstraint.activate([
            progressFill.leadingAnchor.constraint(equalTo: progressTrack.leadingAnchor),
            progressFill.topAnchor.constraint(equalTo: progressTrack.topAnchor),
            progressFill.bottomAnchor.constraint(equalTo: progressTrack.bottomAnchor),
            fillWidth
        ])

        let stack = JourneyStyle.stack([topRow, phasesRow, milestonesLabel, contextLabel, progressTrack], spacing: 6)
        addSubview(stack)
        JourneyStyle.pin(stack, to: self, inset: 10)
        for v in stack.arrangedSubviews {
            v.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        }
    }

    func apply(autopilot: StudioAutopilotSnapshot) {
        phasesRow.arrangedSubviews.forEach { phasesRow.removeArrangedSubview($0); $0.removeFromSuperview() }

        guard let mission = autopilot.activeMission, let plan = mission.phasePlan, !plan.phases.isEmpty else {
            milestonesLabel.stringValue = "Milestones: standby — every new MAJO project auto-provisions 4 Diátaxis phases."
            contextLabel.stringValue = "Context Ledger: 0k / 64k tok · Auto-Roll armed · PROJECT_ROADMAP.md synced"
            contextLabel.textColor = StudioTheme.secondaryText
            setFill(fraction: 0.01, color: StudioTheme.secondaryText)
            verifyBtn.isHidden = true
            retryBtn.isHidden = true
            return
        }

        let hasActivePhase = plan.phases.contains { $0.status == "active" || $0.status == "verifying" }
        verifyBtn.isHidden = !hasActivePhase
        retryBtn.isHidden = !hasActivePhase

        for phase in plan.phases {
            let (glyph, tint): (String, NSColor) = switch phase.status {
            case "passed": ("✓", StudioTheme.mintStatus)
            case "active", "verifying": ("●", StudioTheme.warmAccent)
            case "failed": ("!", StudioTheme.coralDanger)
            default: ("○", StudioTheme.secondaryText)
            }
            let pill = StudioTheme.card(
                fill: (phase.status == "active" || phase.status == "verifying") ? StudioTheme.elevatedSurface : StudioTheme.canvasBackground,
                border: (phase.status == "active" || phase.status == "verifying") ? StudioTheme.warmAccent : StudioTheme.hairlineBorder,
                radius: 7
            )
            let shortTitle = phase.title.replacingOccurrences(of: "Phase \(phase.index) · ", with: "")
            let lbl = StudioTheme.label(
                "\(glyph) P\(phase.index) \(shortTitle.prefix(18)) (\(phase.completedMilestones)/\(phase.milestones.count))",
                size: 11,
                weight: (phase.status == "active" || phase.status == "verifying") ? .semibold : .regular,
                color: tint
            )
            pill.addSubview(lbl)
            JourneyStyle.pin(lbl, to: pill, inset: 6)
            phasesRow.addArrangedSubview(pill)
        }
        phasesRow.addArrangedSubview(NSView())

        if let active = plan.activePhase {
            let msItems = active.milestones.map { ms -> String in
                let icon = switch ms.status {
                case "completed": "✓"
                case "in_progress": "◐"
                case "failed": "✕"
                default: "○"
                }
                let owner = ms.ownerBotId.map { " [\($0)]" } ?? ""
                return "\(icon) \(ms.id) \(ms.title)\(owner)"
            }.joined(separator: "   ·   ")
            milestonesLabel.stringValue = msItems.isEmpty ? "No milestones configured" : msItems

            let budget = max(1, active.contextBudgetTokens)
            let ratio = min(1.0, max(0.02, Double(active.allocatedContextTokens) / Double(budget)))
            let pct = Int((Double(active.allocatedContextTokens) / Double(budget)) * 100.0)
            let meterColor: NSColor = pct >= 90 ? StudioTheme.coralDanger : (pct >= 75 ? StudioTheme.amberLock : StudioTheme.mintStatus)
            let rollTag = plan.autoRollEnabled ? "Auto-Roll ON" : "Manual Gate"
            contextLabel.stringValue = "Context Ledger (\(active.id) · Pass \(max(1, active.passNumber))/\(active.maxPasses)): \(active.allocatedContextTokens / 1000)k / \(budget / 1000)k tok (\(pct)%) · \(rollTag) · \(plan.totalRolls) roll(s)"
            contextLabel.textColor = meterColor
            setFill(fraction: CGFloat(ratio), color: meterColor)
        }
    }

    private func setFill(fraction: CGFloat, color: NSColor) {
        progressFill.layer?.backgroundColor = color.cgColor
        progressFillWidth?.isActive = false
        let next = progressFill.widthAnchor.constraint(equalTo: progressTrack.widthAnchor, multiplier: max(0.01, min(1.0, fraction)))
        progressFillWidth = next
        next.isActive = true
    }

    func dispose() {
        verifyBtn.dispose()
        retryBtn.dispose()
        onVerifyPhaseGate = nil
    }
}
