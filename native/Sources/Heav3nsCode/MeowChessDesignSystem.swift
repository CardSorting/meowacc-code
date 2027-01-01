// [LAYER: PLUMBING]
import AppKit
import Foundation

/// Centralized Meow Nocturne visual design system for Meow/ACC Chess.
/// Layered midnight-violet surfaces, pearl/silver typography, and restrained interactive accents
/// engineered so the chessboard always remains the undisputed visual centerpiece.
enum MeowNocturnePalette {
    static let canvasBase = NSColor(calibratedRed: 0.055, green: 0.043, blue: 0.098, alpha: 1.0)
    static let canvasTop = NSColor(calibratedRed: 0.086, green: 0.066, blue: 0.155, alpha: 1.0)
    static let surfaceElevated = NSColor(calibratedRed: 0.105, green: 0.085, blue: 0.175, alpha: 0.88)
    static let surfaceGlass = NSColor(calibratedRed: 0.135, green: 0.110, blue: 0.220, alpha: 0.82)
    static let surfaceRail = NSColor(calibratedRed: 0.082, green: 0.068, blue: 0.140, alpha: 0.90)

    static let borderSubtle = NSColor(calibratedRed: 0.72, green: 0.65, blue: 0.96, alpha: 0.18)
    static let borderAccent = NSColor(calibratedRed: 0.65, green: 0.50, blue: 0.98, alpha: 0.48)
    static let boardFrameOuter = NSColor(calibratedRed: 0.16, green: 0.12, blue: 0.27, alpha: 0.96)
    static let boardFrameRim = NSColor(calibratedRed: 0.76, green: 0.66, blue: 0.98, alpha: 0.34)

    static let textPearl = NSColor(calibratedRed: 0.96, green: 0.95, blue: 1.00, alpha: 1.0)
    static let textSilver = NSColor(calibratedRed: 0.73, green: 0.70, blue: 0.84, alpha: 1.0)
    static let textMuted = NSColor(calibratedRed: 0.56, green: 0.52, blue: 0.68, alpha: 1.0)

    static let violetPrimary = NSColor(calibratedRed: 0.62, green: 0.48, blue: 0.99, alpha: 1.0)
    static let lavenderHighlight = NSColor(calibratedRed: 0.80, green: 0.72, blue: 1.00, alpha: 1.0)
    static let magentaSubtle = NSColor(calibratedRed: 0.86, green: 0.44, blue: 0.88, alpha: 1.0)
    static let cyanHint = NSColor(calibratedRed: 0.28, green: 0.84, blue: 0.96, alpha: 1.0)
    static let goldMove = NSColor(calibratedRed: 0.96, green: 0.78, blue: 0.28, alpha: 1.0)
    static let crimsonCheck = NSColor(calibratedRed: 0.95, green: 0.33, blue: 0.42, alpha: 1.0)
    static let emeraldSuccess = NSColor(calibratedRed: 0.29, green: 0.84, blue: 0.60, alpha: 1.0)
}

enum MeowNocturneTypography {
    static let displayTitle = NSFont.systemFont(ofSize: 15, weight: .semibold)
    static let personaName = NSFont.systemFont(ofSize: 13, weight: .semibold)
    static let personaMeta = NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .medium)
    static let sectionHeader = NSFont.systemFont(ofSize: 10.5, weight: .semibold)
    static let dialogue = NSFont.systemFont(ofSize: 11.5, weight: .regular)
    static let notationMono = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
    static let evalNumeric = NSFont.monospacedDigitSystemFont(ofSize: 9.0, weight: .bold)
    static let statusPill = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
}

/// Centralized motion tokens and pure mathematical easing curves.
/// Single source of truth for piece animation, companion reactions, and UI micro-transitions.
enum MeowNocturneMotion {
    static let fps: Double = 60.0
    static let companionFps: Double = 24.0

    static let microHoverDuration: TimeInterval = 0.12
    static let pieceSlideDuration: TimeInterval = 0.165
    static let invalidShakeDuration: TimeInterval = 0.19
    static let capturePulseDuration: TimeInterval = 0.24
    static let characterReactionDuration: TimeInterval = 0.42
    static let celebrationDuration: TimeInterval = 2.4

    static func effectiveDuration(_ base: TimeInterval, reduceMotion: Bool) -> TimeInterval {
        reduceMotion ? 0 : base
    }

    static func easeOutCubic(_ t: CGFloat) -> CGFloat {
        let clamped = max(0, min(1, t))
        let inv = 1 - clamped
        return 1 - inv * inv * inv
    }

    static func easeInOutQuart(_ t: CGFloat) -> CGFloat {
        let clamped = max(0, min(1, t))
        if clamped < 0.5 {
            return 8 * clamped * clamped * clamped * clamped
        }
        let inv = -2 * clamped + 2
        return 1 - (inv * inv * inv * inv) / 2
    }

    static func easeOutBack(_ t: CGFloat) -> CGFloat {
        let clamped = max(0, min(1, t))
        let c1: CGFloat = 1.35
        let c3 = c1 + 1
        let x = clamped - 1
        return 1 + c3 * x * x * x + c1 * x * x
    }
}

/// Deterministic emotional/reactive states for the six Nekomimi chess personalities.
/// Driven strictly by verified chess state transitions — never contradicting game truth.
enum ChessCompanionMood: String, CaseIterable, Equatable {
    case welcome
    case idle
    case thinking
    case observing
    case encouraging
    case celebrating
    case disappointed
    case explaining
    case hinting
    case victory
    case defeat

    var badgeLabel: String {
        switch self {
        case .welcome: return "Welcome"
        case .idle: return "Ready"
        case .thinking: return "Calculating"
        case .observing: return "Observing"
        case .encouraging: return "Encouraging"
        case .celebrating: return "Sharp Move!"
        case .disappointed: return "Tough Spot"
        case .explaining: return "Coaching"
        case .hinting: return "Hint"
        case .victory: return "Checkmate!"
        case .defeat: return "Well Played"
        }
    }

    var accentColor: NSColor {
        switch self {
        case .welcome, .idle, .observing: return MeowNocturnePalette.violetPrimary
        case .thinking: return MeowNocturnePalette.lavenderHighlight
        case .encouraging, .explaining: return MeowNocturnePalette.magentaSubtle
        case .celebrating, .victory: return MeowNocturnePalette.emeraldSuccess
        case .hinting: return MeowNocturnePalette.cyanHint
        case .disappointed, .defeat: return MeowNocturnePalette.goldMove
        }
    }

    var accessibleDescription: String {
        switch self {
        case .welcome: return "welcoming you to the chessboard"
        case .idle: return "calmly seated at the board"
        case .thinking: return "calculating her next chess move"
        case .observing: return "observing your move"
        case .encouraging: return "offering warm encouragement"
        case .celebrating: return "celebrating a sharp tactic"
        case .disappointed: return "reacting sympathetically to a setback"
        case .explaining: return "explaining a chess concept"
        case .hinting: return "pointing out a candidate tactic"
        case .victory: return "celebrating a decisive finish"
        case .defeat: return "congratulating you on winning the match"
        }
    }

    var companionExpression: CompanionExpression {
        switch self {
        case .thinking, .observing: return .working
        case .celebrating, .victory: return .celebrating
        case .hinting, .explaining: return .signalingAttention
        case .disappointed, .defeat: return .sympathetic
        default: return .resting
        }
    }
}

/// Cohesive environment lighting vocabulary uniting the backdrop, board rim, and companion stage.
enum ChessEnvironmentAtmosphere: Equatable {
    case calm
    case focused
    case tacticalCheck
    case victory
    case puzzleSolved

    var rimTint: NSColor {
        switch self {
        case .calm: return MeowNocturnePalette.borderSubtle
        case .focused: return MeowNocturnePalette.violetPrimary.withAlphaComponent(0.30)
        case .tacticalCheck: return MeowNocturnePalette.crimsonCheck.withAlphaComponent(0.38)
        case .victory, .puzzleSolved: return MeowNocturnePalette.emeraldSuccess.withAlphaComponent(0.38)
        }
    }

    var edgeGlowAlpha: CGFloat {
        switch self {
        case .calm: return 0.04
        case .focused: return 0.08
        case .tacticalCheck: return 0.14
        case .victory, .puzzleSolved: return 0.15
        }
    }
}

enum ChessBoardTheme: Int, CaseIterable, Codable, Equatable {
    case nocturneViolet = 0
    case atelierSlate = 1
    case walnutStudio = 2
    case emeraldCyber = 3

    var label: String {
        switch self {
        case .nocturneViolet: return "Meow Nocturne Violet"
        case .atelierSlate: return "Atelier Slate"
        case .walnutStudio: return "Walnut Studio"
        case .emeraldCyber: return "Emerald Cyber"
        }
    }

    var lightSquare: NSColor {
        switch self {
        case .nocturneViolet: return NSColor(calibratedRed: 0.91, green: 0.89, blue: 0.96, alpha: 1)
        case .atelierSlate: return NSColor(calibratedRed: 0.87, green: 0.90, blue: 0.94, alpha: 1)
        case .walnutStudio: return NSColor(calibratedRed: 0.94, green: 0.85, blue: 0.71, alpha: 1)
        case .emeraldCyber: return NSColor(calibratedRed: 0.93, green: 0.93, blue: 0.82, alpha: 1)
        }
    }

    var darkSquare: NSColor {
        switch self {
        case .nocturneViolet: return NSColor(calibratedRed: 0.34, green: 0.27, blue: 0.52, alpha: 1)
        case .atelierSlate: return NSColor(calibratedRed: 0.34, green: 0.43, blue: 0.54, alpha: 1)
        case .walnutStudio: return NSColor(calibratedRed: 0.71, green: 0.53, blue: 0.39, alpha: 1)
        case .emeraldCyber: return NSColor(calibratedRed: 0.31, green: 0.49, blue: 0.35, alpha: 1)
        }
    }

    var frameColor: NSColor {
        switch self {
        case .nocturneViolet: return MeowNocturnePalette.boardFrameOuter
        case .atelierSlate: return NSColor(calibratedRed: 0.14, green: 0.18, blue: 0.24, alpha: 0.96)
        case .walnutStudio: return NSColor(calibratedRed: 0.24, green: 0.16, blue: 0.11, alpha: 0.96)
        case .emeraldCyber: return NSColor(calibratedRed: 0.10, green: 0.19, blue: 0.14, alpha: 0.96)
        }
    }
}
