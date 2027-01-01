// [LAYER: UI]
import AppKit
import Foundation

/// High-clarity diagnostic & recovery card displayed inside `OverlayHUDContentView` whenever
/// the runtime is slow to start, disconnected, or a provider fails due to quota/rate-limit/auth.
final class OverlayAlertBannerView: NSView {
    var onRestartRuntime: (() -> Void)?
    var onSwitchFallback: (() -> Void)?
    var onOpenSettings: (() -> Void)?
    var onRetryLastPrompt: (() -> Void)?
    var onCopyDiagnostics: (() -> Void)?
    var onDismiss: (() -> Void)?

    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let routeBadgeLabel = NSTextField(labelWithString: "")
    private let detailLabel = NSTextField(wrappingLabelWithString: "")
    private let remediationLabel = NSTextField(wrappingLabelWithString: "")

    private let switchFallbackButton = NSButton(title: "Switch Provider", target: nil, action: nil)
    private let restartButton = NSButton(title: "Restart Runtime", target: nil, action: nil)
    private let openSettingsButton = NSButton(title: "Open Settings", target: nil, action: nil)
    private let retryButton = NSButton(title: "Retry", target: nil, action: nil)
    private let copyDiagButton = NSButton(title: "Copy Diagnostics", target: nil, action: nil)
    private let dismissButton = NSButton()

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        buildLayout()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) not supported") }

    private func buildLayout() {
        wantsLayer = true
        layer?.cornerRadius = 10
        layer?.borderWidth = 1
        isHidden = true

        iconView.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: 15),
            iconView.heightAnchor.constraint(equalToConstant: 15)
        ])

        titleLabel.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        titleLabel.lineBreakMode = .byTruncatingTail

        routeBadgeLabel.font = NSFont.monospacedSystemFont(ofSize: 10, weight: .medium)
        routeBadgeLabel.textColor = .secondaryLabelColor
        routeBadgeLabel.wantsLayer = true
        routeBadgeLabel.layer?.cornerRadius = 4
        routeBadgeLabel.layer?.backgroundColor = NSColor.labelColor.withAlphaComponent(0.08).cgColor

        dismissButton.isBordered = false
        dismissButton.image = NSImage(systemSymbolName: "xmark.circle.fill", accessibilityDescription: "Dismiss alert")
        dismissButton.contentTintColor = .secondaryLabelColor
        dismissButton.target = self
        dismissButton.action = #selector(handleDismiss)

        let headerSpacer = NSView()
        headerSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let headerRow = NSStackView(views: [iconView, titleLabel, routeBadgeLabel, headerSpacer, dismissButton])
        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.spacing = 6

        detailLabel.font = NSFont.systemFont(ofSize: 11)
        detailLabel.textColor = .labelColor.withAlphaComponent(0.9)
        detailLabel.maximumNumberOfLines = 3

        remediationLabel.font = NSFont.systemFont(ofSize: 10.5)
        remediationLabel.textColor = .secondaryLabelColor
        remediationLabel.maximumNumberOfLines = 2

        switchFallbackButton.bezelStyle = .rounded
        switchFallbackButton.controlSize = .small
        switchFallbackButton.contentTintColor = .controlAccentColor
        switchFallbackButton.target = self
        switchFallbackButton.action = #selector(handleSwitchFallback)

        restartButton.bezelStyle = .rounded
        restartButton.controlSize = .small
        restartButton.contentTintColor = .controlAccentColor
        restartButton.target = self
        restartButton.action = #selector(handleRestart)

        openSettingsButton.bezelStyle = .rounded
        openSettingsButton.controlSize = .small
        openSettingsButton.target = self
        openSettingsButton.action = #selector(handleOpenSettings)

        retryButton.bezelStyle = .rounded
        retryButton.controlSize = .small
        retryButton.target = self
        retryButton.action = #selector(handleRetry)

        copyDiagButton.bezelStyle = .rounded
        copyDiagButton.controlSize = .small
        copyDiagButton.target = self
        copyDiagButton.action = #selector(handleCopyDiagnostics)

        let actionRow = NSStackView(views: [switchFallbackButton, restartButton, retryButton, openSettingsButton, copyDiagButton, NSView()])
        actionRow.orientation = .horizontal
        actionRow.alignment = .centerY
        actionRow.spacing = 6

        let stack = NSStackView(views: [headerRow, detailLabel, remediationLabel, actionRow])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 4
        stack.edgeInsets = NSEdgeInsets(top: 8, left: 10, bottom: 8, right: 10)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            headerRow.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -20),
            detailLabel.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -20),
            remediationLabel.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -20),
            actionRow.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -20)
        ])
    }

    func apply(state: OverlayStateStore) {
        guard let alert = state.effectiveDisplayAlert else {
            isHidden = true
            return
        }
        isHidden = false

        let tint: NSColor
        let symbol: String
        switch alert.severity {
        case .starting:
            tint = .controlAccentColor
            symbol = "hourglass"
        case .warning:
            tint = .systemOrange
            symbol = "exclamationmark.triangle.fill"
        case .error:
            tint = .systemRed
            symbol = alert.kind == .quotaExhausted ? "creditcard.trianglebadge.exclamationmark" : "bolt.slash.fill"
        }
        layer?.backgroundColor = tint.withAlphaComponent(0.11).cgColor
        layer?.borderColor = tint.withAlphaComponent(0.38).cgColor
        iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: alert.title)
        iconView.contentTintColor = tint

        titleLabel.stringValue = alert.title
        titleLabel.textColor = .labelColor

        if let p = alert.providerLabel ?? alert.providerId, !p.isEmpty {
            let modelSuffix = alert.modelId.map { " · \($0)" } ?? ""
            routeBadgeLabel.stringValue = " \(p)\(modelSuffix) "
            routeBadgeLabel.isHidden = false
        } else {
            routeBadgeLabel.isHidden = true
        }

        detailLabel.stringValue = alert.detail
        detailLabel.isHidden = alert.detail.isEmpty
        remediationLabel.stringValue = alert.remediation
        remediationLabel.isHidden = alert.remediation.isEmpty

        let isRuntimeIssue = alert.kind == .runtimeStarting || alert.kind == .runtimeDisconnected
        restartButton.isHidden = !isRuntimeIssue
        copyDiagButton.isHidden = !isRuntimeIssue && alert.kind != .providerError

        if let fbLabel = alert.recommendedFallbackLabel, !isRuntimeIssue {
            let prefix = alert.failedPrompt != nil ? "Switch to \(fbLabel) & Retry" : "Switch to \(fbLabel)"
            switchFallbackButton.title = prefix
            switchFallbackButton.isHidden = false
        } else {
            switchFallbackButton.isHidden = true
        }

        openSettingsButton.isHidden = isRuntimeIssue
        retryButton.isHidden = isRuntimeIssue || !alert.canRetry || (alert.failedPrompt?.isEmpty ?? true)
        dismissButton.isHidden = alert.kind == .runtimeStarting || alert.kind == .runtimeDisconnected
    }

    @objc private func handleSwitchFallback() { onSwitchFallback?() }
    @objc private func handleRestart() { onRestartRuntime?() }
    @objc private func handleOpenSettings() { onOpenSettings?() }
    @objc private func handleRetry() { onRetryLastPrompt?() }
    @objc private func handleCopyDiagnostics() { onCopyDiagnostics?() }
    @objc private func handleDismiss() { onDismiss?() }

    func dispose() {
        onRestartRuntime = nil
        onSwitchFallback = nil
        onOpenSettings = nil
        onRetryLastPrompt = nil
        onCopyDiagnostics = nil
        onDismiss = nil
    }
}
