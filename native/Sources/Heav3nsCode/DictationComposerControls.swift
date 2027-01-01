// [LAYER: UI]
import AppKit
import Foundation

/// Familiar composer microphone button supporting left-click toggle dictation and right-click Voice & Speech menu.
final class VoiceMicButton: NSButton {
    var buildContextMenu: (() -> NSMenu)?

    override func rightMouseDown(with event: NSEvent) {
        if let menu = buildContextMenu?() {
            NSMenu.popUpContextMenu(menu, with: event, for: self)
        } else {
            super.rightMouseDown(with: event)
        }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        buildContextMenu?()
    }

    func dispose() {
        buildContextMenu = nil
    }
}

/// Compact 7-bar real-time voice amplitude waveform for the chat prompt bar.
/// Driven directly by live microphone RMS samples (zero background timers when idle!)
/// and respects macOS Reduce Motion with a calm static indicator.
final class DictationWaveformView: NSView {
    private var barLevels: [CGFloat] = [0.18, 0.22, 0.28, 0.34, 0.28, 0.22, 0.18]
    private var phaseCounter: Int = 0
    var reduceMotionOverride: Bool?

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: 42).isActive = true
        heightAnchor.constraint(equalToConstant: 18).isActive = true
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        // Explicit lifecycle hook per Joyzoning SPI-110
    }

    func pushLevel(_ normalizedLevel: Float) {
        let clamped = CGFloat(max(0.0, min(1.0, normalizedLevel)))
        let reduced = reduceMotionOverride ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if reduced {
            barLevels = Array(repeating: max(0.24, clamped), count: 7)
            needsDisplay = true
            return
        }
        phaseCounter &+= 1
        let weights: [CGFloat] = [0.46, 0.72, 0.92, 1.0, 0.88, 0.68, 0.44]
        for i in 0..<7 {
            let ripple = 0.84 + 0.16 * sin(CGFloat(phaseCounter) * 0.45 + CGFloat(i) * 0.85)
            let target = max(0.16, min(1.0, clamped * weights[i] * ripple + 0.12))
            barLevels[i] = barLevels[i] * 0.42 + target * 0.58
        }
        needsDisplay = true
    }

    func reset() {
        barLevels = [0.18, 0.22, 0.28, 0.34, 0.28, 0.22, 0.18]
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext, bounds.width > 12, bounds.height > 8 else { return }
        let count = barLevels.count
        let barW: CGFloat = 3.0
        let gap: CGFloat = 3.0
        let totalW = CGFloat(count) * barW + CGFloat(count - 1) * gap
        let startX = (bounds.width - totalW) * 0.5
        let maxH = bounds.height - 2

        ctx.saveGState()
        for i in 0..<count {
            let h = max(3.5, maxH * barLevels[i])
            let x = startX + CGFloat(i) * (barW + gap)
            let y = (bounds.height - h) * 0.5
            let pill = NSBezierPath(roundedRect: NSRect(x: x, y: y, width: barW, height: h), xRadius: barW * 0.5, yRadius: barW * 0.5)
            let color = (i >= 2 && i <= 4)
                ? NSColor.systemRed.withAlphaComponent(0.92)
                : NSColor.systemRed.withAlphaComponent(0.62)
            color.setFill()
            pill.fill()
        }
        ctx.restoreGState()
    }
}

/// Unified inline voice status pill inside `composerBottomBar` (0pt when idle).
/// Surfaces either live STT dictation (waveform + timer + Cancel) OR active TTS read-aloud (Pause/Resume + Stop).
final class DictationInlineStatusPill: NSStackView {
    var onCancelDictation: (() -> Void)?
    var onTogglePauseTTS: (() -> Void)?
    var onStopTTS: (() -> Void)?

    let waveform = DictationWaveformView()
    private let speakerIcon = NSImageView()
    private let label = JourneyStyle.label("Listening…", size: 11, weight: .medium)
    private lazy var pauseTTSButton = JourneyButton("Pause") { [weak self] in self?.onTogglePauseTTS?() }
    private lazy var stopOrCancelButton = JourneyButton("Cancel") { [weak self] in self?.handleTrailingAction() }

    private var showingTTS: Bool = false

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        orientation = .horizontal
        alignment = .centerY
        spacing = 6
        edgeInsets = NSEdgeInsets(top: 2, left: 8, bottom: 2, right: 6)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.cornerRadius = 6
        layer?.borderWidth = 0.8

        speakerIcon.image = NSImage(systemSymbolName: "speaker.wave.2.fill", accessibilityDescription: "Reading Aloud")
        speakerIcon.contentTintColor = .controlAccentColor
        speakerIcon.widthAnchor.constraint(equalToConstant: 14).isActive = true
        speakerIcon.heightAnchor.constraint(equalToConstant: 14).isActive = true
        speakerIcon.isHidden = true

        label.font = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
        label.maximumNumberOfLines = 1
        label.lineBreakMode = .byTruncatingTail

        pauseTTSButton.controlSize = .mini
        pauseTTSButton.isHidden = true
        stopOrCancelButton.controlSize = .mini

        [waveform, speakerIcon, label, pauseTTSButton, stopOrCancelButton].forEach(addArrangedSubview)
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        waveform.dispose()
        onCancelDictation = nil
        onTogglePauseTTS = nil
        onStopTTS = nil
    }

    private func handleTrailingAction() {
        if showingTTS { onStopTTS?() }
        else { onCancelDictation?() }
    }

    func update(dictation: SpeechDictationState, synthesis: SpeechSynthesisState) {
        // Active dictation always takes priority in the inline slot
        switch dictation {
        case .requestingPermission:
            showingTTS = false
            applyTint(.systemRed)
            waveform.isHidden = true
            speakerIcon.isHidden = true
            pauseTTSButton.isHidden = true
            label.stringValue = "Requesting microphone…"
            stopOrCancelButton.title = "Cancel"
            stopOrCancelButton.isHidden = false
            isHidden = false
            return
        case .listening(let elapsed, let onDevice):
            showingTTS = false
            applyTint(.systemRed)
            waveform.isHidden = false
            speakerIcon.isHidden = true
            pauseTTSButton.isHidden = true
            let prefix = onDevice ? "On-device" : "Listening"
            label.stringValue = "\(prefix) · \(SpeechTranscriptComposer.formatElapsed(elapsed))"
            stopOrCancelButton.title = "Cancel"
            stopOrCancelButton.toolTip = "Cancel voice dictation and restore previous draft (Esc)"
            stopOrCancelButton.isHidden = false
            isHidden = false
            return
        case .finalizing:
            showingTTS = false
            applyTint(.systemOrange)
            waveform.isHidden = true
            speakerIcon.isHidden = true
            pauseTTSButton.isHidden = true
            label.stringValue = "Finalizing…"
            stopOrCancelButton.isHidden = true
            isHidden = false
            return
        case .idle, .error:
            waveform.reset()
        }

        // Otherwise show TTS read-aloud controls if actively speaking/paused
        switch synthesis {
        case .speaking(let preview):
            showingTTS = true
            applyTint(.controlAccentColor)
            waveform.isHidden = true
            speakerIcon.isHidden = false
            label.stringValue = "Reading: \(preview)"
            pauseTTSButton.title = "Pause"
            pauseTTSButton.isHidden = false
            stopOrCancelButton.title = "Stop"
            stopOrCancelButton.toolTip = "Stop reading aloud (Esc)"
            stopOrCancelButton.isHidden = false
            isHidden = false
        case .paused(let preview):
            showingTTS = true
            applyTint(.controlAccentColor)
            waveform.isHidden = true
            speakerIcon.isHidden = false
            label.stringValue = "Paused: \(preview)"
            pauseTTSButton.title = "Resume"
            pauseTTSButton.isHidden = false
            stopOrCancelButton.title = "Stop"
            stopOrCancelButton.isHidden = false
            isHidden = false
        case .idle:
            showingTTS = false
            isHidden = true
        }
    }

    private func applyTint(_ color: NSColor) {
        label.textColor = color
        layer?.backgroundColor = color.withAlphaComponent(0.11).cgColor
        layer?.borderColor = color.withAlphaComponent(0.32).cgColor
    }
}
