// [LAYER: UI]
import AppKit
import Foundation

/// Lichess / Chess.com-inspired compact Player HUD bar flanking the top and bottom edges of the
/// 8×8 chessboard. Displays piece-color medallion, player name, pooled Glicko-2 ELO + league badge,
/// captured pieces + material advantage, live monospaced chess clock (with low-time crimson highlight),
/// and post-game ELO delta badge.
final class MeowChessPlayerBarView: NSView {
    private let medallionLabel = NSTextField(labelWithString: "♔")
    private let nameLabel = NSTextField(labelWithString: "Player")
    private let ratingPill = NSTextField(labelWithString: "")
    private let deltaBadge = NSTextField(labelWithString: "")
    private let capturedLabel = NSTextField(labelWithString: "")
    private let clockContainer = NSView()
    private let clockLabel = NSTextField(labelWithString: "3:00")

    override init(frame frameRect: NSRect = .zero) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.cornerRadius = 8
        layer?.backgroundColor = MeowNocturnePalette.surfaceElevated.withAlphaComponent(0.76).cgColor
        layer?.borderWidth = 1.0
        layer?.borderColor = MeowNocturnePalette.borderSubtle.cgColor
        buildUI()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        // Explicit lifecycle hygiene (Joyzoning SPI-110)
    }

    private func buildUI() {
        medallionLabel.font = .systemFont(ofSize: 13.5, weight: .semibold)
        medallionLabel.textColor = MeowNocturnePalette.textPearl
        medallionLabel.setContentHuggingPriority(.required, for: .horizontal)

        nameLabel.font = .systemFont(ofSize: 12.0, weight: .semibold)
        nameLabel.textColor = MeowNocturnePalette.textPearl
        nameLabel.lineBreakMode = .byTruncatingTail
        nameLabel.maximumNumberOfLines = 1

        ratingPill.font = .monospacedDigitSystemFont(ofSize: 10.5, weight: .semibold)
        ratingPill.textColor = MeowNocturnePalette.lavenderHighlight
        ratingPill.setContentHuggingPriority(.required, for: .horizontal)

        deltaBadge.font = .monospacedDigitSystemFont(ofSize: 10.5, weight: .bold)
        deltaBadge.isHidden = true
        deltaBadge.setContentHuggingPriority(.required, for: .horizontal)

        capturedLabel.font = .systemFont(ofSize: 11.5, weight: .regular)
        capturedLabel.textColor = MeowNocturnePalette.textSilver
        capturedLabel.lineBreakMode = .byTruncatingTail
        capturedLabel.maximumNumberOfLines = 1

        clockContainer.translatesAutoresizingMaskIntoConstraints = false
        clockContainer.wantsLayer = true
        clockContainer.layer?.cornerRadius = 6
        clockContainer.layer?.backgroundColor = MeowNocturnePalette.canvasBase.cgColor
        clockContainer.layer?.borderWidth = 1.0
        clockContainer.layer?.borderColor = MeowNocturnePalette.borderSubtle.cgColor
        clockContainer.isHidden = true

        clockLabel.translatesAutoresizingMaskIntoConstraints = false
        clockLabel.font = .monospacedDigitSystemFont(ofSize: 13.0, weight: .bold)
        clockLabel.alignment = .right
        clockLabel.textColor = MeowNocturnePalette.textPearl
        clockContainer.addSubview(clockLabel)
        NSLayoutConstraint.activate([
            clockLabel.leadingAnchor.constraint(equalTo: clockContainer.leadingAnchor, constant: 8),
            clockLabel.trailingAnchor.constraint(equalTo: clockContainer.trailingAnchor, constant: -8),
            clockLabel.topAnchor.constraint(equalTo: clockContainer.topAnchor, constant: 3),
            clockLabel.bottomAnchor.constraint(equalTo: clockContainer.bottomAnchor, constant: -3),
            clockContainer.widthAnchor.constraint(greaterThanOrEqualToConstant: 66),
        ])

        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let row = JourneyStyle.stack([
            medallionLabel, nameLabel, ratingPill, deltaBadge, capturedLabel, spacer, clockContainer
        ], vertical: false, spacing: 6)
        row.edgeInsets = NSEdgeInsets(top: 4, left: 10, bottom: 4, right: 8)
        addSubview(row)
        JourneyStyle.pin(row, to: self)
        heightAnchor.constraint(equalToConstant: 32).isActive = true
    }

    func configure(
        color: ChessColor,
        name: String,
        ratingText: String?,
        leagueColor: NSColor? = nil,
        delta: Int? = nil,
        capturedGlyphs: String,
        materialAdvantage: Int,
        clockMs: Int64?,
        isActiveTurn: Bool
    ) {
        medallionLabel.stringValue = color == .white ? "♔" : "♚"
        nameLabel.stringValue = name

        if let ratingText, !ratingText.isEmpty {
            ratingPill.stringValue = ratingText
            ratingPill.textColor = leagueColor ?? MeowNocturnePalette.lavenderHighlight
            ratingPill.isHidden = false
        } else {
            ratingPill.isHidden = true
        }

        if let delta {
            deltaBadge.stringValue = ChessArenaFormatting.signedDelta(delta)
            deltaBadge.textColor = delta > 0
                ? MeowNocturnePalette.emeraldSuccess
                : (delta < 0 ? MeowNocturnePalette.crimsonCheck : MeowNocturnePalette.textMuted)
            deltaBadge.isHidden = false
        } else {
            deltaBadge.isHidden = true
        }

        let advStr = materialAdvantage > 0 ? " +\(materialAdvantage)" : ""
        let capSummary = capturedGlyphs + advStr
        capturedLabel.stringValue = capSummary
        capturedLabel.isHidden = capSummary.isEmpty

        if let ms = clockMs {
            clockContainer.isHidden = false
            clockLabel.stringValue = ChessArenaFormatting.formatClock(ms: ms)
            let lowTime = ms < 15_000
            if isActiveTurn {
                clockContainer.layer?.backgroundColor = (lowTime
                    ? MeowNocturnePalette.crimsonCheck.withAlphaComponent(0.28)
                    : MeowNocturnePalette.violetPrimary.withAlphaComponent(0.24)).cgColor
                clockContainer.layer?.borderColor = (lowTime
                    ? MeowNocturnePalette.crimsonCheck
                    : MeowNocturnePalette.violetPrimary).cgColor
                clockLabel.textColor = lowTime ? MeowNocturnePalette.crimsonCheck : MeowNocturnePalette.textPearl
            } else {
                clockContainer.layer?.backgroundColor = MeowNocturnePalette.canvasBase.cgColor
                clockContainer.layer?.borderColor = MeowNocturnePalette.borderSubtle.cgColor
                clockLabel.textColor = MeowNocturnePalette.textSilver
            }
        } else {
            clockContainer.isHidden = true
        }

        layer?.borderColor = isActiveTurn
            ? MeowNocturnePalette.borderAccent.cgColor
            : MeowNocturnePalette.borderSubtle.cgColor
        setAccessibilityElement(true)
        setAccessibilityLabel("\(name), \(color.name)\(ratingText.map { ", \($0)" } ?? "")\(clockMs.map { ", clock \(ChessArenaFormatting.formatClock(ms: $0))" } ?? "")")
    }
}
