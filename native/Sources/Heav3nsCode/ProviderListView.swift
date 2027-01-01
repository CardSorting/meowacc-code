// [LAYER: PLUMBING]
import AppKit

/// Show-Don't-Tell native macOS Provider Rail (Master pane for Model & Provider settings).
/// Replaces collapsed 60+ item popups with instant live search, category filtering (All / Ready / Frontier / Local / Gateways),
/// semantic readiness dots, and compact status badges. Browsing providers never switches the active workspace route.
final class ProviderListView: NSStackView, NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate {
    let search = NSSearchField()
    let categoryControl = NSSegmentedControl(
        labels: ProviderCategoryFilter.allCases.map(\.title),
        trackingMode: .selectOne,
        target: nil,
        action: nil
    )
    let table = KeyboardListView()
    private let headerTitle = JourneyStyle.label("Providers", size: 12, weight: .semibold)
    private let countLabel = JourneyStyle.label("", size: 11, secondary: true)
    private let emptyBox = NSStackView()
    private let emptyLabel = JourneyStyle.label("", size: 11.5, secondary: true)
    private let showAllButton = NSButton(title: "Show All Providers", target: nil, action: nil)

    private var allProviders = [WorkspaceModelCatalog.Provider]()
    private(set) var visibleProviders = [WorkspaceModelCatalog.Provider]()
    private var activeProviderID: String?
    private var selectedProviderID: String?
    private var suppressSelectionCallback = false
    private var editable = true

    var onSelectProvider: ((String) -> Void)?
    var onMoveToModels: (() -> Void)?
    var onCancel: (() -> Void)?

    var selectedCategory: ProviderCategoryFilter {
        ProviderCategoryFilter(rawValue: categoryControl.selectedSegment) ?? .all
    }
    var readyCount: Int {
        allProviders.filter { $0.isReady || $0.id == activeProviderID }.count
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        orientation = .vertical; alignment = .leading; spacing = 8
        translatesAutoresizingMaskIntoConstraints = false

        countLabel.setContentHuggingPriority(.required, for: .horizontal)
        countLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        let headerRow = JourneyStyle.stack([headerTitle, NSView(), countLabel], vertical: false, spacing: 6)

        search.placeholderString = "Search providers…"
        search.setAccessibilityLabel("Filter providers")
        search.controlSize = .regular
        search.delegate = self
        search.sendsSearchStringImmediately = true

        categoryControl.selectedSegment = ProviderCategoryFilter.all.rawValue
        categoryControl.segmentStyle = .rounded
        categoryControl.controlSize = .small
        categoryControl.target = self
        categoryControl.action = #selector(categoryChanged)
        categoryControl.setAccessibilityLabel("Provider category filter")

        table.addTableColumn(NSTableColumn(identifier: .init("provider")))
        table.headerView = nil
        table.rowHeight = 42
        table.style = .plain
        table.intercellSpacing = NSSize(width: 0, height: 2)
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        table.setAccessibilityLabel("Providers")
        table.onActivate = { [weak self] in self?.onMoveToModels?() }
        table.onCancel = { [weak self] in self?.cancelFilter() }

        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        scroll.setContentHuggingPriority(.init(1), for: .vertical)
        scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 220).isActive = true

        emptyLabel.maximumNumberOfLines = 3
        showAllButton.bezelStyle = .rounded
        showAllButton.controlSize = .small
        showAllButton.target = self
        showAllButton.action = #selector(resetFilters)
        emptyBox.orientation = .vertical
        emptyBox.alignment = .leading
        emptyBox.spacing = 6
        emptyBox.addArrangedSubview(emptyLabel)
        emptyBox.addArrangedSubview(showAllButton)
        emptyBox.isHidden = true

        for view in [headerRow, search, categoryControl, emptyBox, scroll] {
            addArrangedSubview(view)
            view.widthAnchor.constraint(equalTo: widthAnchor).isActive = true
        }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    func update(
        providers: [WorkspaceModelCatalog.Provider],
        activeProviderID: String?,
        preferring targetID: String?
    ) {
        self.allProviders = providers
        self.activeProviderID = activeProviderID
        rebuild(preferring: targetID ?? selectedProviderID ?? activeProviderID, notifyIfChanged: false)
    }

    func updateProviderReadiness(id: String, configured: Bool, saved: Bool) {
        guard let idx = allProviders.firstIndex(where: { $0.id == id }) else { return }
        guard allProviders[idx].configured != configured || allProviders[idx].saved != saved else { return }
        allProviders[idx].configured = configured
        allProviders[idx].saved = saved
        rebuild(preferring: selectedProviderID ?? id, notifyIfChanged: false, preserveSelectedInReady: true)
    }

    func selectProvider(id: String, resetFilterIfHidden: Bool = true) {
        if resetFilterIfHidden && !visibleProviders.contains(where: { $0.id == id }) {
            search.stringValue = ""
            categoryControl.selectedSegment = ProviderCategoryFilter.all.rawValue
            rebuild(preferring: id, notifyIfChanged: false)
        }
        guard let row = visibleProviders.firstIndex(where: { $0.id == id }) else { return }
        selectedProviderID = id
        suppressSelectionCallback = true
        table.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        table.scrollRowToVisible(row)
        suppressSelectionCallback = false
    }

    func setCategory(_ category: ProviderCategoryFilter) {
        categoryControl.selectedSegment = category.rawValue
        categoryChanged()
    }

    func setFilterQuery(_ query: String) {
        search.stringValue = query
        rebuild(preferring: selectedProviderID, notifyIfChanged: true)
    }

    func setEnabled(_ enabled: Bool) {
        editable = enabled
        search.isEnabled = enabled
        categoryControl.isEnabled = enabled
        table.isEnabled = enabled && !visibleProviders.isEmpty
        showAllButton.isEnabled = enabled
    }

    @objc private func categoryChanged() {
        rebuild(preferring: selectedProviderID, notifyIfChanged: true)
    }

    @objc private func resetFilters() {
        search.stringValue = ""
        categoryControl.selectedSegment = ProviderCategoryFilter.all.rawValue
        rebuild(preferring: selectedProviderID ?? activeProviderID, notifyIfChanged: true)
    }

    private func matchesCategory(_ item: WorkspaceModelCatalog.Provider, preserveSelected: Bool = false) -> Bool {
        switch selectedCategory {
        case .all: return true
        case .ready: return item.isReady || item.id == activeProviderID || (preserveSelected && item.id == selectedProviderID)
        case .frontier: return item.category == "frontier"
        case .local: return item.category == "local" || item.isLocal
        case .gateways: return item.category == "gateway"
        }
    }

    private func rebuild(preferring targetID: String?, notifyIfChanged: Bool, preserveSelectedInReady: Bool = false) {
        let previous = selectedProviderID
        let terms = search.stringValue
            .folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
            .split(whereSeparator: \.isWhitespace)

        let filtered: [WorkspaceModelCatalog.Provider]
        if terms.isEmpty {
            let base = allProviders.filter { matchesCategory($0, preserveSelected: preserveSelectedInReady) }
            if selectedCategory == .ready {
                // Active provider first, then configured API/OAuth keys, then local zero-key runtimes.
                filtered = base.sorted { lhs, rhs in
                    let rank: (WorkspaceModelCatalog.Provider) -> Int = { p in
                        if p.id == self.activeProviderID { return 0 }
                        if !p.isLocal && p.configured { return 1 }
                        return 2
                    }
                    let lr = rank(lhs), rr = rank(rhs)
                    return lr != rr ? lr < rr : false
                }
            } else {
                filtered = base
            }
        } else {
            let query = terms.joined(separator: " ")
            let scored: [(provider: WorkspaceModelCatalog.Provider, rank: Int, index: Int)] = allProviders.enumerated().compactMap { idx, item in
                guard matchesCategory(item) else { return nil }
                let idVal = item.id.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
                let labelVal = item.label.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
                let hay = "\(idVal) \(labelVal) \(item.detail) \(WorkspaceModelSelection.providerCategory(for: item.id)) \(item.authKind.rawValue)"
                    .folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
                guard terms.allSatisfy({ hay.contains($0) }) else { return nil }
                let rank: Int
                if idVal == query || labelVal == query { rank = 0 }
                else if idVal.hasPrefix(query) || labelVal.hasPrefix(query) { rank = 1 }
                else if terms.allSatisfy({ idVal.contains($0) || labelVal.contains($0) }) { rank = 2 }
                else { rank = 3 }
                return (item, rank, idx)
            }
            filtered = scored.sorted { ($0.rank, $0.index) < ($1.rank, $1.index) }.map(\.provider)
        }

        visibleProviders = filtered
        suppressSelectionCallback = true
        table.reloadData()

        if visibleProviders.isEmpty {
            table.deselectAll(nil)
            emptyLabel.stringValue = selectedCategory == .ready
                ? "No ready providers match. Switch to All to add an API key or pick Local Ollama."
                : "No providers match \"\(search.stringValue)\"."
            emptyBox.isHidden = false
            countLabel.stringValue = "0 of \(allProviders.count)"
        } else {
            emptyBox.isHidden = true
            let total = allProviders.count
            if selectedCategory == .ready && terms.isEmpty {
                countLabel.stringValue = "\(visibleProviders.count) ready"
            } else if visibleProviders.count == total {
                countLabel.stringValue = "\(total) · \(readyCount) ready"
            } else {
                countLabel.stringValue = "\(visibleProviders.count) of \(total)"
            }
            let row = targetID.flatMap { id in visibleProviders.firstIndex { $0.id == id } }
                ?? activeProviderID.flatMap { id in visibleProviders.firstIndex { $0.id == id } }
                ?? 0
            selectedProviderID = visibleProviders[row].id
            table.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
            table.scrollRowToVisible(row)
        }
        table.isEnabled = editable && !visibleProviders.isEmpty
        suppressSelectionCallback = false

        if notifyIfChanged, let next = selectedProviderID, next != previous {
            onSelectProvider?(next)
        }
    }

    func controlTextDidChange(_ obj: Notification) {
        rebuild(preferring: selectedProviderID, notifyIfChanged: true)
    }

    private func cancelFilter() {
        if !search.stringValue.isEmpty {
            search.stringValue = ""
            rebuild(preferring: selectedProviderID, notifyIfChanged: true)
            window?.makeFirstResponder(search)
        } else if selectedCategory != .all {
            setCategory(.all)
        } else {
            onCancel?()
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard !textView.hasMarkedText() else { return false }
        if selector == #selector(NSResponder.cancelOperation(_:)) {
            cancelFilter()
            return true
        }
        if selector == #selector(NSResponder.insertNewline(_:)) {
            onMoveToModels?()
            return true
        }
        if selector == #selector(NSResponder.moveDown(_:)) || selector == #selector(NSResponder.moveUp(_:)) {
            guard !visibleProviders.isEmpty else { return true }
            let delta = selector == #selector(NSResponder.moveDown(_:)) ? 1 : -1
            let nextRow = max(0, min(visibleProviders.count - 1, table.selectedRow + delta))
            table.selectRowIndexes(IndexSet(integer: nextRow), byExtendingSelection: false)
            table.scrollRowToVisible(nextRow)
            return true
        }
        return false
    }

    // MARK: - NSTableViewDataSource & NSTableViewDelegate

    func numberOfRows(in tableView: NSTableView) -> Int { visibleProviders.count }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !suppressSelectionCallback else { return }
        let row = table.selectedRow
        guard visibleProviders.indices.contains(row) else { return }
        let chosen = visibleProviders[row].id
        guard chosen != selectedProviderID else { return }
        selectedProviderID = chosen
        onSelectProvider?(chosen)
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard visibleProviders.indices.contains(row) else { return nil }
        let item = visibleProviders[row]
        let isActive = item.id == activeProviderID

        let dot = NSView()
        dot.wantsLayer = true
        dot.layer?.cornerRadius = 4
        let dotColor: NSColor = isActive ? .controlAccentColor : (item.isReady ? .systemGreen : .tertiaryLabelColor)
        dot.layer?.backgroundColor = dotColor.cgColor
        dot.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            dot.widthAnchor.constraint(equalToConstant: 8),
            dot.heightAnchor.constraint(equalToConstant: 8)
        ])

        let title = NSTextField(labelWithString: item.label)
        title.font = .systemFont(ofSize: 12.5, weight: isActive ? .semibold : .medium)
        title.lineBreakMode = .byTruncatingTail
        title.maximumNumberOfLines = 1
        title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let subtitleText: String
        if item.isLocal {
            subtitleText = "Local · Zero-key"
        } else if item.authKind == .oauth {
            subtitleText = item.configured ? "OAuth · Connected" : "OAuth sign-in"
        } else if item.saved {
            subtitleText = "Key saved"
        } else if item.configured {
            subtitleText = "Ready · Env"
        } else {
            let count = item.models.count
            subtitleText = count > 0 ? "API key · \(count) \(count == 1 ? "model" : "models")" : "API key"
        }
        let subtitle = NSTextField(labelWithString: subtitleText)
        subtitle.font = .systemFont(ofSize: 10.5)
        subtitle.textColor = .secondaryLabelColor
        subtitle.lineBreakMode = .byTruncatingTail
        subtitle.maximumNumberOfLines = 1
        subtitle.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let textCol = JourneyStyle.stack([title, subtitle], vertical: true, spacing: 1)
        textCol.alignment = .leading
        textCol.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        var views: [NSView] = [dot, textCol]
        if isActive {
            views.append(Self.makePill("Active", tint: .controlAccentColor))
        } else if item.isLocal {
            views.append(Self.makePill("Local", tint: .systemGreen))
        } else if item.configured {
            views.append(Self.makePill("Ready", tint: .systemGreen))
        }

        let cell = JourneyStyle.stack(views, vertical: false, spacing: 8)
        cell.edgeInsets = NSEdgeInsets(top: 4, left: 8, bottom: 4, right: 8)
        cell.toolTip = "\(item.label) — \(item.detail)"
        cell.setAccessibilityLabel("\(item.label), \(subtitleText)\(isActive ? ", active" : "")")
        return cell
    }

    private static func makePill(_ title: String, tint: NSColor) -> NSView {
        let label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 9.5, weight: .semibold)
        label.textColor = tint
        let box = NSView()
        box.wantsLayer = true
        box.layer?.cornerRadius = 4
        box.layer?.backgroundColor = tint.withAlphaComponent(0.14).cgColor
        box.addSubview(label)
        label.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 5),
            label.trailingAnchor.constraint(equalTo: box.trailingAnchor, constant: -5),
            label.topAnchor.constraint(equalTo: box.topAnchor, constant: 2),
            label.bottomAnchor.constraint(equalTo: box.bottomAnchor, constant: -2)
        ])
        box.setContentHuggingPriority(.required, for: .horizontal)
        box.setContentCompressionResistancePriority(.required, for: .horizontal)
        return box
    }

    var diagnostics: [String: Any] {
        [
            "query": search.stringValue,
            "category": selectedCategory.title,
            "visible": visibleProviders.map(\.id),
            "selected": selectedProviderID ?? "",
            "readyCount": readyCount
        ]
    }

    func dispose() {
        onSelectProvider = nil
        onMoveToModels = nil
        onCancel = nil
    }
}
