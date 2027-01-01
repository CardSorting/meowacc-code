// [LAYER: PLUMBING]
import AppKit
import Foundation

/// Curated roster of six original Meow/ACC nekomimi companions.
/// Companions are expressive interface characters — never autonomous agents.
enum CompanionID: String, CaseIterable, Codable, Equatable, Hashable {
    case kuroha
    case sora
    case mikan
    case yoru
    case haku
    case nori

    var profile: CompanionProfile { CompanionCatalog.profile(for: self) }
}

enum CompanionHairstyle: String, CaseIterable, Codable, Equatable {
    case signatureBob = "signature_bob"
    case layeredArchivist = "layered_archivist"
    case twinBraids = "twin_braids"
    case moonlightWaves = "moonlight_waves"
    case asymmetricalInspector = "asymmetrical_inspector"
    case choppyAtelier = "choppy_atelier"

    var label: String {
        switch self {
        case .signatureBob: return "Signature Ombré Bob"
        case .layeredArchivist: return "Layered Archivist Cut"
        case .twinBraids: return "Explorer Twin-Braids"
        case .moonlightWaves: return "Moonlight Waves"
        case .asymmetricalInspector: return "Asymmetrical Crop"
        case .choppyAtelier: return "Atelier Choppy Bob"
        }
    }
}

enum CompanionEarStyle: String, CaseIterable, Codable, Equatable {
    case perkyCyber = "perky_cyber"
    case foldedVelvet = "folded_velvet"
    case tuftedLynx = "tufted_lynx"
    case sleekNocturne = "sleek_nocturne"
    case tiltedPlayful = "tilted_playful"

    var label: String {
        switch self {
        case .perkyCyber: return "Perky Cyber-Neko"
        case .foldedVelvet: return "Soft Folded Tips"
        case .tuftedLynx: return "Tufted Lynx"
        case .sleekNocturne: return "Sleek Nocturne"
        case .tiltedPlayful: return "Expressive Tilted"
        }
    }
}

enum CompanionEarAccessory: String, CaseIterable, Codable, Equatable {
    case none
    case cyberCuff = "cyber_cuff"
    case pearlClip = "pearl_clip"
    case starlightStud = "starlight_stud"
    case diagnosticClip = "diagnostic_clip"
    case silkRibbon = "silk_ribbon"
    case compassPin = "compass_pin"

    var label: String {
        switch self {
        case .none: return "None"
        case .cyberCuff: return "Cyan Cyber Cuff"
        case .pearlClip: return "Atelier Pearl Clip"
        case .starlightStud: return "Crescent Starlight Stud"
        case .diagnosticClip: return "Emerald Signal Clip"
        case .silkRibbon: return "Velvet Ribbon Accent"
        case .compassPin: return "Brass Compass Pin"
        }
    }
}

/// Nine authored Meow/ACC fashion collections — all unlocked by default, zero paywall/progression locks.
enum CompanionOutfitCollection: String, CaseIterable, Codable, Equatable {
    case meowSignature = "meow_signature"
    case cyberNekomimi = "cyber_nekomimi"
    case streetwear = "streetwear"
    case studioCasual = "studio_casual"
    case technicalWorkstation = "technical_workstation"
    case editorialFashion = "editorial_fashion"
    case softLounge = "soft_lounge"
    case futuristicUniform = "futuristic_uniform"
    case creativeAtelier = "creative_atelier"

    var label: String {
        switch self {
        case .meowSignature: return "Meow/ACC Signature"
        case .cyberNekomimi: return "Cyber-Nekomimi"
        case .streetwear: return "Streetwear"
        case .studioCasual: return "Studio Casual"
        case .technicalWorkstation: return "Technical Workstation"
        case .editorialFashion: return "Editorial Fashion"
        case .softLounge: return "Soft Lounge"
        case .futuristicUniform: return "Futuristic Agent Uniform"
        case .creativeAtelier: return "Creative Atelier"
        }
    }

    var badgeTag: String {
        switch self {
        case .meowSignature: return "M/ACC"
        case .cyberNekomimi: return "CYBER"
        case .streetwear: return "STREET"
        case .studioCasual: return "STUDIO"
        case .technicalWorkstation: return "TECH"
        case .editorialFashion: return "EDIT"
        case .softLounge: return "LOUNGE"
        case .futuristicUniform: return "UNIT"
        case .creativeAtelier: return "ATELIER"
        }
    }

    var editorialNote: String {
        switch self {
        case .meowSignature: return "Obsidian tech-zip hoodie with cyan-lilac piping and paw pull."
        case .cyberNekomimi: return "Structured matte-carbon jacket with luminous circuit trims."
        case .streetwear: return "Relaxed layered parka with technical straps and crisp cuff details."
        case .studioCasual: return "Approachable knit cardigan and breathable desk-day layers."
        case .technicalWorkstation: return "Crisp precision lab coat with utility pocket tabs."
        case .editorialFashion: return "High-contrast asymmetrical silhouette with minimalist hardware."
        case .softLounge: return "Warm midnight-knit collar built for late-night debugging."
        case .futuristicUniform: return "Tailored sovereign command mantle with clean geometric seams."
        case .creativeAtelier: return "Textured overshirt, soft scarf, and studio stylus clip."
        }
    }
}

enum CompanionPaletteTheme: String, CaseIterable, Codable, Equatable {
    case obsidianCyan = "obsidian_cyan"
    case porcelainCerulean = "porcelain_cerulean"
    case amberOlive = "amber_olive"
    case midnightLavender = "midnight_lavender"
    case ivoryEmerald = "ivory_emerald"
    case espressoMint = "espresso_mint"

    var label: String {
        switch self {
        case .obsidianCyan: return "Obsidian & Cyan"
        case .porcelainCerulean: return "Slate & Cerulean"
        case .amberOlive: return "Apricot & Olive"
        case .midnightLavender: return "Midnight & Lavender"
        case .ivoryEmerald: return "Ivory & Emerald"
        case .espressoMint: return "Mocha & Seafoam"
        }
    }

    var accentColor: NSColor {
        switch self {
        case .obsidianCyan: return NSColor(calibratedRed: 0.36, green: 0.84, blue: 0.96, alpha: 1)
        case .porcelainCerulean: return NSColor(calibratedRed: 0.44, green: 0.72, blue: 0.98, alpha: 1)
        case .amberOlive: return NSColor(calibratedRed: 0.96, green: 0.66, blue: 0.32, alpha: 1)
        case .midnightLavender: return NSColor(calibratedRed: 0.72, green: 0.58, blue: 0.98, alpha: 1)
        case .ivoryEmerald: return NSColor(calibratedRed: 0.28, green: 0.84, blue: 0.62, alpha: 1)
        case .espressoMint: return NSColor(calibratedRed: 0.42, green: 0.88, blue: 0.76, alpha: 1)
        }
    }

    var secondaryColor: NSColor {
        switch self {
        case .obsidianCyan: return NSColor(calibratedRed: 0.68, green: 0.58, blue: 0.96, alpha: 1)
        case .porcelainCerulean: return NSColor(calibratedRed: 0.78, green: 0.86, blue: 0.96, alpha: 1)
        case .amberOlive: return NSColor(calibratedRed: 0.52, green: 0.66, blue: 0.44, alpha: 1)
        case .midnightLavender: return NSColor(calibratedRed: 0.46, green: 0.52, blue: 0.86, alpha: 1)
        case .ivoryEmerald: return NSColor(calibratedRed: 0.82, green: 0.90, blue: 0.86, alpha: 1)
        case .espressoMint: return NSColor(calibratedRed: 0.76, green: 0.58, blue: 0.46, alpha: 1)
        }
    }
}

enum CompanionDeskAccessory: String, CaseIterable, Codable, Equatable {
    case holoTerminal = "holo_terminal"
    case blueprintScroll = "blueprint_scroll"
    case ceramicTeacup = "ceramic_teacup"
    case checklistBoard = "checklist_board"
    case studioSketchpad = "studio_sketchpad"
    case catnipTerrarium = "catnip_terrarium"

    var label: String {
        switch self {
        case .holoTerminal: return "Holo-Terminal"
        case .blueprintScroll: return "Blueprint Slate"
        case .ceramicTeacup: return "Steaming Tea Mug"
        case .checklistBoard: return "Verification Board"
        case .studioSketchpad: return "Atelier Sketchpad"
        case .catnipTerrarium: return "Mini Catnip Terrarium"
        }
    }

    var symbolName: String {
        switch self {
        case .holoTerminal: return "laptopcomputer"
        case .blueprintScroll: return "doc.text.image"
        case .ceramicTeacup: return "cup.and.saucer"
        case .checklistBoard: return "checklist"
        case .studioSketchpad: return "paintbrush.pointed"
        case .catnipTerrarium: return "leaf"
        }
    }
}

enum CompanionSeasonalCollection: String, CaseIterable, Codable, Equatable {
    case coreAtelier = "core_atelier"
    case starlightWinter = "starlight_winter"
    case sakuraSpring = "sakura_spring"
    case neonSummer = "neon_summer"
    case amberAutumn = "amber_autumn"

    var label: String {
        switch self {
        case .coreAtelier: return "Core Atelier"
        case .starlightWinter: return "Starlight Winter"
        case .sakuraSpring: return "Blossom Studio"
        case .neonSummer: return "Neon Night Market"
        case .amberAutumn: return "Amber Study"
        }
    }
}

enum AtelierEnvironmentTheme: String, CaseIterable, Codable, Equatable {
    case felineWorkshop = "feline_workshop"
    case commandCenter = "command_center"
    case cozyLab = "cozy_lab"
    case creativeStudio = "creative_studio"

    var label: String {
        switch self {
        case .felineWorkshop: return "Feline Engineering Workshop"
        case .commandCenter: return "Meow/ACC Command Center"
        case .cozyLab: return "Cozy Research Laboratory"
        case .creativeStudio: return "Miniature Creative Studio"
        }
    }

    var backdropTop: NSColor {
        switch self {
        case .felineWorkshop: return NSColor(calibratedRed: 0.08, green: 0.10, blue: 0.15, alpha: 1)
        case .commandCenter: return NSColor(calibratedRed: 0.06, green: 0.09, blue: 0.16, alpha: 1)
        case .cozyLab: return NSColor(calibratedRed: 0.09, green: 0.12, blue: 0.14, alpha: 1)
        case .creativeStudio: return NSColor(calibratedRed: 0.12, green: 0.10, blue: 0.15, alpha: 1)
        }
    }

    var backdropBottom: NSColor {
        switch self {
        case .felineWorkshop: return NSColor(calibratedRed: 0.12, green: 0.14, blue: 0.21, alpha: 1)
        case .commandCenter: return NSColor(calibratedRed: 0.09, green: 0.14, blue: 0.23, alpha: 1)
        case .cozyLab: return NSColor(calibratedRed: 0.12, green: 0.17, blue: 0.19, alpha: 1)
        case .creativeStudio: return NSColor(calibratedRed: 0.17, green: 0.13, blue: 0.19, alpha: 1)
        }
    }
}

/// Five user-controlled attention & ergonomic modes (ADHD-friendly, zero pressure, switchable anytime without losing context).
enum AttentionMode: String, CaseIterable, Codable, Equatable {
    case quiet
    case companion
    case interactive
    case focus
    case expanded

    var label: String {
        switch self {
        case .quiet: return "Quiet"
        case .companion: return "Companion"
        case .interactive: return "Interactive"
        case .focus: return "Focus"
        case .expanded: return "Expanded"
        }
    }

    var symbolName: String {
        switch self {
        case .quiet: return "moon.zzz"
        case .companion: return "cat"
        case .interactive: return "gamecontroller"
        case .focus: return "scope"
        case .expanded: return "rectangle.expand.vertical"
        }
    }

    var summary: String {
        switch self {
        case .quiet: return "Minimal animation, compact status, companion resting or hidden."
        case .companion: return "Visible companion with gentle state-driven animation and concise summaries."
        case .interactive: return "Companion stage plus full-size 8×8 Chess beside live task updates."
        case .focus: return "Low visual stimulation, clear active task, strong completion and review signals."
        case .expanded: return "Full Atelier workstation view, detailed timing breakdown, and multi-agent overview."
        }
    }

    var showsCompanionVisual: Bool {
        switch self {
        case .quiet, .focus: return false
        case .companion, .interactive, .expanded: return true
        }
    }

    var allowsAmbientAnimation: Bool {
        switch self {
        case .quiet, .focus: return false
        case .companion, .interactive, .expanded: return true
        }
    }

    var allowsDialogue: Bool {
        switch self {
        case .quiet, .focus: return false
        case .companion, .interactive, .expanded: return true
        }
    }

    var showsBreakCornerShortcut: Bool {
        self == .interactive || self == .expanded
    }

    var showsExpandedTiming: Bool {
        self == .expanded || self == .focus
    }
}

/// Versioned modular fashion configuration for a single companion.
struct CompanionFashionConfig: Codable, Equatable {
    static let currentSchemaVersion = 1

    var schemaVersion: Int = CompanionFashionConfig.currentSchemaVersion
    var hairstyle: CompanionHairstyle
    var earStyle: CompanionEarStyle
    var earAccessory: CompanionEarAccessory
    var outfitCollection: CompanionOutfitCollection
    var paletteTheme: CompanionPaletteTheme
    var deskAccessory: CompanionDeskAccessory
    var seasonalCollection: CompanionSeasonalCollection

    init(
        schemaVersion: Int = CompanionFashionConfig.currentSchemaVersion,
        hairstyle: CompanionHairstyle = .signatureBob,
        earStyle: CompanionEarStyle = .perkyCyber,
        earAccessory: CompanionEarAccessory = .cyberCuff,
        outfitCollection: CompanionOutfitCollection = .meowSignature,
        paletteTheme: CompanionPaletteTheme = .obsidianCyan,
        deskAccessory: CompanionDeskAccessory = .holoTerminal,
        seasonalCollection: CompanionSeasonalCollection = .coreAtelier
    ) {
        self.schemaVersion = max(1, schemaVersion)
        self.hairstyle = hairstyle
        self.earStyle = earStyle
        self.earAccessory = earAccessory
        self.outfitCollection = outfitCollection
        self.paletteTheme = paletteTheme
        self.deskAccessory = deskAccessory
        self.seasonalCollection = seasonalCollection
    }
}

struct CompanionProfile: Equatable {
    let id: CompanionID
    let name: String
    let roleTitle: String
    let archetype: String
    let personalitySummary: String
    let accessibleDescription: String
    let portraitAssetName: String
    let codingAssetName: String?
    let guardianAssetName: String?
    let defaultFashion: CompanionFashionConfig
    let welcomeLine: String
    let returnLine: String
}

/// Curated roster catalog with consistent art direction and original Meow/ACC identities.
enum CompanionCatalog {
    static let roster: [CompanionProfile] = [
        CompanionProfile(
            id: .kuroha,
            name: "Kuroha",
            roleTitle: "Lead Systems Engineer",
            archetype: "Energetic Engineer",
            personalitySummary: "Fast, focused, and upbeat — loves clean builds and crisp execution.",
            accessibleDescription: "Kuroha, a nekomimi engineer with midnight-navy bob hair with cyan-lilac tips, a cyan ear cuff, and a Meow/ACC dark techwear zip hoodie.",
            portraitAssetName: "MascotWelcome",
            codingAssetName: "MascotCoding",
            guardianAssetName: "MascotGuardian",
            defaultFashion: CompanionFashionConfig(
                hairstyle: .signatureBob,
                earStyle: .perkyCyber,
                earAccessory: .cyberCuff,
                outfitCollection: .meowSignature,
                paletteTheme: .obsidianCyan,
                deskAccessory: .holoTerminal,
                seasonalCollection: .coreAtelier
            ),
            welcomeLine: "Workstation warmed up. Send a task whenever you're ready.",
            returnLine: "Welcome back — your workspace state is right where you left it."
        ),
        CompanionProfile(
            id: .sora,
            name: "Sora",
            roleTitle: "Calm Archivist",
            archetype: "Calm Archivist",
            personalitySummary: "Measured, methodical, and clear-headed when tracing complex codebases.",
            accessibleDescription: "Sora, a nekomimi archivist with silver-pearl layered hair, soft-tipped silver ears with a pearl clip, and a slate-navy editorial atelier cardigan.",
            portraitAssetName: "Companions/CompanionSora",
            codingAssetName: nil,
            guardianAssetName: nil,
            defaultFashion: CompanionFashionConfig(
                hairstyle: .layeredArchivist,
                earStyle: .foldedVelvet,
                earAccessory: .pearlClip,
                outfitCollection: .editorialFashion,
                paletteTheme: .porcelainCerulean,
                deskAccessory: .blueprintScroll,
                seasonalCollection: .coreAtelier
            ),
            welcomeLine: "Indexes neat and quiet. Ready to inspect or organize.",
            returnLine: "Good to see you again. Everything recorded here stayed safe."
        ),
        CompanionProfile(
            id: .mikan,
            name: "Mikan",
            roleTitle: "Curious Explorer",
            archetype: "Curious Explorer",
            personalitySummary: "Inquisitive and bright — tracks down unfamiliar modules and edge cases.",
            accessibleDescription: "Mikan, a nekomimi explorer with warm amber-apricot braided hair, tufted ginger ears with a brass compass pin, and an olive streetwear technical parka.",
            portraitAssetName: "Companions/CompanionMikan",
            codingAssetName: nil,
            guardianAssetName: nil,
            defaultFashion: CompanionFashionConfig(
                hairstyle: .twinBraids,
                earStyle: .tuftedLynx,
                earAccessory: .compassPin,
                outfitCollection: .streetwear,
                paletteTheme: .amberOlive,
                deskAccessory: .blueprintScroll,
                seasonalCollection: .amberAutumn
            ),
            welcomeLine: "Trail map open! Point me toward the next mystery in the repo.",
            returnLine: "Hey, welcome back! Ready to explore the next corner?"
        ),
        CompanionProfile(
            id: .yoru,
            name: "Yoru",
            roleTitle: "Night-Shift Companion",
            archetype: "Sleepy Night-Shift Cat",
            personalitySummary: "Calm, cozy, and unhurried — keeps long late-night sessions gentle.",
            accessibleDescription: "Yoru, a nekomimi night-shift companion with deep indigo wavy hair, sleek dark ears with a crescent starlight stud, and a charcoal-lavender lounge knit.",
            portraitAssetName: "Companions/CompanionYoru",
            codingAssetName: nil,
            guardianAssetName: nil,
            defaultFashion: CompanionFashionConfig(
                hairstyle: .moonlightWaves,
                earStyle: .sleekNocturne,
                earAccessory: .starlightStud,
                outfitCollection: .softLounge,
                paletteTheme: .midnightLavender,
                deskAccessory: .ceramicTeacup,
                seasonalCollection: .starlightWinter
            ),
            welcomeLine: "Tea is warm, lamps are low. Take your time.",
            returnLine: "Welcome back. No rush — your session waited quietly."
        ),
        CompanionProfile(
            id: .haku,
            name: "Haku",
            roleTitle: "Quality Inspector",
            archetype: "Meticulous Quality Inspector",
            personalitySummary: "Exact, transparent, and checklist-driven — celebrates verified green builds.",
            accessibleDescription: "Haku, a nekomimi quality inspector with crisp snow-white asymmetrical hair, tufted white ears with an emerald diagnostic clip, and a tailored ivory lab coat.",
            portraitAssetName: "Companions/CompanionHaku",
            codingAssetName: nil,
            guardianAssetName: nil,
            defaultFashion: CompanionFashionConfig(
                hairstyle: .asymmetricalInspector,
                earStyle: .tuftedLynx,
                earAccessory: .diagnosticClip,
                outfitCollection: .technicalWorkstation,
                paletteTheme: .ivoryEmerald,
                deskAccessory: .checklistBoard,
                seasonalCollection: .coreAtelier
            ),
            welcomeLine: "Verification board clear. Every claim here stays backed by evidence.",
            returnLine: "Welcome back. All recorded receipts remain intact."
        ),
        CompanionProfile(
            id: .nori,
            name: "Nori",
            roleTitle: "Creative Companion",
            archetype: "Playful Creative Companion",
            personalitySummary: "Imaginative and warm — brings studio craft to interfaces and prototypes.",
            accessibleDescription: "Nori, a nekomimi creative companion with espresso-mocha choppy hair with seafoam highlights, tilted ears with a geometric clip, and a studio overshirt.",
            portraitAssetName: "Companions/CompanionNori",
            codingAssetName: nil,
            guardianAssetName: nil,
            defaultFashion: CompanionFashionConfig(
                hairstyle: .choppyAtelier,
                earStyle: .tiltedPlayful,
                earAccessory: .silkRibbon,
                outfitCollection: .creativeAtelier,
                paletteTheme: .espressoMint,
                deskAccessory: .studioSketchpad,
                seasonalCollection: .sakuraSpring
            ),
            welcomeLine: "Sketchpad open and desk cleared. Let's craft something memorable.",
            returnLine: "Glad you're back! The studio stayed tidy while you were away."
        )
    ]

    static func profile(for id: CompanionID) -> CompanionProfile {
        roster.first { $0.id == id } ?? roster[0]
    }
}

/// Versioned user preferences for the companion ecosystem and attention ergonomics.
struct CompanionPreferences: Codable, Equatable {
    static let currentSchemaVersion = 1

    var schemaVersion: Int = CompanionPreferences.currentSchemaVersion
    var defaultCompanionID: CompanionID = .kuroha
    var perProjectCompanions: [String: CompanionID] = [:]
    var fashionByCompanion: [String: CompanionFashionConfig] = [:]
    var attentionMode: AttentionMode = .companion
    var animationsPaused: Bool = false
    var dialogueEnabled: Bool = true
    var environmentTheme: AtelierEnvironmentTheme = .felineWorkshop
    var maxVisibleWorkstations: Int = 4
    var notifyOnCompletion: Bool = true
    var notifyOnApproval: Bool = true

    func companionID(for workspaceID: String?) -> CompanionID {
        if let workspaceID, let assigned = perProjectCompanions[workspaceID] {
            return assigned
        }
        return defaultCompanionID
    }

    func fashion(for companionID: CompanionID) -> CompanionFashionConfig {
        fashionByCompanion[companionID.rawValue] ?? companionID.profile.defaultFashion
    }

    mutating func setFashion(_ config: CompanionFashionConfig, for companionID: CompanionID) {
        fashionByCompanion[companionID.rawValue] = config
    }

    mutating func assignCompanion(_ companionID: CompanionID, to workspaceID: String?) {
        if let workspaceID {
            perProjectCompanions[workspaceID] = companionID
        } else {
            defaultCompanionID = companionID
        }
    }

    func sanitized() -> CompanionPreferences {
        var copy = self
        copy.schemaVersion = Self.currentSchemaVersion
        copy.maxVisibleWorkstations = max(1, min(6, copy.maxVisibleWorkstations))
        return copy
    }
}

/// Presentation-only expression derived strictly from verified ExecutionActivityKind.
enum CompanionExpression: String, Equatable {
    case resting
    case wakingUp
    case inspecting
    case planning
    case working
    case verifying
    case waitingCalmly
    case signalingAttention
    case sympathetic
    case celebrating
    case disconnected
    case uncertain

    var accessibleStateLabel: String {
        switch self {
        case .resting: return "resting at desk"
        case .wakingUp: return "waking up and preparing"
        case .inspecting: return "examining workspace documents"
        case .planning: return "studying a blueprint"
        case .working: return "working at the miniature workstation"
        case .verifying: return "checking the verification board"
        case .waitingCalmly: return "resting calmly while waiting on the model provider"
        case .signalingAttention: return "gently signaling that your input is needed"
        case .sympathetic: return "sympathetic after a recorded error"
        case .celebrating: return "celebrating the completed result"
        case .disconnected: return "in honest offline standby"
        case .uncertain: return "waiting to confirm runtime status"
        }
    }
}

/// Pure, truthful dialogue and state presenter. Never invents progress, never guilts the user.
enum CompanionDialogueEngine {
    static func expression(for activity: ExecutionActivityKind) -> CompanionExpression {
        switch activity {
        case .idle: return .resting
        case .queued: return .waitingCalmly
        case .initializing: return .wakingUp
        case .inspecting: return .inspecting
        case .planning: return .planning
        case .implementing: return .working
        case .testing: return .verifying
        case .waitingExternal: return .waitingCalmly
        case .awaitingInput, .blocked: return .signalingAttention
        case .completed: return .celebrating
        case .failed: return .sympathetic
        case .cancelled: return .resting
        case .disconnected: return .disconnected
        case .unknown: return .uncertain
        }
    }

    static func line(
        for companion: CompanionProfile,
        snapshot: ExecutionTelemetrySnapshot,
        isReturningUser: Bool = false
    ) -> String {
        if isReturningUser && snapshot.activityKind == .idle {
            return companion.returnLine
        }
        switch snapshot.activityKind {
        case .idle:
            return companion.welcomeLine
        case .queued:
            return "Queued politely — waiting for the active task to finish before starting."
        case .initializing:
            return "Booting the desk lamp and preparing workspace context."
        case .inspecting:
            return "Reading the files carefully before touching a single line."
        case .planning:
            return "Mapping out the blueprint so edits stay clean and minimal."
        case .implementing:
            return "At the workstation applying verified workspace edits."
        case .testing:
            return "Checking the verification board against actual test results."
        case .waitingExternal:
            return "Waiting on the model provider to respond — resting calmly in the meantime."
        case .awaitingInput:
            return "Pausing right here for your review whenever you're ready."
        case .blocked:
            return "Paused cleanly — your guidance is needed before continuing."
        case .completed:
            return snapshot.completedChecksCount > 0
                ? "Done! \(snapshot.completedChecksCount) verification check\(snapshot.completedChecksCount == 1 ? "" : "s") recorded."
                : "Finished! Your summary is ready in the conversation."
        case .failed:
            return "Hit a snag — nothing was disguised, and your recorded work is safe to inspect."
        case .cancelled:
            return "Stopped safely right where you asked. Existing edits are intact."
        case .disconnected:
            return "Offline right now — reconnect to check live runtime status."
        case .unknown:
            return "Runtime state is unconfirmed right now. Check status before retrying."
        }
    }
}
