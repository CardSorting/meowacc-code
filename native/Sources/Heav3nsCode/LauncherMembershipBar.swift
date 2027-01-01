// [LAYER: UI]
import AppKit

/// Builds the Operational Home membership, workspace switcher, advisory FinOps, and plan-action strip.
/// Keeps plan visibility and 1-click upgrade/billing management front-and-center while preserving
/// strict <800-line modularity in `LauncherWindow`.
enum LauncherMembershipBar {
    @MainActor
    static func build(
        status: MeowAccStatus,
        teamSwitcher: NSPopUpButton,
        onOpenBilling: @escaping () -> Void,
        onRefreshEntitlement: @escaping () -> Void
    ) -> NSBox {
        let perms = status.effectivePermissions

        // Row 1: Open Access badge + optional multi-workspace switcher + refresh + Account link
        let badgePill = NSBox()
        badgePill.boxType = .custom
        badgePill.cornerRadius = 6
        badgePill.borderWidth = 1
        badgePill.titlePosition = .noTitle
        badgePill.translatesAutoresizingMaskIntoConstraints = false
        badgePill.fillColor = StudioTheme.warmAccent.withAlphaComponent(0.16)
        badgePill.borderColor = StudioTheme.warmAccent.withAlphaComponent(0.45)
        let badgeLabel = JourneyStyle.label(status.membershipBadgeText, size: 11.5, weight: .semibold, secondary: false)
        badgeLabel.textColor = StudioTheme.warmAccent
        badgeLabel.identifier = .init("ops.membershipBadge")
        badgeLabel.setContentHuggingPriority(.required, for: .horizontal)
        badgePill.addSubview(badgeLabel)
        JourneyStyle.pin(badgeLabel, to: badgePill, inset: 4)
        badgeLabel.leadingAnchor.constraint(equalTo: badgePill.leadingAnchor, constant: 8).isActive = true
        badgeLabel.trailingAnchor.constraint(equalTo: badgePill.trailingAnchor, constant: -8).isActive = true

        let refreshBtn = JourneyButton("", symbol: "arrow.clockwise") { onRefreshEntitlement() }
        refreshBtn.toolTip = "Refresh MEOW/ACC workspace and seat status"
        refreshBtn.identifier = .init("ops.refreshEntitlement")
        refreshBtn.setAccessibilityLabel("Refresh account status")

        let billingBtn: NSButton = JourneyButton("Account…", symbol: "person.crop.circle", action: onOpenBilling)
        billingBtn.identifier = .init("ops.planAction")
        billingBtn.toolTip = "Open your MEOW/ACC account in your browser"

        var topViews: [NSView] = [badgePill]
        if status.workspaces.count > 1 {
            teamSwitcher.removeFromSuperview()
            teamSwitcher.controlSize = .small
            teamSwitcher.identifier = .init("ops.teamSwitcher")
            teamSwitcher.setAccessibilityLabel("Active workspace")
            teamSwitcher.toolTip = "Switch active MEOW/ACC workspace"
            topViews.append(teamSwitcher)
        } else if let orgName = status.orgName?.trimmingCharacters(in: .whitespacesAndNewlines), !orgName.isEmpty {
            let orgLabel = JourneyStyle.label(orgName, size: 12, weight: .medium, secondary: true)
            orgLabel.maximumNumberOfLines = 1
            orgLabel.lineBreakMode = .byTruncatingTail
            topViews.append(orgLabel)
        }
        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        topViews += [spacer, refreshBtn, billingBtn]
        let topRow = JourneyStyle.stack(topViews, vertical: false, spacing: 8)
        topRow.alignment = .centerY

        // Row 2: Structural Telemetry + Advisory Spend Observability (never blocks execution)
        let spendText: String = {
            if let target = status.monthlyBudgetCapUSD, target > 0 {
                let alertTag = status.capBreached ? " · alert threshold reached" : ""
                return String(format: "~$%.2f est. / $%.0f/mo alert%@", status.currentMonthSpendUSD, target, alertTag)
            }
            return String(format: "~$%.2f est. this month", status.currentMonthSpendUSD)
        }()
        let telemetryBadge = JourneyStyle.label(
            "● Structural Telemetry Active · \(status.seatHandle ?? "member") (\((status.seatRole ?? "member").capitalized)) · \(spendText)",
            size: 12,
            weight: .medium,
            secondary: false
        )
        telemetryBadge.textColor = status.capBreached ? .systemOrange : .systemGreen
        telemetryBadge.toolTip = "Estimated API spend is FinOps observability only (based on reported/estimated tokens and public list pricing). Spend alerts never block sessions or restrict execution postures."

        // Row 3: Authoritative permissions summary
        let permissionsLine = JourneyStyle.label(perms.compactSummaryLine, size: 11.5, secondary: true)

        let inner = JourneyStyle.stack([topRow, telemetryBadge, permissionsLine], spacing: 6)
        for v in inner.arrangedSubviews { v.widthAnchor.constraint(equalTo: inner.widthAnchor).isActive = true }

        let card = NSBox()
        card.boxType = .custom
        card.cornerRadius = 8
        card.borderColor = .separatorColor
        card.borderWidth = 1
        card.fillColor = .controlBackgroundColor
        card.titlePosition = .noTitle
        card.identifier = .init("ops.membershipCard")
        card.addSubview(inner)
        JourneyStyle.pin(inner, to: card, inset: 10)
        return card
    }

    /// Installs or replaces a membership card inside a persistent host container so live entitlement
    /// heartbeats update Operational Home in place without tearing down `StudioHomeContainerView`.
    @MainActor
    static func install(_ card: NSBox, in host: NSView) {
        host.subviews.forEach { $0.removeFromSuperview() }
        card.translatesAutoresizingMaskIntoConstraints = false
        host.addSubview(card)
        JourneyStyle.pin(card, to: host, inset: 0)
    }

    @MainActor
    static func formattedOrgSubtitle(for status: MeowAccStatus) -> String {
        let rawOrg = status.orgName?.trimmingCharacters(in: .whitespacesAndNewlines)
        if let rawOrg, !rawOrg.isEmpty, rawOrg.lowercased() != status.planDisplayLabel.lowercased() {
            return "\(rawOrg) · \(status.planDisplayLabel)"
        }
        return status.membershipBadgeText
    }

    /// Builds the MEOW/ACC Account & Plan card rendered inside Settings & Accounts (`LauncherWindow.renderSignIn()`).
    @MainActor
    static func buildAccountSettingsCard(
        status: MeowAccStatus,
        canSignOut: Bool,
        onOpenBilling: @escaping () -> Void,
        onRefreshEntitlement: @escaping () -> Void,
        onSignOut: @escaping () -> Void
    ) -> NSBox {
        let perms = status.effectivePermissions
        let title = JourneyStyle.label("MEOW/ACC Account & Workspace", size: 16, weight: .semibold)
        let badge = JourneyStyle.label(status.membershipBadgeText, size: 12, weight: .semibold, secondary: false)
        badge.textColor = StudioTheme.warmAccent
        badge.identifier = .init("settings.meowaccBadge")
        let header = JourneyStyle.stack([title, NSView(), badge], vertical: false, spacing: 8)

        let who = [
            status.displayName,
            status.orgName,
            status.seatHandle.map { "\($0) (\((status.seatRole ?? "member").capitalized))" },
        ].compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.joined(separator: " · ")
        let identityLabel = JourneyStyle.label(who.isEmpty ? "Signed in to MEOW/ACC" : who, size: 13, secondary: true)
        let permsLabel = JourneyStyle.label(perms.compactSummaryLine, size: 12, secondary: true)

        let planBtn: NSButton = JourneyButton("Manage Account…", symbol: "person.crop.circle", action: onOpenBilling)
        planBtn.identifier = .init("settings.meowaccBilling")

        let refreshBtn = JourneyButton("Refresh Account", symbol: "arrow.clockwise", action: onRefreshEntitlement)
        refreshBtn.identifier = .init("settings.meowaccRefresh")

        let signOutBtn = JourneyButton("Sign Out of MEOW/ACC", symbol: "rectangle.portrait.and.arrow.right", action: onSignOut)
        signOutBtn.identifier = .init("settings.meowaccSignOut")
        signOutBtn.isEnabled = canSignOut

        let actions = JourneyStyle.stack([planBtn, refreshBtn, signOutBtn, NSView()], vertical: false, spacing: 8)
        var rows: [NSView] = [header, identityLabel, permsLabel, actions]
        if !canSignOut {
            rows.append(JourneyStyle.label("Close open workspace windows before signing out of MEOW/ACC.", size: 11.5, secondary: true))
        }
        let inner = JourneyStyle.stack(rows, spacing: 8)
        for v in inner.arrangedSubviews { v.widthAnchor.constraint(equalTo: inner.widthAnchor).isActive = true }

        let card = NSBox()
        card.boxType = .custom
        card.cornerRadius = 10
        card.borderWidth = 1
        card.borderColor = .separatorColor
        card.fillColor = .controlBackgroundColor
        card.titlePosition = .noTitle
        card.identifier = .init("settings.meowaccCard")
        card.addSubview(inner)
        JourneyStyle.pin(inner, to: card, inset: 14)
        return card
    }
}
