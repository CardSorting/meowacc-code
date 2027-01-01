// [LAYER: UI]
import AppKit

/// Discord-server-style Project icon row for the left navigation rail:
/// - Collapsed (`60pt` rail): centered `34×34` rounded server squircle (circle when idle, squircle
///   when active) with monogram initials, left active pill bar, and stage dot.
/// - Expanded (`184pt` rail): `26×26` server squircle + project title + stage subtitle/dot.
final class ProjectServerIconButton: NSView {
    let projectId: String
    let displayTitle: String

    private var onTap: (() -> Void)?
    private var onOpenFolder: (() -> Void)?
    private var onRename: (() -> Void)?
    private var onArchive: (() -> Void)?
    private let activeBar = NSView()
    private let iconBadge = NSView()
    private let monogramLabel = NSTextField(labelWithString: "")
    private let stageDot = NSView()
    private let titleLabel = StudioTheme.label("", size: 12, weight: .medium, color: StudioTheme.primaryText)
    private let stageLabel = StudioTheme.label("", size: 10, color: StudioTheme.secondaryText)
    private let textStack = NSStackView()
    private let rowStack = NSStackView()
    private var iconWidthConstraint: NSLayoutConstraint?
    private var iconHeightConstraint: NSLayoutConstraint?
    private var barHeightConstraint: NSLayoutConstraint?
    private var isSelectedState: Bool
    private var isHoveredState = false
    private var isCollapsedState: Bool
    private var hoverTrackingArea: NSTrackingArea?
    private let accentColor: NSColor
    private let stageColor: NSColor?

    init(
        projectId: String,
        title: String,
        monogram: String,
        stageText: String,
        accentHex: String,
        stageColor: NSColor?,
        isSelected: Bool,
        isCollapsed: Bool,
        onTap: @escaping () -> Void,
        onOpenFolder: (() -> Void)? = nil,
        onRename: (() -> Void)? = nil,
        onArchive: (() -> Void)? = nil
    ) {
        self.projectId = projectId
        self.displayTitle = title
        self.isSelectedState = isSelected
        self.isCollapsedState = isCollapsed
        self.accentColor = Self.color(fromHex: accentHex)
        self.stageColor = stageColor
        self.onTap = onTap
        self.onOpenFolder = onOpenFolder
        self.onRename = onRename
        self.onArchive = onArchive
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.cornerRadius = 8
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(title)
        toolTip = stageText.isEmpty ? title : "\(title) · \(stageText)"
        buildUI(monogram: monogram, title: title, stageText: stageText)
        applyAppearance()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    private func buildUI(monogram: String, title: String, stageText: String) {
        activeBar.translatesAutoresizingMaskIntoConstraints = false
        activeBar.wantsLayer = true
        activeBar.layer?.cornerRadius = 1.5
        addSubview(activeBar)

        iconBadge.translatesAutoresizingMaskIntoConstraints = false
        iconBadge.wantsLayer = true
        let badgeSize: CGFloat = isCollapsedState ? 34 : 26
        let iw = iconBadge.widthAnchor.constraint(equalToConstant: badgeSize)
        let ih = iconBadge.heightAnchor.constraint(equalToConstant: badgeSize)
        iw.isActive = true
        ih.isActive = true
        iconWidthConstraint = iw
        iconHeightConstraint = ih

        monogramLabel.stringValue = monogram
        monogramLabel.alignment = .center
        monogramLabel.font = .systemFont(ofSize: isCollapsedState ? 12 : 10.5, weight: .bold)
        monogramLabel.textColor = .white
        monogramLabel.translatesAutoresizingMaskIntoConstraints = false
        iconBadge.addSubview(monogramLabel)
        NSLayoutConstraint.activate([
            monogramLabel.centerXAnchor.constraint(equalTo: iconBadge.centerXAnchor),
            monogramLabel.centerYAnchor.constraint(equalTo: iconBadge.centerYAnchor)
        ])

        stageDot.translatesAutoresizingMaskIntoConstraints = false
        stageDot.wantsLayer = true
        stageDot.layer?.cornerRadius = 4
        stageDot.layer?.borderWidth = 1.5
        stageDot.layer?.borderColor = StudioTheme.railBackground.cgColor
        iconBadge.addSubview(stageDot)
        NSLayoutConstraint.activate([
            stageDot.widthAnchor.constraint(equalToConstant: 8),
            stageDot.heightAnchor.constraint(equalToConstant: 8),
            stageDot.trailingAnchor.constraint(equalTo: iconBadge.trailingAnchor, constant: 1),
            stageDot.bottomAnchor.constraint(equalTo: iconBadge.bottomAnchor, constant: 1)
        ])

        titleLabel.stringValue = title
        titleLabel.maximumNumberOfLines = 1
        titleLabel.lineBreakMode = .byTruncatingTail
        stageLabel.stringValue = stageText
        stageLabel.maximumNumberOfLines = 1
        stageLabel.lineBreakMode = .byTruncatingTail
        stageLabel.isHidden = stageText.isEmpty

        textStack.orientation = .vertical
        textStack.alignment = .leading
        textStack.spacing = 1
        textStack.translatesAutoresizingMaskIntoConstraints = false
        textStack.addArrangedSubview(titleLabel)
        textStack.addArrangedSubview(stageLabel)
        textStack.isHidden = isCollapsedState

        rowStack.orientation = .horizontal
        rowStack.alignment = .centerY
        rowStack.spacing = 8
        rowStack.translatesAutoresizingMaskIntoConstraints = false
        rowStack.addArrangedSubview(iconBadge)
        rowStack.addArrangedSubview(textStack)
        addSubview(rowStack)

        let bh = activeBar.heightAnchor.constraint(equalToConstant: isSelectedState ? 20 : 0)
        barHeightConstraint = bh
        let rowHeight: CGFloat = isCollapsedState ? 40 : 34
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: rowHeight),
            activeBar.leadingAnchor.constraint(equalTo: leadingAnchor),
            activeBar.centerYAnchor.constraint(equalTo: centerYAnchor),
            activeBar.widthAnchor.constraint(equalToConstant: 3),
            bh
        ])
        if isCollapsedState {
            NSLayoutConstraint.activate([
                rowStack.centerXAnchor.constraint(equalTo: centerXAnchor),
                rowStack.centerYAnchor.constraint(equalTo: centerYAnchor)
            ])
        } else {
            NSLayoutConstraint.activate([
                rowStack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 7),
                rowStack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
                rowStack.centerYAnchor.constraint(equalTo: centerYAnchor)
            ])
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = hoverTrackingArea {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        hoverTrackingArea = area
    }

    override func mouseEntered(with event: NSEvent) {
        isHoveredState = true
        applyAppearance()
    }

    override func mouseExited(with event: NSEvent) {
        isHoveredState = false
        applyAppearance()
    }

    private func applyAppearance() {
        let badgeSize: CGFloat = isCollapsedState ? 34 : 26
        let activeOrHovered = isSelectedState || isHoveredState
        iconBadge.layer?.backgroundColor = (activeOrHovered ? accentColor : accentColor.withAlphaComponent(0.78)).cgColor
        // Classic Discord server icon morph: circle when idle, crisp squircle on hover or selection!
        iconBadge.layer?.cornerRadius = activeOrHovered ? (isCollapsedState ? 11 : 8) : (badgeSize / 2)
        iconBadge.layer?.borderWidth = isSelectedState ? 1.5 : (isHoveredState ? 1.0 : 0)
        iconBadge.layer?.borderColor = NSColor.white.withAlphaComponent(isSelectedState ? 0.35 : 0.2).cgColor

        activeBar.isHidden = !activeOrHovered
        activeBar.layer?.backgroundColor = (isSelectedState ? (stageColor ?? StudioTheme.warmAccent) : StudioTheme.secondaryText).cgColor
        barHeightConstraint?.constant = isSelectedState ? (isCollapsedState ? 22 : 18) : (isHoveredState ? 10 : 0)

        layer?.backgroundColor = (!isCollapsedState && activeOrHovered)
            ? StudioTheme.activeNavSurface.withAlphaComponent(isSelectedState ? 1.0 : 0.55).cgColor
            : NSColor.clear.cgColor
        titleLabel.textColor = activeOrHovered ? StudioTheme.primaryText : StudioTheme.secondaryText

        if let stageColor {
            stageDot.isHidden = false
            stageDot.layer?.backgroundColor = stageColor.cgColor
        } else {
            stageDot.isHidden = true
        }
    }

    override func mouseDown(with event: NSEvent) {
        onTap?()
    }

    /// Discord-style server right-click context menu: Open Folder, Rename, Archive.
    func buildContextMenu() -> NSMenu? {
        guard onOpenFolder != nil || onRename != nil || onArchive != nil else { return nil }
        let menu = NSMenu(title: displayTitle)
        if onOpenFolder != nil {
            let openItem = NSMenuItem(title: "Open Folder in Finder", action: #selector(ctxOpenFolder), keyEquivalent: "")
            openItem.target = self
            menu.addItem(openItem)
        }
        if onRename != nil {
            let renameItem = NSMenuItem(title: "Rename Project…", action: #selector(ctxRename), keyEquivalent: "")
            renameItem.target = self
            menu.addItem(renameItem)
        }
        if onArchive != nil {
            if !menu.items.isEmpty { menu.addItem(.separator()) }
            let archiveItem = NSMenuItem(title: "Archive '\(displayTitle)'", action: #selector(ctxArchive), keyEquivalent: "")
            archiveItem.target = self
            menu.addItem(archiveItem)
        }
        return menu
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        buildContextMenu()
    }

    @objc private func ctxOpenFolder() { onOpenFolder?() }
    @objc private func ctxRename() { onRename?() }
    @objc private func ctxArchive() { onArchive?() }

    override func accessibilityPerformPress() -> Bool {
        onTap?()
        return true
    }

    func dispose() {
        onTap = nil
        onOpenFolder = nil
        onRename = nil
        onArchive = nil
        if let existing = hoverTrackingArea {
            removeTrackingArea(existing)
            hoverTrackingArea = nil
        }
        iconWidthConstraint = nil
        iconHeightConstraint = nil
        barHeightConstraint = nil
    }

    private static func color(fromHex hex: String) -> NSColor {
        let clean = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        guard clean.count == 6, let rgb = UInt64(clean, radix: 16) else {
            return StudioTheme.warmAccent
        }
        let r = CGFloat((rgb >> 16) & 0xFF) / 255.0
        let g = CGFloat((rgb >> 8) & 0xFF) / 255.0
        let b = CGFloat(rgb & 0xFF) / 255.0
        return NSColor(srgbRed: r, green: g, blue: b, alpha: 1.0)
    }
}
