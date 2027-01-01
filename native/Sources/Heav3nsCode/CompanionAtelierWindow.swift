// [LAYER: UI]
import AppKit
import Foundation

/// Unified Meow/ACC Atelier & Fashion Studio window:
/// - Workstations (multi-agent isolated bounded overview)
/// - Wardrobe & Roster (curated 6 companions + modular fashion studio, 100% unlocked)
/// - Break Corner (immediately interruptible mini-games)
/// - Attention & Ergonomics (5 modes + accessibility & motion governance)
final class CompanionAtelierWindow: NSWindowController, NSWindowDelegate {
    enum Tab: Int, CaseIterable {
        case workstations = 0
        case wardrobe = 1
        case ergonomics = 2

        var title: String {
            switch self {
            case .workstations: return "Workstations"
            case .wardrobe: return "Wardrobe & Roster"
            case .ergonomics: return "Attention & Ergonomics"
            }
        }
    }

    static let shared = CompanionAtelierWindow()

    private let store: CompanionPreferencesStore
    private let registry: WorkspaceCompanionRegistry
    private var contextWorkspaceID: String?
    private var contextWorkspaceName: String = "Workspace"
    private var editingCompanionID: CompanionID = .kuroha

    private let tabControl = NSSegmentedControl(labels: Tab.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    private let contentHost = NSView()

    // Tab 1: Workstations
    private let workstationsContainer = NSStackView()
    private let workstationsSummary = JourneyStyle.label("", size: 12, secondary: true)
    private let workstationsGrid = NSStackView()
    private let workstationsOverflow = JourneyStyle.label("", size: 11.5, secondary: true)
    private var workstationCanvases = [CompanionAtelierCanvasView]()

    // Tab 2: Wardrobe & Roster
    private let wardrobeContainer = NSStackView()
    private let studioPreview = CompanionAtelierCanvasView(frame: NSRect(x: 0, y: 0, width: 320, height: 150))
    private let rosterButtonsStack = NSStackView()
    private let profileTitle = JourneyStyle.label("", size: 15, weight: .semibold)
    private let profileDesc = JourneyStyle.label("", size: 12, secondary: true)
    private let outfitNote = JourneyStyle.label("", size: 11.5, secondary: true)
    private let hairstylePicker = NSPopUpButton()
    private let earStylePicker = NSPopUpButton()
    private let earAccessoryPicker = NSPopUpButton()
    private let outfitPicker = NSPopUpButton()
    private let palettePicker = NSPopUpButton()
    private let deskAccessoryPicker = NSPopUpButton()
    private let seasonalPicker = NSPopUpButton()
    private let environmentPicker = NSPopUpButton()
    private let assignScopeLabel = JourneyStyle.label("", size: 11, secondary: true)

    // Tab 3: Attention & Ergonomics
    private let ergonomicsContainer = NSStackView()
    private let modeDescriptionLabel = JourneyStyle.label("", size: 12, secondary: true)
    private let modeButtonsStack = NSStackView()
    private let pauseMotionCheckbox = NSButton(checkboxWithTitle: "Pause companion animations (always keep static expressive portrait)", target: nil, action: nil)
    private let dialogueCheckbox = NSButton(checkboxWithTitle: "Show optional contextual companion dialogue", target: nil, action: nil)
    private let completionNotifyCheckbox = NSButton(checkboxWithTitle: "Highlight workspace bar when a run completes", target: nil, action: nil)
    private let approvalNotifyCheckbox = NSButton(checkboxWithTitle: "Highlight workspace bar when review is required", target: nil, action: nil)
    private let maxWorkstationsStepper = NSStepper()
    private let maxWorkstationsLabel = JourneyStyle.label("Visible workstations cap: 4", size: 12)

    private var prefsObserver: NSObjectProtocol?
    private var registryObserver: NSObjectProtocol?

    init(store: CompanionPreferencesStore = .shared, registry: WorkspaceCompanionRegistry = .shared) {
        self.store = store
        self.registry = registry
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 760, height: 580),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "MEOW/ACC — Companion Atelier"
        window.minSize = NSSize(width: 620, height: 480)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        editingCompanionID = store.preferences.defaultCompanionID
        buildUI()
        observeState()
        refreshAll()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    override func cancelOperation(_ sender: Any?) {
        window?.orderOut(nil)
    }

    func dispose() {
        if let prefsObserver { NotificationCenter.default.removeObserver(prefsObserver); self.prefsObserver = nil }
        if let registryObserver { NotificationCenter.default.removeObserver(registryObserver); self.registryObserver = nil }
        studioPreview.dispose()
        workstationCanvases.forEach { $0.dispose() }
        workstationCanvases.removeAll()
    }

    func present(tab: Tab = .wardrobe, workspaceID: String? = nil, workspaceName: String? = nil, onReturn: (() -> Void)? = nil) {
        if let workspaceID {
            contextWorkspaceID = workspaceID
            editingCompanionID = store.preferences.companionID(for: workspaceID)
        }
        if let workspaceName { contextWorkspaceName = workspaceName }
        tabControl.selectedSegment = tab.rawValue
        showSelectedTab()
        refreshAll()
        if let window { JourneyStyle.fitWindow(window, center: false) }
        window?.makeKeyAndOrderFront(nil)
    }

    private func observeState() {
        prefsObserver = NotificationCenter.default.addObserver(forName: .companionPreferencesDidChange, object: store, queue: .main) { [weak self] _ in
            self?.refreshAll()
        }
        registryObserver = NotificationCenter.default.addObserver(forName: .companionWorkstationsDidChange, object: registry, queue: .main) { [weak self] _ in
            self?.refreshWorkstations()
        }
    }

    private func buildUI() {
        guard let content = window?.contentView else { return }
        tabControl.selectedSegment = Tab.wardrobe.rawValue
        tabControl.target = self
        tabControl.action = #selector(tabChanged)
        tabControl.segmentDistribution = .fillEqually
        tabControl.setAccessibilityLabel("Atelier sections")

        contentHost.translatesAutoresizingMaskIntoConstraints = false
        buildWorkstationsTab()
        buildWardrobeTab()
        buildErgonomicsTab()

        for view in [workstationsContainer, wardrobeContainer, ergonomicsContainer] {
            contentHost.addSubview(view)
            JourneyStyle.pin(view, to: contentHost)
        }

        let header = JourneyStyle.label("MEOW/ACC Atelier", size: 18, weight: .semibold)
        let sub = JourneyStyle.label("Companions follow verified execution truth. Customization is always open and never alters runtime behavior.", size: 11.5, secondary: true)
        let root = JourneyStyle.stack([header, sub, tabControl, JourneyStyle.rule(), contentHost], vertical: true, spacing: 10)
        root.edgeInsets = NSEdgeInsets(top: 16, left: 18, bottom: 16, right: 18)
        for child in root.arrangedSubviews {
            child.widthAnchor.constraint(equalTo: root.widthAnchor, constant: -36).isActive = true
        }
        contentHost.setContentHuggingPriority(.init(1), for: .vertical)
        content.addSubview(root)
        JourneyStyle.pin(root, to: content)
        showSelectedTab()
    }

    private func buildWorkstationsTab() {
        workstationsContainer.orientation = .vertical
        workstationsContainer.alignment = .leading
        workstationsContainer.spacing = 10
        workstationsSummary.maximumNumberOfLines = 2
        workstationsGrid.orientation = .vertical
        workstationsGrid.alignment = .leading
        workstationsGrid.spacing = 10
        let scroll = NSScrollView()
        scroll.documentView = workstationsGrid
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        workstationsGrid.translatesAutoresizingMaskIntoConstraints = false
        workstationsGrid.widthAnchor.constraint(equalTo: scroll.contentView.widthAnchor).isActive = true
        scroll.setContentHuggingPriority(.init(1), for: .vertical)
        [workstationsSummary, scroll, workstationsOverflow].forEach(workstationsContainer.addArrangedSubview)
        scroll.widthAnchor.constraint(equalTo: workstationsContainer.widthAnchor).isActive = true
    }

    private func buildWardrobeTab() {
        wardrobeContainer.orientation = .vertical
        wardrobeContainer.alignment = .leading
        wardrobeContainer.spacing = 10

        rosterButtonsStack.orientation = .horizontal
        rosterButtonsStack.spacing = 6
        for profile in CompanionCatalog.roster {
            let btn = JourneyButton(profile.name) { [weak self] in
                self?.editingCompanionID = profile.id
                self?.refreshWardrobe()
            }
            btn.controlSize = .small
            btn.toolTip = "\(profile.name) — \(profile.roleTitle): \(profile.personalitySummary)"
            rosterButtonsStack.addArrangedSubview(btn)
        }

        studioPreview.translatesAutoresizingMaskIntoConstraints = false
        studioPreview.presentationSize = .studioPreview
        studioPreview.widthAnchor.constraint(equalToConstant: 260).isActive = true
        studioPreview.heightAnchor.constraint(equalToConstant: 148).isActive = true

        profileDesc.maximumNumberOfLines = 3
        outfitNote.maximumNumberOfLines = 2
        let assignWorkspaceBtn = JourneyButton("Use in This Workspace", symbol: "checkmark.circle") { [weak self] in
            guard let self else { return }
            self.store.update { $0.assignCompanion(self.editingCompanionID, to: self.contextWorkspaceID) }
        }
        let setDefaultBtn = JourneyButton("Set as Default", symbol: "star") { [weak self] in
            guard let self else { return }
            self.store.update { $0.defaultCompanionID = self.editingCompanionID }
        }
        let resetLookBtn = JourneyButton("Reset Look") { [weak self] in
            guard let self else { return }
            let base = self.editingCompanionID.profile.defaultFashion
            self.store.update { $0.setFashion(base, for: self.editingCompanionID) }
        }
        assignWorkspaceBtn.controlSize = .small; setDefaultBtn.controlSize = .small; resetLookBtn.controlSize = .small
        let assignRow = JourneyStyle.stack([assignWorkspaceBtn, setDefaultBtn, resetLookBtn], vertical: false, spacing: 6)

        let infoCol = JourneyStyle.stack([profileTitle, profileDesc, outfitNote, assignScopeLabel, assignRow], vertical: true, spacing: 5)
        infoCol.setContentHuggingPriority(.init(1), for: .horizontal)
        let heroRow = JourneyStyle.stack([studioPreview, infoCol], vertical: false, spacing: 14)
        heroRow.alignment = .top

        configurePicker(hairstylePicker, titles: CompanionHairstyle.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(earStylePicker, titles: CompanionEarStyle.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(earAccessoryPicker, titles: CompanionEarAccessory.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(outfitPicker, titles: CompanionOutfitCollection.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(palettePicker, titles: CompanionPaletteTheme.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(deskAccessoryPicker, titles: CompanionDeskAccessory.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(seasonalPicker, titles: CompanionSeasonalCollection.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(environmentPicker, titles: AtelierEnvironmentTheme.allCases.map(\.label), action: #selector(environmentChanged))

        let leftCol = JourneyStyle.stack([
            labeledField("Outfit Collection", outfitPicker),
            labeledField("Hairstyle", hairstylePicker),
            labeledField("Ear Style", earStylePicker),
            labeledField("Ear Accessory", earAccessoryPicker)
        ], vertical: true, spacing: 8)

        let rightCol = JourneyStyle.stack([
            labeledField("Accent Palette", palettePicker),
            labeledField("Desk Prop", deskAccessoryPicker),
            labeledField("Seasonal Collection", seasonalPicker),
            labeledField("Atelier Environment", environmentPicker)
        ], vertical: true, spacing: 8)

        let pickersRow = JourneyStyle.stack([leftCol, rightCol], vertical: false, spacing: 18)
        pickersRow.distribution = .fillEqually

        [rosterButtonsStack, heroRow, JourneyStyle.rule(), pickersRow].forEach(wardrobeContainer.addArrangedSubview)
        heroRow.widthAnchor.constraint(equalTo: wardrobeContainer.widthAnchor).isActive = true
        pickersRow.widthAnchor.constraint(equalTo: wardrobeContainer.widthAnchor).isActive = true
    }

    private func buildErgonomicsTab() {
        ergonomicsContainer.orientation = .vertical
        ergonomicsContainer.alignment = .leading
        ergonomicsContainer.spacing = 12

        let modeHeading = JourneyStyle.label("Attention & Stimulation Mode", size: 14, weight: .semibold)
        modeButtonsStack.orientation = .horizontal
        modeButtonsStack.spacing = 8
        for mode in AttentionMode.allCases {
            let btn = JourneyButton(mode.label, symbol: mode.symbolName) { [weak self] in
                self?.store.update { $0.attentionMode = mode }
            }
            btn.controlSize = .small
            btn.toolTip = mode.summary
            modeButtonsStack.addArrangedSubview(btn)
        }
        modeDescriptionLabel.maximumNumberOfLines = 2

        pauseMotionCheckbox.target = self; pauseMotionCheckbox.action = #selector(ergonomicsChanged)
        dialogueCheckbox.target = self; dialogueCheckbox.action = #selector(ergonomicsChanged)
        completionNotifyCheckbox.target = self; completionNotifyCheckbox.action = #selector(ergonomicsChanged)
        approvalNotifyCheckbox.target = self; approvalNotifyCheckbox.action = #selector(ergonomicsChanged)

        maxWorkstationsStepper.minValue = 1; maxWorkstationsStepper.maxValue = 6; maxWorkstationsStepper.increment = 1
        maxWorkstationsStepper.target = self; maxWorkstationsStepper.action = #selector(ergonomicsChanged)
        let capRow = JourneyStyle.stack([maxWorkstationsLabel, maxWorkstationsStepper], vertical: false, spacing: 8)

        let ethicsNote = JourneyStyle.label(
            "Zero manipulation guarantee: no streaks, no neglect timers, no locked cosmetics, and no fabricated progress percentages. Your companion welcomes you back calmly whether you were away for thirty seconds or three hours.",
            size: 11.5,
            secondary: true
        )
        ethicsNote.maximumNumberOfLines = 3

        let resetPrefs = JourneyButton("Restore Default Preferences") { [weak self] in
            self?.store.resetToDefaults()
        }
        resetPrefs.controlSize = .small

        [modeHeading, modeButtonsStack, modeDescriptionLabel, JourneyStyle.rule(), pauseMotionCheckbox, dialogueCheckbox, completionNotifyCheckbox, approvalNotifyCheckbox, capRow, JourneyStyle.rule(), ethicsNote, resetPrefs]
            .forEach(ergonomicsContainer.addArrangedSubview)
        ethicsNote.widthAnchor.constraint(equalTo: ergonomicsContainer.widthAnchor).isActive = true
    }

    private func configurePicker(_ picker: NSPopUpButton, titles: [String], action: Selector) {
        picker.addItems(withTitles: titles)
        picker.controlSize = .small
        picker.target = self
        picker.action = action
    }

    private func labeledField(_ title: String, _ control: NSView) -> NSView {
        let lbl = JourneyStyle.label(title, size: 11, weight: .medium, secondary: true)
        let stack = JourneyStyle.stack([lbl, control], vertical: true, spacing: 3)
        control.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        return stack
    }

    @objc private func tabChanged() { showSelectedTab() }

    private func showSelectedTab() {
        let idx = tabControl.selectedSegment
        workstationsContainer.isHidden = idx != Tab.workstations.rawValue
        wardrobeContainer.isHidden = idx != Tab.wardrobe.rawValue
        ergonomicsContainer.isHidden = idx != Tab.ergonomics.rawValue
    }

    func refreshAll() {
        refreshWorkstations()
        refreshWardrobe()
        refreshErgonomics()
    }

    private func refreshWorkstations() {
        workstationCanvases.forEach { $0.dispose() }
        workstationCanvases.removeAll()
        workstationsGrid.arrangedSubviews.forEach {
            workstationsGrid.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }
        let prefs = store.preferences
        let bounded = registry.boundedWorkstations(limit: prefs.maxVisibleWorkstations)
        workstationsSummary.stringValue = "\(registry.allEntries.count) open workspace\(registry.allEntries.count == 1 ? "" : "s") · \(registry.activeWorkCount) active · \(registry.attentionNeededCount) awaiting attention (each execution history stays strictly isolated)"

        if bounded.visible.isEmpty {
            let empty = JourneyStyle.label("Open a workspace window to see its live companion workstation here.", size: 12, secondary: true)
            workstationsGrid.addArrangedSubview(empty)
        } else {
            for entry in bounded.visible {
                let card = makeWorkstationCard(for: entry, prefs: prefs)
                workstationsGrid.addArrangedSubview(card)
                card.widthAnchor.constraint(equalTo: workstationsGrid.widthAnchor).isActive = true
            }
        }
        workstationsOverflow.stringValue = bounded.overflowCount > 0
            ? "+\(bounded.overflowCount) additional workspace\(bounded.overflowCount == 1 ? "" : "s") active (increase visible cap in Attention & Ergonomics if needed)."
            : ""
        workstationsOverflow.isHidden = bounded.overflowCount == 0
    }

    private func makeWorkstationCard(for entry: WorkspaceCompanionEntry, prefs: CompanionPreferences) -> NSView {
        let companionID = prefs.companionID(for: entry.workspaceID)
        let profile = companionID.profile
        let fashion = prefs.fashion(for: companionID)

        let miniCanvas = CompanionAtelierCanvasView(frame: NSRect(x: 0, y: 0, width: 120, height: 68))
        miniCanvas.presentationSize = .workstationCard
        miniCanvas.animationsAllowedByMode = prefs.attentionMode.allowsAmbientAnimation
        miniCanvas.animationsPausedByUser = prefs.animationsPaused
        miniCanvas.update(profile: profile, fashion: fashion, environment: prefs.environmentTheme, snapshot: entry.snapshot)
        miniCanvas.widthAnchor.constraint(equalToConstant: 120).isActive = true
        miniCanvas.heightAnchor.constraint(equalToConstant: 68).isActive = true
        workstationCanvases.append(miniCanvas)

        let title = JourneyStyle.label("\(entry.workspaceName) · \(profile.name)", size: 13, weight: .semibold)
        let stateLine = JourneyStyle.label("\(entry.snapshot.lifecyclePhase.displayLabel) — \(entry.snapshot.narrativeHeadline)", size: 12)
        let timingLine = JourneyStyle.label(entry.snapshot.timing.compactSummary(phase: entry.snapshot.lifecyclePhase), size: 11, secondary: true)
        timingLine.isHidden = timingLine.stringValue.isEmpty

        let openBtn = JourneyButton("Focus Workspace") { entry.onFocus?() }
        openBtn.controlSize = .small
        var actionButtons: [NSView] = [openBtn]
        if entry.snapshot.lifecyclePhase == .awaitingInput, let review = entry.onReviewApproval {
            let revBtn = JourneyButton("Review Request…") { review() }
            revBtn.controlSize = .small; revBtn.bezelColor = .systemOrange
            actionButtons.append(revBtn)
        }
        if entry.snapshot.lifecyclePhase.isLiveWork, let stop = entry.onStop {
            let stopBtn = JourneyButton("Stop") { stop() }
            stopBtn.controlSize = .small
            actionButtons.append(stopBtn)
        }
        let btnRow = JourneyStyle.stack(actionButtons, vertical: false, spacing: 6)
        let info = JourneyStyle.stack([title, stateLine, timingLine, btnRow], vertical: true, spacing: 3)
        info.setContentHuggingPriority(.init(1), for: .horizontal)

        let box = NSStackView(views: [miniCanvas, info])
        box.orientation = .horizontal
        box.alignment = .centerY
        box.spacing = 12
        box.edgeInsets = NSEdgeInsets(top: 10, left: 10, bottom: 10, right: 10)
        box.wantsLayer = true
        box.layer?.cornerRadius = 10
        box.layer?.borderWidth = 1
        box.layer?.borderColor = (entry.snapshot.requiresUserAttention ? NSColor.systemOrange : NSColor.separatorColor).cgColor
        box.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
        return box
    }

    private func refreshWardrobe() {
        let prefs = store.preferences
        let profile = editingCompanionID.profile
        let fashion = prefs.fashion(for: editingCompanionID)

        profileTitle.stringValue = "\(profile.name) — \(profile.roleTitle)"
        profileDesc.stringValue = profile.personalitySummary
        outfitNote.stringValue = "\(fashion.outfitCollection.label): \(fashion.outfitCollection.editorialNote)"
        let assignedHere = prefs.companionID(for: contextWorkspaceID) == editingCompanionID
        let isDefault = prefs.defaultCompanionID == editingCompanionID
        assignScopeLabel.stringValue = [
            assignedHere ? "Active in \(contextWorkspaceName)" : nil,
            isDefault ? "Workspace Default" : nil
        ].compactMap { $0 }.joined(separator: " · ")

        selectIndex(hairstylePicker, CompanionHairstyle.allCases.firstIndex(of: fashion.hairstyle))
        selectIndex(earStylePicker, CompanionEarStyle.allCases.firstIndex(of: fashion.earStyle))
        selectIndex(earAccessoryPicker, CompanionEarAccessory.allCases.firstIndex(of: fashion.earAccessory))
        selectIndex(outfitPicker, CompanionOutfitCollection.allCases.firstIndex(of: fashion.outfitCollection))
        selectIndex(palettePicker, CompanionPaletteTheme.allCases.firstIndex(of: fashion.paletteTheme))
        selectIndex(deskAccessoryPicker, CompanionDeskAccessory.allCases.firstIndex(of: fashion.deskAccessory))
        selectIndex(seasonalPicker, CompanionSeasonalCollection.allCases.firstIndex(of: fashion.seasonalCollection))
        selectIndex(environmentPicker, AtelierEnvironmentTheme.allCases.firstIndex(of: prefs.environmentTheme))

        let previewSnap = contextWorkspaceID.flatMap { registry.entry(for: $0)?.snapshot }
            ?? .idle(workspaceID: "preview", workspaceName: contextWorkspaceName, connected: true)
        studioPreview.animationsAllowedByMode = prefs.attentionMode.allowsAmbientAnimation
        studioPreview.animationsPausedByUser = prefs.animationsPaused
        studioPreview.update(profile: profile, fashion: fashion, environment: prefs.environmentTheme, snapshot: previewSnap)
    }

    private func refreshErgonomics() {
        let prefs = store.preferences
        modeDescriptionLabel.stringValue = "\(prefs.attentionMode.label) Mode: \(prefs.attentionMode.summary)"
        pauseMotionCheckbox.state = prefs.animationsPaused ? .on : .off
        dialogueCheckbox.state = prefs.dialogueEnabled ? .on : .off
        completionNotifyCheckbox.state = prefs.notifyOnCompletion ? .on : .off
        approvalNotifyCheckbox.state = prefs.notifyOnApproval ? .on : .off
        maxWorkstationsStepper.integerValue = prefs.maxVisibleWorkstations
        maxWorkstationsLabel.stringValue = "Visible workstations cap: \(prefs.maxVisibleWorkstations)"
    }

    private func selectIndex(_ picker: NSPopUpButton, _ index: Int?) {
        guard let index, index >= 0, index < picker.numberOfItems else { return }
        picker.selectItem(at: index)
    }

    @objc private func fashionChanged() {
        let next = CompanionFashionConfig(
            hairstyle: CompanionHairstyle.allCases[max(0, hairstylePicker.indexOfSelectedItem)],
            earStyle: CompanionEarStyle.allCases[max(0, earStylePicker.indexOfSelectedItem)],
            earAccessory: CompanionEarAccessory.allCases[max(0, earAccessoryPicker.indexOfSelectedItem)],
            outfitCollection: CompanionOutfitCollection.allCases[max(0, outfitPicker.indexOfSelectedItem)],
            paletteTheme: CompanionPaletteTheme.allCases[max(0, palettePicker.indexOfSelectedItem)],
            deskAccessory: CompanionDeskAccessory.allCases[max(0, deskAccessoryPicker.indexOfSelectedItem)],
            seasonalCollection: CompanionSeasonalCollection.allCases[max(0, seasonalPicker.indexOfSelectedItem)]
        )
        store.update { $0.setFashion(next, for: self.editingCompanionID) }
    }

    @objc private func environmentChanged() {
        let idx = max(0, environmentPicker.indexOfSelectedItem)
        guard AtelierEnvironmentTheme.allCases.indices.contains(idx) else { return }
        store.update { $0.environmentTheme = AtelierEnvironmentTheme.allCases[idx] }
    }

    @objc private func ergonomicsChanged() {
        store.update {
            $0.animationsPaused = self.pauseMotionCheckbox.state == .on
            $0.dialogueEnabled = self.dialogueCheckbox.state == .on
            $0.notifyOnCompletion = self.completionNotifyCheckbox.state == .on
            $0.notifyOnApproval = self.approvalNotifyCheckbox.state == .on
            $0.maxVisibleWorkstations = self.maxWorkstationsStepper.integerValue
        }
    }
}
