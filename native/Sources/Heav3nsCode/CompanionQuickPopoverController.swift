// [LAYER: UI]
import AppKit
import Foundation

/// Lightweight, transient native NSPopover anchored directly to the merged workspace header.
/// Lets users switch companions, customize Meow/ACC fashion, switch attention modes, pause motion,
/// or launch full-center 8×8 Chess without EVER leaving the chat interface or opening a modal window.
final class CompanionQuickPopoverController: NSViewController {
    var onOpenChess: (() -> Void)?
    var onOpenWorkstations: (() -> Void)?

    private let store: CompanionPreferencesStore
    private let registry: WorkspaceCompanionRegistry
    private var workspaceID: String = ""

    private var avatarButtons = [CompanionID: NSButton]()
    private let activeCompanionLabel = JourneyStyle.label("", size: 12, weight: .semibold)
    private let outfitPicker = NSPopUpButton()
    private let palettePicker = NSPopUpButton()
    private let earAccessoryPicker = NSPopUpButton()
    private let environmentPicker = NSPopUpButton()
    private let deskPropPicker = NSPopUpButton()
    private let modeControl = NSSegmentedControl(
        labels: ["Quiet", "Focus", "Companion", "Interactive"],
        trackingMode: .selectOne,
        target: nil,
        action: nil
    )
    private let pauseMotionToggle = NSButton(checkboxWithTitle: "Pause motion", target: nil, action: nil)
    private let dialogueToggle = NSButton(checkboxWithTitle: "Whispers", target: nil, action: nil)
    private lazy var chessButton = JourneyButton("Play Chess", symbol: "checkerboard.rectangle") { [weak self] in
        self?.onOpenChess?()
    }
    private lazy var workstationsButton = JourneyButton("Workstations", symbol: "square.grid.2x2") { [weak self] in
        self?.onOpenWorkstations?()
    }
    private let timingDetailLabel = JourneyStyle.label("", size: 10.5, secondary: true)

    private var prefsObserver: NSObjectProtocol?

    init(store: CompanionPreferencesStore = .shared, registry: WorkspaceCompanionRegistry = .shared) {
        self.store = store
        self.registry = registry
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        if let prefsObserver {
            NotificationCenter.default.removeObserver(prefsObserver)
            self.prefsObserver = nil
        }
        onOpenChess = nil
        onOpenWorkstations = nil
    }

    override func loadView() {
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 344, height: 310))
        view = root
        buildUI()
        prefsObserver = NotificationCenter.default.addObserver(
            forName: .companionPreferencesDidChange,
            object: store,
            queue: .main
        ) { [weak self] _ in
            self?.refresh()
        }
    }

    func configure(workspaceID: String, snapshot: ExecutionTelemetrySnapshot) {
        self.workspaceID = workspaceID
        _ = view // Ensure view is loaded
        let detailed = snapshot.timing.detailedSummary
        timingDetailLabel.stringValue = detailed
        timingDetailLabel.isHidden = !snapshot.timing.hasRecordedTiming
        let activeCount = registry.allEntries.count
        workstationsButton.title = "\(activeCount) Tasks"
        workstationsButton.isHidden = activeCount <= 1
        refresh()
    }

    private func buildUI() {
        // 1. 6-Companion 1-Click Portrait Row
        let rosterRow = NSStackView()
        rosterRow.orientation = .horizontal
        rosterRow.spacing = 6
        rosterRow.distribution = .fillEqually

        for profile in CompanionCatalog.roster {
            let btn = NSButton(title: "", target: self, action: #selector(companionPicked(_:)))
            btn.tag = CompanionID.allCases.firstIndex(of: profile.id) ?? 0
            btn.isBordered = false
            btn.wantsLayer = true
            btn.layer?.cornerRadius = 8
            btn.layer?.masksToBounds = true
            btn.imageScaling = .scaleProportionallyUpOrDown
            btn.image = CompanionAssetResolver.shared.portrait(for: profile, expression: .resting)
                ?? NSImage(systemSymbolName: "cat.fill", accessibilityDescription: profile.name)
            btn.toolTip = "\(profile.name) — \(profile.roleTitle)"
            btn.setAccessibilityLabel("Switch companion to \(profile.name), \(profile.roleTitle)")
            btn.widthAnchor.constraint(equalToConstant: 46).isActive = true
            btn.heightAnchor.constraint(equalToConstant: 46).isActive = true
            avatarButtons[profile.id] = btn
            rosterRow.addArrangedSubview(btn)
        }

        // 2. Compact Modular Fashion Pickers
        configurePicker(outfitPicker, titles: CompanionOutfitCollection.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(palettePicker, titles: CompanionPaletteTheme.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(earAccessoryPicker, titles: CompanionEarAccessory.allCases.map(\.label), action: #selector(fashionChanged))
        configurePicker(environmentPicker, titles: AtelierEnvironmentTheme.allCases.map(\.label), action: #selector(environmentChanged))
        configurePicker(deskPropPicker, titles: CompanionDeskAccessory.allCases.map(\.label), action: #selector(fashionChanged))

        let fashionRow1 = JourneyStyle.stack([
            compactField("Collection", outfitPicker),
            compactField("Palette", palettePicker)
        ], vertical: false, spacing: 8)
        fashionRow1.distribution = .fillEqually

        let fashionRow2 = JourneyStyle.stack([
            compactField("Ear Accent", earAccessoryPicker),
            compactField("Desk Prop", deskPropPicker)
        ], vertical: false, spacing: 8)
        fashionRow2.distribution = .fillEqually

        let envRow = compactField("Environment", environmentPicker)

        // 3. Attention Mode & Motion Controls
        modeControl.controlSize = .small
        modeControl.segmentDistribution = .fillEqually
        modeControl.target = self
        modeControl.action = #selector(modeChanged)
        modeControl.setAccessibilityLabel("Attention mode")

        pauseMotionToggle.controlSize = .small
        pauseMotionToggle.target = self; pauseMotionToggle.action = #selector(togglesChanged)
        dialogueToggle.controlSize = .small
        dialogueToggle.target = self; dialogueToggle.action = #selector(togglesChanged)

        chessButton.controlSize = .small
        chessButton.toolTip = "Open full-size 8×8 Chess in the center pane while keeping live updates in the right sidebar"
        workstationsButton.controlSize = .small
        workstationsButton.isHidden = true

        let footer = JourneyStyle.stack([pauseMotionToggle, dialogueToggle, NSView(), workstationsButton, chessButton], vertical: false, spacing: 6)

        timingDetailLabel.maximumNumberOfLines = 4
        timingDetailLabel.font = .monospacedDigitSystemFont(ofSize: 10.5, weight: .regular)

        let stack = JourneyStyle.stack([
            activeCompanionLabel,
            rosterRow,
            JourneyStyle.rule(),
            fashionRow1,
            fashionRow2,
            envRow,
            JourneyStyle.rule(),
            modeControl,
            footer,
            timingDetailLabel
        ], vertical: true, spacing: 8)
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14)
        for child in stack.arrangedSubviews {
            child.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -28).isActive = true
        }
        view.addSubview(stack)
        JourneyStyle.pin(stack, to: view)
        preferredContentSize = NSSize(width: 344, height: 326)
    }

    private func configurePicker(_ picker: NSPopUpButton, titles: [String], action: Selector) {
        picker.addItems(withTitles: titles)
        picker.controlSize = .small
        picker.target = self
        picker.action = action
    }

    private func compactField(_ title: String, _ control: NSView) -> NSView {
        let lbl = JourneyStyle.label(title, size: 10, weight: .medium, secondary: true)
        let s = JourneyStyle.stack([lbl, control], vertical: true, spacing: 2)
        control.widthAnchor.constraint(equalTo: s.widthAnchor).isActive = true
        return s
    }

    func refresh() {
        let prefs = store.preferences
        let cid = prefs.companionID(for: workspaceID.isEmpty ? nil : workspaceID)
        let profile = cid.profile
        let fashion = prefs.fashion(for: cid)

        activeCompanionLabel.stringValue = "\(profile.name) · \(profile.roleTitle)"

        for (id, btn) in avatarButtons {
            let selected = id == cid
            btn.layer?.borderWidth = selected ? 2.2 : 1.0
            btn.layer?.borderColor = (selected ? fashion.paletteTheme.accentColor : NSColor.separatorColor).cgColor
            btn.alphaValue = selected ? 1.0 : 0.72
        }

        select(outfitPicker, CompanionOutfitCollection.allCases.firstIndex(of: fashion.outfitCollection))
        select(palettePicker, CompanionPaletteTheme.allCases.firstIndex(of: fashion.paletteTheme))
        select(earAccessoryPicker, CompanionEarAccessory.allCases.firstIndex(of: fashion.earAccessory))
        select(deskPropPicker, CompanionDeskAccessory.allCases.firstIndex(of: fashion.deskAccessory))
        select(environmentPicker, AtelierEnvironmentTheme.allCases.firstIndex(of: prefs.environmentTheme))

        let modeMap: [AttentionMode] = [.quiet, .focus, .companion, .interactive]
        if let idx = modeMap.firstIndex(of: prefs.attentionMode) {
            modeControl.selectedSegment = idx
        } else {
            modeControl.selectedSegment = 2
        }

        pauseMotionToggle.state = prefs.animationsPaused ? .on : .off
        dialogueToggle.state = prefs.dialogueEnabled ? .on : .off
    }

    private func select(_ picker: NSPopUpButton, _ index: Int?) {
        guard let index, index >= 0, index < picker.numberOfItems else { return }
        picker.selectItem(at: index)
    }

    @objc private func companionPicked(_ sender: NSButton) {
        guard CompanionID.allCases.indices.contains(sender.tag) else { return }
        let picked = CompanionID.allCases[sender.tag]
        store.update { $0.assignCompanion(picked, to: self.workspaceID.isEmpty ? nil : self.workspaceID) }
    }

    @objc private func fashionChanged() {
        let cid = store.preferences.companionID(for: workspaceID.isEmpty ? nil : workspaceID)
        var current = store.preferences.fashion(for: cid)
        current.outfitCollection = CompanionOutfitCollection.allCases[max(0, outfitPicker.indexOfSelectedItem)]
        current.paletteTheme = CompanionPaletteTheme.allCases[max(0, palettePicker.indexOfSelectedItem)]
        current.earAccessory = CompanionEarAccessory.allCases[max(0, earAccessoryPicker.indexOfSelectedItem)]
        current.deskAccessory = CompanionDeskAccessory.allCases[max(0, deskPropPicker.indexOfSelectedItem)]
        store.update { $0.setFashion(current, for: cid) }
    }

    @objc private func environmentChanged() {
        let idx = max(0, environmentPicker.indexOfSelectedItem)
        guard AtelierEnvironmentTheme.allCases.indices.contains(idx) else { return }
        store.update { $0.environmentTheme = AtelierEnvironmentTheme.allCases[idx] }
    }

    @objc private func modeChanged() {
        let modeMap: [AttentionMode] = [.quiet, .focus, .companion, .interactive]
        guard modeMap.indices.contains(modeControl.selectedSegment) else { return }
        store.update { $0.attentionMode = modeMap[self.modeControl.selectedSegment] }
    }

    @objc private func togglesChanged() {
        store.update {
            $0.animationsPaused = self.pauseMotionToggle.state == .on
            $0.dialogueEnabled = self.dialogueToggle.state == .on
        }
    }
}
