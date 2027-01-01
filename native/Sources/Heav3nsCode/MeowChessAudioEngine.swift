// [LAYER: INFRASTRUCTURE]
import AppKit
import Foundation

enum ChessSoundCue: String, CaseIterable {
    case move
    case capture
    case castle
    case check
    case checkmate
    case puzzleSolved
    case uiClick
    case companionReact
    case lowTime

    var systemSoundName: NSSound.Name {
        switch self {
        case .move: return NSSound.Name("Tink")
        case .capture: return NSSound.Name("Pop")
        case .castle: return NSSound.Name("Morse")
        case .check: return NSSound.Name("Hero")
        case .checkmate, .puzzleSolved: return NSSound.Name("Glass")
        case .uiClick: return NSSound.Name("Submarine")
        case .companionReact: return NSSound.Name("Purr")
        case .lowTime: return NSSound.Name("Ping")
        }
    }

    var relativeGain: Float {
        switch self {
        case .move: return 0.55
        case .capture: return 0.72
        case .castle: return 0.65
        case .check: return 0.75
        case .checkmate, .puzzleSolved: return 0.85
        case .uiClick: return 0.35
        case .companionReact: return 0.45
        case .lowTime: return 0.62
        }
    }
}

/// Cohesive, rate-limited, leak-free audio controller for Meow/ACC Chess.
/// Prevents overlapping sound accumulation, respects user volume/mute settings,
/// and stays completely silent in headless test / integration-probe environments.
final class MeowChessAudioEngine {
    static let shared = MeowChessAudioEngine()

    var isEnabled: Bool = true
    var volume: Float = 0.7 {
        didSet { volume = max(0.0, min(1.0, volume)) }
    }

    private var cachedSounds = [ChessSoundCue: NSSound]()
    private var lastPlayedAt: TimeInterval = 0
    private let minIntervalSeconds: TimeInterval = 0.045

    init() {}

    deinit { dispose() }

    func dispose() {
        for sound in cachedSounds.values {
            sound.stop()
        }
        cachedSounds.removeAll()
    }

    func play(_ cue: ChessSoundCue) {
        guard isEnabled, volume > 0.01 else { return }
        guard !ProcessInfo.processInfo.arguments.contains("--integration-probe"),
              NSClassFromString("XCTestCase") == nil else { return }

        let now = Date().timeIntervalSinceReferenceDate
        guard now - lastPlayedAt >= minIntervalSeconds else { return }
        lastPlayedAt = now

        let sound: NSSound?
        if let existing = cachedSounds[cue] {
            sound = existing
        } else if let loaded = NSSound(named: cue.systemSoundName)?.copy() as? NSSound {
            cachedSounds[cue] = loaded
            sound = loaded
        } else {
            sound = nil
        }

        guard let active = sound else { return }
        if active.isPlaying { active.stop() }
        active.volume = max(0.0, min(1.0, volume * cue.relativeGain))
        active.play()
    }

    func playForMove(_ move: ChessMove, resultingStatus: ChessGameStatus) {
        if case .checkmate = resultingStatus {
            play(.checkmate)
        } else if case .check = resultingStatus {
            play(.check)
        } else if move.isCastleKingside || move.isCastleQueenside {
            play(.castle)
        } else if move.captured != nil {
            play(.capture)
        } else {
            play(.move)
        }
    }
}
