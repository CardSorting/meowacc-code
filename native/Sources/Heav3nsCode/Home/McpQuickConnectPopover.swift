// [LAYER: UI]
import AppKit
import Foundation

/// Native dark-studio popover for 1-click MCP config copy, live JSON-RPC 2.0 handshake testing,
/// and atomic backup-guarded deployment to Claude Desktop, Cursor, VS Code, Windsurf, and Antigravity.
@MainActor
final class McpQuickConnectViewController: NSViewController {
    private var options: McpLaunchOptions
    private var selectedFormat: McpConfigFormat = .universalJSON
    private var isProbing = false
    private var lastHandshake: McpHandshakeResult?
    private let externalMcpActive: Bool
    var onCopiedSnippet: ((McpConfigFormat) -> Void)?
    var onOptionsChanged: ((McpLaunchOptions) -> Void)?

    private let statusBadge = StudioTheme.label("Ready", size: 11, weight: .semibold, color: StudioTheme.mintStatus)
    private let statusDot = StudioTheme.statusDot(color: StudioTheme.mintStatus, size: 7)
    private var testButton: StudioActionButton!
    private let formatControl = NSSegmentedControl(
        labels: McpConfigFormat.allCases.map(\.shortLabel),
        trackingMode: .selectOne,
        target: nil,
        action: nil
    )
    private var copySnippetButton: StudioActionButton!
    private let formatCaption = StudioTheme.label("", size: 11.5, color: StudioTheme.secondaryText)
    private let snippetTextView = NSTextView()
    private let deploySummaryLabel = StudioTheme.label("", size: 11, color: StudioTheme.secondaryText)
    private let hostsStack = NSStackView()
    private let scopeWorkspaceCheck = NSButton(checkboxWithTitle: "Scope to active folder (--cwd)", target: nil, action: nil)
    private let localOnlyCheck = NSButton(checkboxWithTitle: "Local-only air-gap (--local-only)", target: nil, action: nil)
    private let feedbackBanner = StudioTheme.label("", size: 11.5, weight: .medium, color: StudioTheme.mintStatus)
    private let binaryPathLabel = NSTextField(labelWithString: "")
    private var revealBinaryButton: StudioActionButton!

    private var copyResetTimer: Timer?
    private var hostActionButtons = [StudioActionButton]()

    init(options: McpLaunchOptions, externalMcpActive: Bool = false) {
        self.options = options
        self.externalMcpActive = externalMcpActive
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    override func loadView() {
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 432, height: 500))
        root.wantsLayer = true
        root.layer?.backgroundColor = StudioTheme.cardBackground.cgColor
        self.view = root
        buildUI(in: root)
        refreshAll()
    }

    private func buildUI(in container: NSView) {
        let title = StudioTheme.label("MCP Server", size: 14, weight: .semibold, color: StudioTheme.primaryText)
        let statusPill = JourneyStyle.stack([statusDot, statusBadge], vertical: false, spacing: 6)
        statusPill.alignment = .centerY

        testButton = StudioActionButton(
            title: "Test",
            symbol: "play.fill",
            fill: StudioTheme.elevatedSurface,
            textColor: StudioTheme.primaryText,
            borderColor: StudioTheme.hairlineBorder,
            height: 26
        ) { [weak self] in
            self?.runHandshakeProbe()
        }
        testButton.toolTip = "Spawn heav3ns-micro mcp and verify JSON-RPC 2.0 initialize + tools/list"

        let headerSpacer = NSView()
        headerSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let headerRow = JourneyStyle.stack([title, statusPill, headerSpacer, testButton], vertical: false, spacing: 8)
        headerRow.alignment = .centerY

        formatControl.selectedSegment = selectedFormat.rawValue
        formatControl.segmentStyle = .rounded
        formatControl.controlSize = .small
        formatControl.target = self
        formatControl.action = #selector(formatChanged)
        formatControl.setAccessibilityLabel("MCP configuration format")

        copySnippetButton = StudioActionButton(
            title: "Copy",
            symbol: "doc.on.doc",
            fill: StudioTheme.warmAccent,
            textColor: StudioTheme.warmAccentInk,
            borderColor: StudioTheme.warmAccent,
            height: 26
        ) { [weak self] in
            self?.copyCurrentSnippet()
        }
        copySnippetButton.identifier = .init("mcpPopover.copyButton")
        copySnippetButton.toolTip = "Copy configuration snippet to clipboard"

        let formatSpacer = NSView()
        formatSpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let formatRow = JourneyStyle.stack([formatControl, formatSpacer, copySnippetButton], vertical: false, spacing: 8)
        formatRow.alignment = .centerY

        let codeBox = StudioTheme.card(
            fill: StudioTheme.railBackground,
            border: StudioTheme.hairlineBorder,
            radius: 8
        )
        snippetTextView.isEditable = false
        snippetTextView.isSelectable = true
        snippetTextView.drawsBackground = false
        snippetTextView.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        snippetTextView.textColor = StudioTheme.primaryText
        snippetTextView.textContainerInset = NSSize(width: 8, height: 8)
        snippetTextView.isHorizontallyResizable = false
        snippetTextView.autoresizingMask = [.width]

        let codeScroll = NSScrollView()
        codeScroll.documentView = snippetTextView
        codeScroll.hasVerticalScroller = true
        codeScroll.autohidesScrollers = true
        codeScroll.drawsBackground = false
        codeScroll.translatesAutoresizingMaskIntoConstraints = false
        codeScroll.heightAnchor.constraint(equalToConstant: 96).isActive = true
        codeBox.addSubview(codeScroll)
        JourneyStyle.pin(codeScroll, to: codeBox, inset: 2)

        let deployTitle = StudioTheme.label("One-Click Deploy", size: 12, weight: .semibold, color: StudioTheme.primaryText)
        let deploySpacer = NSView()
        deploySpacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let deployHeader = JourneyStyle.stack([deployTitle, deploySpacer, deploySummaryLabel], vertical: false, spacing: 8)
        deployHeader.alignment = .centerY

        hostsStack.orientation = .vertical
        hostsStack.alignment = .leading
        hostsStack.spacing = 6
        hostsStack.translatesAutoresizingMaskIntoConstraints = false

        scopeWorkspaceCheck.controlSize = .small
        scopeWorkspaceCheck.font = .systemFont(ofSize: 11.5)
        scopeWorkspaceCheck.contentTintColor = StudioTheme.warmAccent
        scopeWorkspaceCheck.target = self
        scopeWorkspaceCheck.action = #selector(optionsToggled)

        localOnlyCheck.controlSize = .small
        localOnlyCheck.font = .systemFont(ofSize: 11.5)
        localOnlyCheck.contentTintColor = StudioTheme.warmAccent
        localOnlyCheck.target = self
        localOnlyCheck.action = #selector(optionsToggled)

        let optionsRow = JourneyStyle.stack([scopeWorkspaceCheck, localOnlyCheck], vertical: false, spacing: 14)

        feedbackBanner.maximumNumberOfLines = 2
        feedbackBanner.isHidden = true

        binaryPathLabel.font = .monospacedSystemFont(ofSize: 10.5, weight: .regular)
        binaryPathLabel.textColor = StudioTheme.secondaryText
        binaryPathLabel.lineBreakMode = .byTruncatingMiddle
        binaryPathLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        revealBinaryButton = StudioActionButton(
            title: "Reveal",
            symbol: "folder",
            fill: .clear,
            textColor: StudioTheme.secondaryText,
            borderColor: .clear,
            height: 24,
            iconOnly: true
        ) { [weak self] in
            self?.revealBinaryInFinder()
        }
        revealBinaryButton.widthAnchor.constraint(equalToConstant: 26).isActive = true
        revealBinaryButton.toolTip = "Reveal heav3ns-micro binary in Finder"

        let footerRow = JourneyStyle.stack([binaryPathLabel, revealBinaryButton], vertical: false, spacing: 6)
        footerRow.alignment = .centerY

        let contentStack = JourneyStyle.stack([
            headerRow,
            StudioTheme.rule(),
            formatRow,
            formatCaption,
            codeBox,
            StudioTheme.rule(),
            deployHeader,
            hostsStack,
            StudioTheme.rule(),
            optionsRow,
            feedbackBanner,
            footerRow
        ], spacing: 9)
        contentStack.edgeInsets = NSEdgeInsets(top: 14, left: 16, bottom: 14, right: 16)
        container.addSubview(contentStack)
        JourneyStyle.pin(contentStack, to: container, inset: 0)
        for sub in contentStack.arrangedSubviews {
            sub.widthAnchor.constraint(equalTo: contentStack.widthAnchor, constant: -32).isActive = true
        }
    }

    private func refreshAll() {
        refreshStatusHeader()
        refreshSnippet()
        refreshHostRows()
        refreshOptionsAndFooter()
    }

    private func refreshStatusHeader() {
        if isProbing {
            statusDot.layer?.backgroundColor = StudioTheme.warmAccent.cgColor
            statusBadge.stringValue = "Testing handshake…"
            statusBadge.textColor = StudioTheme.warmAccent
            testButton.isEnabled = false
            return
        }
        testButton.isEnabled = options.hasResolvedBinary
        if let result = lastHandshake {
            switch result {
            case .verified(_, _, let toolCount, let latencyMs):
                statusDot.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
                statusBadge.stringValue = "Verified · \(toolCount) tools · \(latencyMs) ms"
                statusBadge.textColor = StudioTheme.mintStatus
            case .failed(let message):
                statusDot.layer?.backgroundColor = StudioTheme.coralDanger.cgColor
                statusBadge.stringValue = "Probe failed"
                statusBadge.textColor = StudioTheme.coralDanger
                showFeedback(message, isError: true)
            }
            return
        }
        if !options.hasResolvedBinary {
            statusDot.layer?.backgroundColor = StudioTheme.amberLock.cgColor
            statusBadge.stringValue = "Binary missing"
            statusBadge.textColor = StudioTheme.amberLock
        } else if externalMcpActive {
            statusDot.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
            statusBadge.stringValue = "External MCP live"
            statusBadge.textColor = StudioTheme.mintStatus
        } else {
            statusDot.layer?.backgroundColor = StudioTheme.mintStatus.cgColor
            statusBadge.stringValue = "Ready · 29 tools"
            statusBadge.textColor = StudioTheme.mintStatus
        }
    }

    private func refreshSnippet() {
        formatCaption.stringValue = selectedFormat.helperCaption
        snippetTextView.string = McpDeployService.renderSnippet(format: selectedFormat, options: options)
    }

    private func refreshHostRows() {
        hostActionButtons.forEach { $0.dispose() }
        hostActionButtons.removeAll()
        hostsStack.arrangedSubviews.forEach {
            hostsStack.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }

        var installedCount = 0
        for target in McpHostTarget.allCases {
            let state = McpDeployService.inspectHost(target, options: options)
            if state.isInstalled { installedCount += 1 }
            let row = buildHostRow(target: target, state: state)
            hostsStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: hostsStack.widthAnchor).isActive = true
        }
        deploySummaryLabel.stringValue = "\(installedCount)/\(McpHostTarget.allCases.count) configured"
    }

    private func buildHostRow(target: McpHostTarget, state: McpHostInstallState) -> NSView {
        let dotColor: NSColor
        let subtitle: String
        let buttonTitle: String
        let buttonSymbol: String
        let buttonFill: NSColor
        let buttonText: NSColor
        let buttonBorder: NSColor
        var isRemoveAction = false
        var isEnabled = options.hasResolvedBinary

        switch state {
        case .installedCurrent:
            dotColor = StudioTheme.mintStatus
            subtitle = "Configured"
            buttonTitle = "Remove"
            buttonSymbol = "minus.circle"
            buttonFill = .clear
            buttonText = StudioTheme.secondaryText
            buttonBorder = StudioTheme.hairlineBorder
            isRemoveAction = true
            isEnabled = true
        case .installedOutdated:
            dotColor = StudioTheme.amberLock
            subtitle = "Outdated path or flags"
            buttonTitle = "Update"
            buttonSymbol = "arrow.triangle.2.circlepath"
            buttonFill = StudioTheme.warmAccent.withAlphaComponent(0.16)
            buttonText = StudioTheme.warmAccent
            buttonBorder = StudioTheme.warmAccent.withAlphaComponent(0.45)
        case .notConfigured(let detected):
            dotColor = detected ? StudioTheme.secondaryText : StudioTheme.hairlineBorder
            subtitle = detected ? "Detected · not configured" : "Not detected"
            buttonTitle = "Deploy"
            buttonSymbol = "arrow.down.circle"
            buttonFill = StudioTheme.elevatedSurface
            buttonText = StudioTheme.primaryText
            buttonBorder = StudioTheme.hairlineBorder
        case .configCorrupted(let reason):
            dotColor = StudioTheme.coralDanger
            subtitle = "\(reason) · won't overwrite"
            buttonTitle = "Inspect"
            buttonSymbol = "exclamationmark.triangle"
            buttonFill = .clear
            buttonText = StudioTheme.coralDanger
            buttonBorder = StudioTheme.coralDanger.withAlphaComponent(0.45)
            isEnabled = true
        }

        let dot = StudioTheme.statusDot(color: dotColor, size: 7)
        let nameLabel = StudioTheme.label(target.displayName, size: 12.5, weight: .medium, color: StudioTheme.primaryText)
        let subLabel = StudioTheme.label(subtitle, size: 11, color: StudioTheme.secondaryText)
        let textCol = JourneyStyle.stack([nameLabel, subLabel], spacing: 1)

        let btn = StudioActionButton(
            title: buttonTitle,
            symbol: buttonSymbol,
            fill: buttonFill,
            textColor: buttonText,
            borderColor: buttonBorder,
            height: 24
        ) { [weak self] in
            guard let self else { return }
            if case .configCorrupted = state {
                let url = target.configFileURL()
                NSWorkspace.shared.activateFileViewerSelecting([url])
                self.showFeedback("Opened \(url.lastPathComponent) in Finder to repair invalid JSON.", isError: true)
            } else if isRemoveAction {
                self.removeHost(target)
            } else {
                self.deployHost(target)
            }
        }
        btn.isEnabled = isEnabled
        btn.toolTip = target.configFileURL().path
        hostActionButtons.append(btn)

        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let row = JourneyStyle.stack([dot, textCol, spacer, btn], vertical: false, spacing: 8)
        row.alignment = .centerY
        return row
    }

    private func refreshOptionsAndFooter() {
        let hasWorkspace = !(options.workspacePath?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        scopeWorkspaceCheck.isEnabled = hasWorkspace
        scopeWorkspaceCheck.state = (hasWorkspace && options.scopeToWorkspace) ? .on : .off
        if hasWorkspace, let ws = options.workspacePath {
            let folderName = URL(fileURLWithPath: ws).lastPathComponent
            scopeWorkspaceCheck.title = "Scope to \(folderName) (--cwd)"
            scopeWorkspaceCheck.toolTip = ws
        } else {
            scopeWorkspaceCheck.title = "Scope to active folder (--cwd)"
        }
        localOnlyCheck.state = options.localOnly ? .on : .off

        if let bin = options.binaryPath, !bin.isEmpty {
            binaryPathLabel.stringValue = bin
            binaryPathLabel.toolTip = bin
            revealBinaryButton.isHidden = !options.hasResolvedBinary
        } else {
            binaryPathLabel.stringValue = "heav3ns-micro binary not found — run cargo build --release"
            binaryPathLabel.toolTip = "Build the native Rust binary or install MEOWACC.app"
            revealBinaryButton.isHidden = true
        }
    }

    @objc private func formatChanged() {
        if let next = McpConfigFormat(rawValue: formatControl.selectedSegment) {
            selectedFormat = next
            refreshSnippet()
        }
    }

    @objc private func optionsToggled() {
        options.scopeToWorkspace = scopeWorkspaceCheck.state == .on
        options.localOnly = localOnlyCheck.state == .on
        lastHandshake = nil
        onOptionsChanged?(options)
        refreshAll()
    }

    private func copyCurrentSnippet() {
        let text = McpDeployService.renderSnippet(format: selectedFormat, options: options)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        onCopiedSnippet?(selectedFormat)

        copyResetTimer?.invalidate()
        copySnippetButton.image = NSImage(systemSymbolName: "checkmark", accessibilityDescription: "Copied")
        copySnippetButton.setStyledTitle(
            "Copied",
            textColor: StudioTheme.warmAccentInk,
            fill: StudioTheme.mintStatus,
            borderColor: StudioTheme.mintStatus
        )
        showFeedback("Copied \(selectedFormat.shortLabel) MCP snippet to clipboard.", isError: false)
        copyResetTimer = Timer.scheduledTimer(withTimeInterval: 1.8, repeats: false) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.copySnippetButton.image = NSImage(systemSymbolName: "doc.on.doc", accessibilityDescription: "Copy")
                self.copySnippetButton.setStyledTitle(
                    "Copy",
                    textColor: StudioTheme.warmAccentInk,
                    fill: StudioTheme.warmAccent,
                    borderColor: StudioTheme.warmAccent
                )
            }
        }
    }

    private func deployHost(_ target: McpHostTarget) {
        do {
            let writtenURL = try McpDeployService.deploy(to: target, options: options)
            refreshHostRows()
            showFeedback("Deployed to \(target.displayName) (\(writtenURL.lastPathComponent)). Restart host to connect.", isError: false)
        } catch {
            showFeedback(error.localizedDescription, isError: true)
        }
    }

    private func removeHost(_ target: McpHostTarget) {
        do {
            try McpDeployService.remove(from: target, serverName: options.serverName)
            refreshHostRows()
            showFeedback("Removed heav3ns-micro from \(target.displayName).", isError: false)
        } catch {
            showFeedback(error.localizedDescription, isError: true)
        }
    }

    private func runHandshakeProbe() {
        guard !isProbing else { return }
        isProbing = true
        refreshStatusHeader()
        let snapshot = options
        McpDeployService.probeHandshake(options: snapshot) { [weak self] result in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.isProbing = false
                self.lastHandshake = result
                self.refreshStatusHeader()
                if case .verified(let proto, let ver, let tools, let ms) = result {
                    self.showFeedback("Handshake OK: MCP \(proto) · v\(ver) · \(tools) tools in \(ms) ms.", isError: false)
                }
            }
        }
    }

    private func revealBinaryInFinder() {
        guard let path = options.binaryPath, FileManager.default.fileExists(atPath: path) else { return }
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    private func showFeedback(_ message: String, isError: Bool) {
        feedbackBanner.stringValue = message
        feedbackBanner.textColor = isError ? StudioTheme.coralDanger : StudioTheme.mintStatus
        feedbackBanner.isHidden = false
    }

    func dispose() {
        copyResetTimer?.invalidate()
        copyResetTimer = nil
        testButton?.dispose()
        copySnippetButton?.dispose()
        revealBinaryButton?.dispose()
        hostActionButtons.forEach { $0.dispose() }
        hostActionButtons.removeAll()
        onCopiedSnippet = nil
        onOptionsChanged = nil
    }
}
