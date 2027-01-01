// [LAYER: PLUMBING]
import AppKit

/// Warm obsidian dark-studio palette and reusable AppKit surface primitives for the Native Home Page.
enum StudioTheme {
    static let railBackground = NSColor(srgbRed: 0.082, green: 0.082, blue: 0.090, alpha: 1.0)
    static let canvasBackground = NSColor(srgbRed: 0.106, green: 0.106, blue: 0.116, alpha: 1.0)
    static let cardBackground = NSColor(srgbRed: 0.129, green: 0.129, blue: 0.141, alpha: 1.0)
    static let elevatedSurface = NSColor(srgbRed: 0.165, green: 0.165, blue: 0.180, alpha: 1.0)
    static let activeNavSurface = NSColor(srgbRed: 0.184, green: 0.184, blue: 0.200, alpha: 1.0)
    static let hairlineBorder = NSColor(srgbRed: 0.208, green: 0.208, blue: 0.231, alpha: 1.0)
    static let warmAccent = NSColor(srgbRed: 0.941, green: 0.678, blue: 0.573, alpha: 1.0)
    static let warmAccentInk = NSColor(srgbRed: 0.090, green: 0.075, blue: 0.068, alpha: 1.0)
    static let mintStatus = NSColor(srgbRed: 0.427, green: 0.820, blue: 0.612, alpha: 1.0)
    static let amberLock = NSColor(srgbRed: 0.961, green: 0.651, blue: 0.137, alpha: 1.0)
    static let coralDanger = NSColor(srgbRed: 0.910, green: 0.416, blue: 0.416, alpha: 1.0)
    static let primaryText = NSColor(srgbRed: 0.945, green: 0.945, blue: 0.953, alpha: 1.0)
    static let secondaryText = NSColor(srgbRed: 0.620, green: 0.624, blue: 0.659, alpha: 1.0)

    static func hexColor(_ hex: String, fallback: NSColor = warmAccent) -> NSColor {
        let clean = hex.trimmingCharacters(in: CharacterSet(charactersIn: "# "))
        guard clean.count == 6, let val = UInt32(clean, radix: 16) else { return fallback }
        let r = CGFloat((val >> 16) & 0xFF) / 255.0
        let g = CGFloat((val >> 8) & 0xFF) / 255.0
        let b = CGFloat(val & 0xFF) / 255.0
        return NSColor(srgbRed: r, green: g, blue: b, alpha: 1.0)
    }

    static func label(
        _ text: String,
        size: CGFloat = 13,
        weight: NSFont.Weight = .regular,
        color: NSColor = primaryText
    ) -> NSTextField {
        let field = NSTextField(wrappingLabelWithString: text)
        field.font = .systemFont(ofSize: size, weight: weight)
        field.textColor = color
        field.isSelectable = false
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return field
    }

    static func card(
        fill: NSColor = cardBackground,
        border: NSColor = hairlineBorder,
        radius: CGFloat = 12
    ) -> NSBox {
        let box = NSBox()
        box.boxType = .custom
        box.titlePosition = .noTitle
        box.fillColor = fill
        box.borderColor = border
        box.borderWidth = 1
        box.cornerRadius = radius
        box.translatesAutoresizingMaskIntoConstraints = false
        return box
    }

    static func rule() -> NSBox {
        let box = NSBox()
        box.boxType = .custom
        box.titlePosition = .noTitle
        box.fillColor = hairlineBorder
        box.borderWidth = 0
        box.translatesAutoresizingMaskIntoConstraints = false
        box.heightAnchor.constraint(equalToConstant: 1).isActive = true
        return box
    }

    static func statusDot(color: NSColor, size: CGFloat = 7) -> NSView {
        let v = NSView()
        v.wantsLayer = true
        v.layer?.backgroundColor = color.cgColor
        v.layer?.cornerRadius = size / 2
        v.translatesAutoresizingMaskIntoConstraints = false
        v.widthAnchor.constraint(equalToConstant: size).isActive = true
        v.heightAnchor.constraint(equalToConstant: size).isActive = true
        return v
    }

    static func pillButton(
        _ title: String,
        symbol: String? = nil,
        fill: NSColor = elevatedSurface,
        textColor: NSColor = primaryText,
        action: @escaping () -> Void
    ) -> StudioActionButton {
        let btn = StudioActionButton(title: title, symbol: symbol, fill: fill, textColor: textColor, action: action)
        return btn
    }

    static func warmCTAButton(_ title: String, symbol: String? = nil, action: @escaping () -> Void) -> StudioActionButton {
        let btn = StudioActionButton(
            title: title,
            symbol: symbol,
            fill: warmAccent,
            textColor: warmAccentInk,
            borderColor: warmAccent,
            height: 38,
            action: action
        )
        return btn
    }
}

/// Top-left-origin document container so vertical `NSScrollView`s anchor content at the top.
final class StudioFlippedView: NSView {
    override var isFlipped: Bool { true }
}

final class StudioActionButton: NSButton {
    private var handler: (() -> Void)?
    private var baseFill: NSColor
    private var baseBorder: NSColor
    private var baseTextColor: NSColor
    private let titleFont: NSFont
    private var isSelectedState = false
    private var isHovering = false
    private var isApplyingStyledTitle = false
    private var isIconOnlyMode = false
    private var storedTitle = ""
    private var hoverTrackingArea: NSTrackingArea?
    private var activeBarView: NSView?
    private var shortcutLabel: NSTextField?
    private let showsActiveBar: Bool

    override var title: String {
        get { storedTitle }
        set {
            storedTitle = newValue
            guard !isApplyingStyledTitle else { return }
            applyStyledTitle(newValue, color: baseTextColor)
        }
    }

    override var intrinsicContentSize: NSSize {
        if isIconOnlyMode {
            let h = frame.height > 0 ? frame.height : 26
            return NSSize(width: max(22, h), height: h)
        }
        let base = super.intrinsicContentSize
        guard base.width != NSView.noIntrinsicMetric else { return base }
        let shortcutPad: CGFloat = shortcutLabel != nil ? 28 : 0
        let horizontalPad: CGFloat = (storedTitle.count <= 1 && image == nil) ? 0 : (alignment == .left ? 14 + shortcutPad : 16)
        return NSSize(width: ceil(base.width + horizontalPad), height: base.height)
    }

    init(
        title: String,
        symbol: String? = nil,
        fill: NSColor = StudioTheme.elevatedSurface,
        textColor: NSColor = StudioTheme.primaryText,
        borderColor: NSColor = StudioTheme.hairlineBorder,
        height: CGFloat = 32,
        alignment: NSTextAlignment = .center,
        iconOnly: Bool = false,
        shortcutHint: String? = nil,
        showsActiveBar: Bool = false,
        action: @escaping () -> Void
    ) {
        self.handler = action
        self.baseFill = fill
        self.baseBorder = borderColor
        self.baseTextColor = textColor
        self.isIconOnlyMode = iconOnly
        self.showsActiveBar = showsActiveBar
        self.titleFont = NSFont.systemFont(ofSize: 12, weight: .medium)
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        isBordered = false
        wantsLayer = true
        layer?.cornerRadius = 7
        layer?.backgroundColor = fill.cgColor
        layer?.borderColor = borderColor.cgColor
        layer?.borderWidth = 1
        self.alignment = iconOnly ? .center : alignment
        lineBreakMode = .byTruncatingTail
        if let symbol, let img = NSImage(systemSymbolName: symbol, accessibilityDescription: title) {
            let cfg = NSImage.SymbolConfiguration(pointSize: iconOnly ? 14 : 12.5, weight: .medium, scale: .medium)
            image = img.withSymbolConfiguration(cfg) ?? img
            imagePosition = iconOnly ? .imageOnly : .imageLeading
            imageHugsTitle = !iconOnly && alignment == .center
            contentTintColor = textColor
        }
        if showsActiveBar {
            let bar = NSView()
            bar.translatesAutoresizingMaskIntoConstraints = false
            bar.wantsLayer = true
            bar.layer?.backgroundColor = StudioTheme.warmAccent.cgColor
            bar.layer?.cornerRadius = 1.5
            bar.isHidden = true
            addSubview(bar)
            NSLayoutConstraint.activate([
                bar.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
                bar.centerYAnchor.constraint(equalTo: centerYAnchor),
                bar.widthAnchor.constraint(equalToConstant: 2.5),
                bar.heightAnchor.constraint(equalToConstant: max(12, height - 14))
            ])
            activeBarView = bar
        }
        if let shortcutHint, !shortcutHint.isEmpty {
            let lbl = NSTextField(labelWithString: shortcutHint)
            lbl.translatesAutoresizingMaskIntoConstraints = false
            lbl.font = .monospacedSystemFont(ofSize: 10.5, weight: .medium)
            lbl.textColor = StudioTheme.secondaryText.withAlphaComponent(0.85)
            lbl.alignment = .right
            lbl.isHidden = iconOnly
            addSubview(lbl)
            NSLayoutConstraint.activate([
                lbl.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
                lbl.centerYAnchor.constraint(equalTo: centerYAnchor)
            ])
            shortcutLabel = lbl
        }
        applyStyledTitle(title, color: textColor)
        target = self
        self.action = #selector(pressed)
        heightAnchor.constraint(equalToConstant: height).isActive = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    func setIconOnly(_ iconOnly: Bool, symbolPointSize: CGFloat = 14) {
        isIconOnlyMode = iconOnly
        shortcutLabel?.isHidden = iconOnly
        if image != nil {
            imagePosition = iconOnly ? .imageOnly : .imageLeading
            alignment = iconOnly ? .center : .left
            if let currentImage = image {
                let cfg = NSImage.SymbolConfiguration(pointSize: iconOnly ? symbolPointSize : 12.5, weight: .medium, scale: .medium)
                image = currentImage.withSymbolConfiguration(cfg) ?? currentImage
            }
        }
        applyStyledTitle(title, color: baseTextColor)
        invalidateIntrinsicContentSize()
    }

    func setStyledTitle(_ newTitle: String, textColor: NSColor? = nil, fill: NSColor? = nil, borderColor: NSColor? = nil) {
        if let textColor { baseTextColor = textColor }
        if let fill { baseFill = fill }
        if let borderColor { baseBorder = borderColor }
        applyStyledTitle(newTitle, color: baseTextColor)
        refreshSurface()
    }

    private func applyStyledTitle(_ text: String, color: NSColor) {
        storedTitle = text
        isApplyingStyledTitle = true
        defer { isApplyingStyledTitle = false }
        if isIconOnlyMode && image != nil {
            super.title = ""
            attributedTitle = NSAttributedString(string: "")
            imagePosition = .imageOnly
        } else {
            let style = NSMutableParagraphStyle()
            style.alignment = alignment
            style.lineBreakMode = .byTruncatingTail
            let attrs: [NSAttributedString.Key: Any] = [
                .font: titleFont,
                .foregroundColor: color,
                .paragraphStyle: style
            ]
            super.title = text
            attributedTitle = NSAttributedString(string: text, attributes: attrs)
            imagePosition = image != nil ? .imageLeading : .noImage
            imageHugsTitle = image != nil && alignment == .center
        }
        contentTintColor = color
        setAccessibilityLabel(text.trimmingCharacters(in: .whitespaces))
        invalidateIntrinsicContentSize()
    }

    func setSelectedAppearance(_ selected: Bool) {
        isSelectedState = selected
        activeBarView?.isHidden = !selected
        refreshSurface()
    }

    private func refreshSurface() {
        let fill: NSColor
        let border: NSColor
        if isSelectedState {
            fill = StudioTheme.activeNavSurface
            border = StudioTheme.hairlineBorder
        } else if isHovering {
            fill = baseFill == .clear ? StudioTheme.elevatedSurface.withAlphaComponent(0.75) : baseFill.blended(withFraction: 0.14, of: .white) ?? baseFill
            border = baseBorder == .clear ? StudioTheme.hairlineBorder.withAlphaComponent(0.6) : baseBorder
        } else {
            fill = baseFill
            border = baseBorder
        }
        layer?.backgroundColor = fill.cgColor
        layer?.borderColor = border.cgColor
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let hoverTrackingArea { removeTrackingArea(hoverTrackingArea) }
        let area = NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self, userInfo: nil)
        addTrackingArea(area)
        hoverTrackingArea = area
    }

    override func mouseEntered(with event: NSEvent) {
        isHovering = true
        refreshSurface()
    }

    override func mouseExited(with event: NSEvent) {
        isHovering = false
        refreshSurface()
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .pointingHand)
    }

    @objc private func pressed() { handler?() }
    func dispose() {
        if let hoverTrackingArea { removeTrackingArea(hoverTrackingArea); self.hoverTrackingArea = nil }
        target = nil; action = nil; handler = nil
    }
}
