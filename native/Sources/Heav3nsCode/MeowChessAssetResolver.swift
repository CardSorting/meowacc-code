// [LAYER: INFRASTRUCTURE]
import AppKit
import Foundation

/// Bounded-cache production asset loader for Meow Nocturne Chess artwork (`Resources/Brand/Chess/`).
/// Gracefully falls back to canonical IDE companion portraits if a chess-edition asset is missing.
final class MeowChessAssetResolver {
    static let shared = MeowChessAssetResolver()

    private let lock = NSLock()
    private var cache = [String: NSImage]()
    private var lruOrder = [String]()
    private let maxCachedImages = 28

    init() {}

    deinit { dispose() }

    func dispose() {
        lock.lock()
        cache.removeAll()
        lruOrder.removeAll()
        lock.unlock()
    }

    func chessPortrait(for companionID: CompanionID) -> NSImage? {
        let filename: String
        switch companionID {
        case .kuroha: filename = "ChessKuroha"
        case .haku: filename = "ChessHaku"
        case .sora: filename = "ChessSora"
        case .yoru: filename = "ChessYoru"
        case .mikan: filename = "ChessMikan"
        case .nori: filename = "ChessNori"
        }
        if let dedicated = loadImage(named: filename, subdirectory: "Brand/Chess") {
            return dedicated
        }
        return CompanionAssetResolver.shared.portrait(for: companionID.profile, expression: .resting)
    }

    func nocturneBackdrop() -> NSImage? {
        loadImage(named: "ChessNocturneBackdrop", subdirectory: "Brand/Chess")
    }

    /// Loads one of the 12 custom Meow Nocturne Staunton sprites (`wK`..`bP`) from `Brand/Chess/Pieces`.
    func chessPieceSprite(for piece: ChessPiece) -> NSImage? {
        let colorPrefix = piece.color == .white ? "w" : "b"
        let kindCode: String
        switch piece.kind {
        case .king: kindCode = "K"
        case .queen: kindCode = "Q"
        case .rook: kindCode = "R"
        case .bishop: kindCode = "B"
        case .knight: kindCode = "N"
        case .pawn: kindCode = "P"
        }
        return loadImage(named: "\(colorPrefix)\(kindCode)", subdirectory: "Brand/Chess/Pieces")
    }

    func loadImage(named name: String, subdirectory: String) -> NSImage? {
        let key = "\(subdirectory)/\(name)"
        lock.lock()
        if let hit = cache[key] {
            if let idx = lruOrder.firstIndex(of: key) { lruOrder.remove(at: idx) }
            lruOrder.append(key)
            lock.unlock()
            return hit
        }
        lock.unlock()

        let loaded = resolveFromBundles(named: name, subdirectory: subdirectory)
        guard let loaded else { return nil }

        lock.lock()
        cache[key] = loaded
        lruOrder.append(key)
        while lruOrder.count > maxCachedImages, let oldest = lruOrder.first {
            lruOrder.removeFirst()
            cache.removeValue(forKey: oldest)
        }
        lock.unlock()
        return loaded
    }

    private func resolveFromBundles(named name: String, subdirectory: String) -> NSImage? {
        for bundle in candidateBundles() {
            for ext in ["png", "jpg", "jpeg"] {
                if let url = bundle.url(forResource: name, withExtension: ext, subdirectory: subdirectory),
                   let img = NSImage(contentsOf: url), img.isValid {
                    return img
                }
                if let url = bundle.url(forResource: name, withExtension: ext, subdirectory: "Resources/\(subdirectory)"),
                   let img = NSImage(contentsOf: url), img.isValid {
                    return img
                }
            }
        }
        return nil
    }

    private func candidateBundles() -> [Bundle] {
        var bundles = [Bundle]()
        #if SWIFT_PACKAGE
        bundles.append(Bundle.module)
        #endif
        let main = Bundle.main
        bundles.append(main)
        if let resURL = main.resourceURL {
            for name in ["HEAV3NS-CODE_Heav3nsCode.bundle", "MEOWACC_Heav3nsCode.bundle"] {
                if let b = Bundle(url: resURL.appendingPathComponent(name)) {
                    bundles.append(b)
                }
            }
        }
        return bundles
    }
}
