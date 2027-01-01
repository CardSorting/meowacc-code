// [LAYER: PLUMBING]
import Foundation

enum ChessColor: Int, Codable, Equatable, Hashable {
    case white = 0
    case black = 1

    var opposite: ChessColor { self == .white ? .black : .white }
    var name: String { self == .white ? "White" : "Black" }
}

enum ChessPieceKind: Int, CaseIterable, Codable, Equatable, Hashable {
    case pawn = 0
    case knight = 1
    case bishop = 2
    case rook = 3
    case queen = 4
    case king = 5

    var materialValue: Int {
        switch self {
        case .pawn: return 100
        case .knight: return 320
        case .bishop: return 330
        case .rook: return 500
        case .queen: return 900
        case .king: return 20_000
        }
    }

    var displayPoints: Int {
        switch self {
        case .pawn: return 1
        case .knight, .bishop: return 3
        case .rook: return 5
        case .queen: return 9
        case .king: return 0
        }
    }

    var sanLetter: String {
        switch self {
        case .pawn: return ""
        case .knight: return "N"
        case .bishop: return "B"
        case .rook: return "R"
        case .queen: return "Q"
        case .king: return "K"
        }
    }

    var accessibleName: String {
        switch self {
        case .pawn: return "Pawn"
        case .knight: return "Knight"
        case .bishop: return "Bishop"
        case .rook: return "Rook"
        case .queen: return "Queen"
        case .king: return "King"
        }
    }

    func glyph(for color: ChessColor) -> String {
        switch (color, self) {
        case (.white, .king): return "♔"
        case (.white, .queen): return "♕"
        case (.white, .rook): return "♖"
        case (.white, .bishop): return "♗"
        case (.white, .knight): return "♘"
        case (.white, .pawn): return "♙"
        case (.black, .king): return "♚"
        case (.black, .queen): return "♛"
        case (.black, .rook): return "♜"
        case (.black, .bishop): return "♝"
        case (.black, .knight): return "♞"
        case (.black, .pawn): return "♟"
        }
    }
}

struct ChessPiece: Codable, Equatable, Hashable {
    let color: ChessColor
    let kind: ChessPieceKind

    var glyph: String { kind.glyph(for: color) }
    var accessibleLabel: String { "\(color.name) \(kind.accessibleName)" }
}

/// 0..7 row (0 = rank 8 top, 7 = rank 1 bottom), 0..7 col (0 = file 'a', 7 = file 'h').
struct ChessSquare: Codable, Equatable, Hashable {
    let row: Int
    let col: Int

    var index: Int { row * 8 + col }
    var isValid: Bool { row >= 0 && row < 8 && col >= 0 && col < 8 }
    var isLightSquare: Bool { (row + col) % 2 == 0 }

    var fileChar: Character { Character(UnicodeScalar(97 + col)!) }
    var rankNumber: Int { 8 - row }
    var algebraic: String { "\(fileChar)\(rankNumber)" }

    init(row: Int, col: Int) {
        self.row = row
        self.col = col
    }

    init(index: Int) {
        self.row = index / 8
        self.col = index % 8
    }

    init?(algebraic: String) {
        let chars = Array(algebraic.lowercased())
        guard chars.count == 2,
              let fileScalar = chars[0].unicodeScalars.first,
              fileScalar.value >= 97 && fileScalar.value <= 104,
              let rank = Int(String(chars[1])),
              rank >= 1 && rank <= 8 else { return nil }
        self.col = Int(fileScalar.value - 97)
        self.row = 8 - rank
    }
}

struct ChessMove: Codable, Equatable, Hashable {
    let from: ChessSquare
    let to: ChessSquare
    var promotion: ChessPieceKind? = nil
    var isEnPassant: Bool = false
    var isCastleKingside: Bool = false
    var isCastleQueenside: Bool = false
    var captured: ChessPiece? = nil
}

struct ChessCastlingRights: Codable, Equatable, Hashable {
    var whiteKingside = true
    var whiteQueenside = true
    var blackKingside = true
    var blackQueenside = true
}

enum ChessGameStatus: Equatable {
    case playing
    case check(ChessColor)
    case checkmate(winner: ChessColor)
    case stalemate
    case drawInsufficientMaterial
    case drawFiftyMoveRule
    case drawSeventyFiveMoveRule
    case drawThreefoldRepetition
    case drawFivefoldRepetition
    case drawByAgreement
    case resigned(winner: ChessColor)

    var isGameOver: Bool {
        switch self {
        case .playing, .check: return false
        default: return true
        }
    }

    var headline: String {
        switch self {
        case .playing: return "In Progress"
        case .check(let side): return "\(side.name) is in Check"
        case .checkmate(let winner): return "Checkmate · \(winner.name) Wins"
        case .stalemate: return "Draw · Stalemate"
        case .drawInsufficientMaterial: return "Draw · Insufficient Material"
        case .drawFiftyMoveRule: return "Draw · 50-Move Rule"
        case .drawSeventyFiveMoveRule: return "Draw · 75-Move Rule"
        case .drawThreefoldRepetition: return "Draw · Threefold Repetition"
        case .drawFivefoldRepetition: return "Draw · Fivefold Repetition"
        case .drawByAgreement: return "Draw · Claimed / Agreed"
        case .resigned(let winner): return "\(winner.name) Wins by Resignation"
        }
    }
}

struct ChessMoveRecord: Equatable {
    let move: ChessMove
    let san: String
    let mover: ChessColor
    let fullmoveNumber: Int
}

/// Pure, complete FIDE 8x8 chess board & rules engine.
struct MeowChessState: Equatable {
    struct UndoSnapshot: Equatable {
        let board: [ChessPiece?]
        let turn: ChessColor
        let castling: ChessCastlingRights
        let enPassantTarget: ChessSquare?
        let halfmoveClock: Int
        let fullmoveNumber: Int
        let lastMove: ChessMove?
        let capturedByWhite: [ChessPiece]
        let capturedByBlack: [ChessPiece]
        let positionCounts: [String: Int]
    }

    private(set) var board: [ChessPiece?]
    private(set) var turn: ChessColor = .white
    private(set) var castling = ChessCastlingRights()
    private(set) var enPassantTarget: ChessSquare?
    private(set) var halfmoveClock: Int = 0
    private(set) var fullmoveNumber: Int = 1
    private(set) var lastMove: ChessMove?
    private(set) var history: [ChessMoveRecord] = []
    private(set) var capturedByWhite: [ChessPiece] = []
    private(set) var capturedByBlack: [ChessPiece] = []
    private(set) var status: ChessGameStatus = .playing
    var autoTerminateClaimableDraws: Bool = true
    private(set) var initialFEN: String = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"

    private var positionCounts: [String: Int] = [:]
    private var undoStack: [UndoSnapshot] = []
    private var redoStack: [ChessMove] = []

    init() {
        var b = Array<ChessPiece?>(repeating: nil, count: 64)
        let backRank: [ChessPieceKind] = [.rook, .knight, .bishop, .queen, .king, .bishop, .knight, .rook]
        for col in 0..<8 {
            b[col] = ChessPiece(color: .black, kind: backRank[col])
            b[8 + col] = ChessPiece(color: .black, kind: .pawn)
            b[48 + col] = ChessPiece(color: .white, kind: .pawn)
            b[56 + col] = ChessPiece(color: .white, kind: backRank[col])
        }
        self.board = b
        let sig = positionSignature()
        self.positionCounts[sig] = 1
        recomputeStatus()
    }

    init(
        customBoard: [ChessPiece?],
        turn: ChessColor = .white,
        castling: ChessCastlingRights = ChessCastlingRights(whiteKingside: false, whiteQueenside: false, blackKingside: false, blackQueenside: false),
        enPassantTarget: ChessSquare? = nil,
        halfmoveClock: Int = 0,
        fullmoveNumber: Int = 1
    ) {
        precondition(customBoard.count == 64)
        self.board = customBoard
        self.turn = turn
        self.castling = castling
        self.enPassantTarget = enPassantTarget
        self.halfmoveClock = halfmoveClock
        self.fullmoveNumber = fullmoveNumber
        let sig = positionSignature()
        self.positionCounts[sig] = 1
        self.initialFEN = Self.serializeFEN(
            board: customBoard,
            turn: turn,
            castling: castling,
            enPassantTarget: enPassantTarget,
            halfmoveClock: halfmoveClock,
            fullmoveNumber: fullmoveNumber
        )
        recomputeStatus()
    }

    subscript(_ sq: ChessSquare) -> ChessPiece? {
        get { sq.isValid ? board[sq.index] : nil }
        set { if sq.isValid { board[sq.index] = newValue } }
    }

    var canUndo: Bool { !undoStack.isEmpty }
    var canRedo: Bool { !redoStack.isEmpty }
    var canClaimDraw: Bool {
        !status.isGameOver && (halfmoveClock >= 100 || (positionCounts[positionSignature()] ?? 0) >= 3)
    }
    var repetitionCount: Int { positionCounts[positionSignature()] ?? 1 }

    var whiteMaterialAdvantage: Int {
        let whitePts = board.compactMap { $0?.color == .white ? $0?.kind.displayPoints : nil }.reduce(0, +)
        let blackPts = board.compactMap { $0?.color == .black ? $0?.kind.displayPoints : nil }.reduce(0, +)
        return whitePts - blackPts
    }

    func kingSquare(for color: ChessColor) -> ChessSquare? {
        for idx in 0..<64 {
            if let p = board[idx], p.color == color, p.kind == .king {
                return ChessSquare(index: idx)
            }
        }
        return nil
    }

    func isKingInCheck(_ color: ChessColor) -> Bool {
        guard let kSq = kingSquare(for: color) else { return false }
        return isSquareAttacked(kSq, by: color.opposite)
    }

    func isSquareAttacked(_ target: ChessSquare, by attacker: ChessColor) -> Bool {
        // 1. Pawn attacks
        let pawnSourceRow = attacker == .white ? target.row + 1 : target.row - 1
        if pawnSourceRow >= 0 && pawnSourceRow < 8 {
            for dc in [-1, 1] {
                let c = target.col + dc
                if c >= 0 && c < 8, let p = board[pawnSourceRow * 8 + c], p.color == attacker, p.kind == .pawn {
                    return true
                }
            }
        }
        // 2. Knight attacks
        let knightOffsets = [(-2, -1), (-2, 1), (-1, -2), (-1, 2), (1, -2), (1, 2), (2, -1), (2, 1)]
        for (dr, dc) in knightOffsets {
            let r = target.row + dr, c = target.col + dc
            if r >= 0 && r < 8 && c >= 0 && c < 8, let p = board[r * 8 + c], p.color == attacker, p.kind == .knight {
                return true
            }
        }
        // 3. King attacks
        for dr in -1...1 {
            for dc in -1...1 where dr != 0 || dc != 0 {
                let r = target.row + dr, c = target.col + dc
                if r >= 0 && r < 8 && c >= 0 && c < 8, let p = board[r * 8 + c], p.color == attacker, p.kind == .king {
                    return true
                }
            }
        }
        // 4. Orthogonal sliding (Rook / Queen)
        let ortho = [(-1, 0), (1, 0), (0, -1), (0, 1)]
        for (dr, dc) in ortho {
            var r = target.row + dr, c = target.col + dc
            while r >= 0 && r < 8 && c >= 0 && c < 8 {
                if let p = board[r * 8 + c] {
                    if p.color == attacker && (p.kind == .rook || p.kind == .queen) { return true }
                    break
                }
                r += dr; c += dc
            }
        }
        // 5. Diagonal sliding (Bishop / Queen)
        let diag = [(-1, -1), (-1, 1), (1, -1), (1, 1)]
        for (dr, dc) in diag {
            var r = target.row + dr, c = target.col + dc
            while r >= 0 && r < 8 && c >= 0 && c < 8 {
                if let p = board[r * 8 + c] {
                    if p.color == attacker && (p.kind == .bishop || p.kind == .queen) { return true }
                    break
                }
                r += dr; c += dc
            }
        }
        return false
    }

    func legalMoves(from sq: ChessSquare) -> [ChessMove] {
        guard !status.isGameOver, let piece = self[sq], piece.color == turn else { return [] }
        return pseudoLegalMoves(from: sq, piece: piece).filter { candidate in
            var copy = self
            copy.applyUnchecked(candidate)
            return !copy.isKingInCheck(piece.color)
        }
    }

    func allLegalMoves() -> [ChessMove] {
        guard !status.isGameOver else { return [] }
        var moves = [ChessMove]()
        moves.reserveCapacity(40)
        for idx in 0..<64 {
            if let piece = board[idx], piece.color == turn {
                let sq = ChessSquare(index: idx)
                for candidate in pseudoLegalMoves(from: sq, piece: piece) {
                    var copy = self
                    copy.applyUnchecked(candidate)
                    if !copy.isKingInCheck(piece.color) {
                        moves.append(candidate)
                    }
                }
            }
        }
        return moves
    }

    private func pseudoLegalMoves(from sq: ChessSquare, piece: ChessPiece) -> [ChessMove] {
        var moves = [ChessMove]()
        switch piece.kind {
        case .pawn:
            let dir = piece.color == .white ? -1 : 1
            let startRow = piece.color == .white ? 6 : 1
            let promoRow = piece.color == .white ? 0 : 7
            let oneStep = ChessSquare(row: sq.row + dir, col: sq.col)
            if oneStep.isValid && self[oneStep] == nil {
                appendPawnMove(from: sq, to: oneStep, promoRow: promoRow, captured: nil, into: &moves)
                let twoStep = ChessSquare(row: sq.row + dir * 2, col: sq.col)
                if sq.row == startRow && self[twoStep] == nil {
                    moves.append(ChessMove(from: sq, to: twoStep))
                }
            }
            for dc in [-1, 1] {
                let diag = ChessSquare(row: sq.row + dir, col: sq.col + dc)
                guard diag.isValid else { continue }
                if let target = self[diag], target.color != piece.color {
                    appendPawnMove(from: sq, to: diag, promoRow: promoRow, captured: target, into: &moves)
                } else if let ep = enPassantTarget, ep == diag {
                    let capturedSq = ChessSquare(row: sq.row, col: diag.col)
                    if let epPawn = self[capturedSq], epPawn.color != piece.color, epPawn.kind == .pawn {
                        moves.append(ChessMove(from: sq, to: diag, isEnPassant: true, captured: epPawn))
                    }
                }
            }

        case .knight:
            for (dr, dc) in [(-2, -1), (-2, 1), (-1, -2), (-1, 2), (1, -2), (1, 2), (2, -1), (2, 1)] {
                let dst = ChessSquare(row: sq.row + dr, col: sq.col + dc)
                guard dst.isValid else { continue }
                if let target = self[dst] {
                    if target.color != piece.color { moves.append(ChessMove(from: sq, to: dst, captured: target)) }
                } else {
                    moves.append(ChessMove(from: sq, to: dst))
                }
            }

        case .bishop:
            appendSlidingMoves(from: sq, color: piece.color, dirs: [(-1, -1), (-1, 1), (1, -1), (1, 1)], into: &moves)

        case .rook:
            appendSlidingMoves(from: sq, color: piece.color, dirs: [(-1, 0), (1, 0), (0, -1), (0, 1)], into: &moves)

        case .queen:
            appendSlidingMoves(from: sq, color: piece.color, dirs: [(-1, -1), (-1, 1), (1, -1), (1, 1), (-1, 0), (1, 0), (0, -1), (0, 1)], into: &moves)

        case .king:
            for dr in -1...1 {
                for dc in -1...1 where dr != 0 || dc != 0 {
                    let dst = ChessSquare(row: sq.row + dr, col: sq.col + dc)
                    guard dst.isValid else { continue }
                    if let target = self[dst] {
                        if target.color != piece.color { moves.append(ChessMove(from: sq, to: dst, captured: target)) }
                    } else {
                        moves.append(ChessMove(from: sq, to: dst))
                    }
                }
            }
            appendCastlingMoves(from: sq, color: piece.color, into: &moves)
        }
        return moves
    }

    private func appendPawnMove(from: ChessSquare, to: ChessSquare, promoRow: Int, captured: ChessPiece?, into moves: inout [ChessMove]) {
        if to.row == promoRow {
            for kind in [ChessPieceKind.queen, .rook, .bishop, .knight] {
                moves.append(ChessMove(from: from, to: to, promotion: kind, captured: captured))
            }
        } else {
            moves.append(ChessMove(from: from, to: to, captured: captured))
        }
    }

    private func appendSlidingMoves(from sq: ChessSquare, color: ChessColor, dirs: [(Int, Int)], into moves: inout [ChessMove]) {
        for (dr, dc) in dirs {
            var r = sq.row + dr, c = sq.col + dc
            while r >= 0 && r < 8 && c >= 0 && c < 8 {
                let dst = ChessSquare(row: r, col: c)
                if let target = board[dst.index] {
                    if target.color != color {
                        moves.append(ChessMove(from: sq, to: dst, captured: target))
                    }
                    break
                } else {
                    moves.append(ChessMove(from: sq, to: dst))
                }
                r += dr; c += dc
            }
        }
    }

    private func appendCastlingMoves(from sq: ChessSquare, color: ChessColor, into moves: inout [ChessMove]) {
        let homeRow = color == .white ? 7 : 0
        guard sq.row == homeRow && sq.col == 4 else { return }
        guard !isSquareAttacked(sq, by: color.opposite) else { return }

        let canKS = color == .white ? castling.whiteKingside : castling.blackKingside
        if canKS,
           board[homeRow * 8 + 5] == nil,
           board[homeRow * 8 + 6] == nil,
           let rook = board[homeRow * 8 + 7], rook.color == color, rook.kind == .rook,
           !isSquareAttacked(ChessSquare(row: homeRow, col: 5), by: color.opposite),
           !isSquareAttacked(ChessSquare(row: homeRow, col: 6), by: color.opposite) {
            moves.append(ChessMove(from: sq, to: ChessSquare(row: homeRow, col: 6), isCastleKingside: true))
        }

        let canQS = color == .white ? castling.whiteQueenside : castling.blackQueenside
        if canQS,
           board[homeRow * 8 + 1] == nil,
           board[homeRow * 8 + 2] == nil,
           board[homeRow * 8 + 3] == nil,
           let rook = board[homeRow * 8 + 0], rook.color == color, rook.kind == .rook,
           !isSquareAttacked(ChessSquare(row: homeRow, col: 3), by: color.opposite),
           !isSquareAttacked(ChessSquare(row: homeRow, col: 2), by: color.opposite) {
            moves.append(ChessMove(from: sq, to: ChessSquare(row: homeRow, col: 2), isCastleQueenside: true))
        }
    }

    /// Fast unchecked board mutation used both during AI search and committed moves.
    mutating func applyUnchecked(_ move: ChessMove) {
        guard let moving = self[move.from] else { return }
        self[move.from] = nil

        if move.isEnPassant {
            let capSq = ChessSquare(row: move.from.row, col: move.to.col)
            self[capSq] = nil
        }

        let placedKind = move.promotion ?? moving.kind
        self[move.to] = ChessPiece(color: moving.color, kind: placedKind)

        if move.isCastleKingside {
            let row = move.from.row
            let rook = board[row * 8 + 7]
            board[row * 8 + 7] = nil
            board[row * 8 + 5] = rook
        } else if move.isCastleQueenside {
            let row = move.from.row
            let rook = board[row * 8 + 0]
            board[row * 8 + 0] = nil
            board[row * 8 + 3] = rook
        }

        // Update castling rights when king or rooks move/get captured
        if moving.kind == .king {
            if moving.color == .white { castling.whiteKingside = false; castling.whiteQueenside = false }
            else { castling.blackKingside = false; castling.blackQueenside = false }
        }
        for touched in [move.from, move.to] {
            if touched == ChessSquare(row: 7, col: 7) { castling.whiteKingside = false }
            if touched == ChessSquare(row: 7, col: 0) { castling.whiteQueenside = false }
            if touched == ChessSquare(row: 0, col: 7) { castling.blackKingside = false }
            if touched == ChessSquare(row: 0, col: 0) { castling.blackQueenside = false }
        }

        // Update en passant square
        if moving.kind == .pawn && abs(move.to.row - move.from.row) == 2 {
            enPassantTarget = ChessSquare(row: (move.from.row + move.to.row) / 2, col: move.from.col)
        } else {
            enPassantTarget = nil
        }

        if moving.kind == .pawn || move.captured != nil {
            halfmoveClock = 0
        } else {
            halfmoveClock += 1
        }
        if moving.color == .black {
            fullmoveNumber += 1
        }
        turn = moving.color.opposite
        lastMove = move
    }

    @discardableResult
    mutating func makeMove(_ requested: ChessMove) -> Bool {
        guard !status.isGameOver else { return false }
        let legal = legalMoves(from: requested.from)
        guard let matched = legal.first(where: { $0.to == requested.to && $0.promotion == requested.promotion }) else {
            return false
        }
        let mover = turn
        let moveNum = fullmoveNumber
        let sanBase = formatSANBase(matched, legalPool: allLegalMoves())

        undoStack.append(UndoSnapshot(
            board: board,
            turn: turn,
            castling: castling,
            enPassantTarget: enPassantTarget,
            halfmoveClock: halfmoveClock,
            fullmoveNumber: fullmoveNumber,
            lastMove: lastMove,
            capturedByWhite: capturedByWhite,
            capturedByBlack: capturedByBlack,
            positionCounts: positionCounts
        ))
        redoStack.removeAll()

        if let cap = matched.captured {
            if mover == .white { capturedByWhite.append(cap) } else { capturedByBlack.append(cap) }
        }

        applyUnchecked(matched)
        let sig = positionSignature()
        positionCounts[sig, default: 0] += 1
        recomputeStatus()

        let suffix: String
        switch status {
        case .checkmate: suffix = "#"
        case .check: suffix = "+"
        default: suffix = ""
        }
        history.append(ChessMoveRecord(move: matched, san: sanBase + suffix, mover: mover, fullmoveNumber: moveNum))
        return true
    }

    @discardableResult
    mutating func undoLastMove() -> Bool {
        guard let snap = undoStack.popLast() else { return false }
        if let last = history.popLast() {
            redoStack.append(last.move)
        }
        board = snap.board
        turn = snap.turn
        castling = snap.castling
        enPassantTarget = snap.enPassantTarget
        halfmoveClock = snap.halfmoveClock
        fullmoveNumber = snap.fullmoveNumber
        lastMove = snap.lastMove
        capturedByWhite = snap.capturedByWhite
        capturedByBlack = snap.capturedByBlack
        positionCounts = snap.positionCounts
        recomputeStatus()
        return true
    }

    @discardableResult
    mutating func redoLastMove() -> Bool {
        guard let nextMove = redoStack.popLast() else { return false }
        let savedRedo = redoStack
        let ok = makeMove(nextMove)
        if ok {
            redoStack = savedRedo
        }
        return ok
    }

    mutating func claimDraw() -> Bool {
        guard !status.isGameOver else { return false }
        if halfmoveClock >= 100 {
            status = .drawFiftyMoveRule
            return true
        }
        if (positionCounts[positionSignature()] ?? 0) >= 3 {
            status = .drawThreefoldRepetition
            return true
        }
        status = .drawByAgreement
        return true
    }

    mutating func resign(side: ChessColor) {
        guard !status.isGameOver else { return }
        status = .resigned(winner: side.opposite)
    }

    private mutating func recomputeStatus() {
        let inCheck = isKingInCheck(turn)
        let hasLegal = hasAnyLegalMove()
        if !hasLegal {
            status = inCheck ? .checkmate(winner: turn.opposite) : .stalemate
            return
        }
        if isInsufficientMaterial() {
            status = .drawInsufficientMaterial
            return
        }
        if halfmoveClock >= 150 {
            status = .drawSeventyFiveMoveRule
            return
        }
        if (positionCounts[positionSignature()] ?? 0) >= 5 {
            status = .drawFivefoldRepetition
            return
        }
        if autoTerminateClaimableDraws {
            if halfmoveClock >= 100 {
                status = .drawFiftyMoveRule
                return
            }
            if (positionCounts[positionSignature()] ?? 0) >= 3 {
                status = .drawThreefoldRepetition
                return
            }
        }
        status = inCheck ? .check(turn) : .playing
    }

    private func hasAnyLegalMove() -> Bool {
        for idx in 0..<64 {
            if let p = board[idx], p.color == turn {
                let sq = ChessSquare(index: idx)
                for candidate in pseudoLegalMoves(from: sq, piece: p) {
                    var copy = self
                    copy.applyUnchecked(candidate)
                    if !copy.isKingInCheck(p.color) { return true }
                }
            }
        }
        return false
    }

    private func isInsufficientMaterial() -> Bool {
        var minorPieces = [(ChessPiece, ChessSquare)]()
        for idx in 0..<64 {
            guard let p = board[idx] else { continue }
            switch p.kind {
            case .king: continue
            case .pawn, .rook, .queen: return false
            case .bishop, .knight: minorPieces.append((p, ChessSquare(index: idx)))
            }
        }
        if minorPieces.count <= 1 { return true }
        if minorPieces.count == 2,
           minorPieces[0].0.kind == .bishop,
           minorPieces[1].0.kind == .bishop,
           minorPieces[0].1.isLightSquare == minorPieces[1].1.isLightSquare {
            return true
        }
        return false
    }

    /// FIDE Art. 9.2.2: en passant square only differentiates repetition when a legal capture exists.
    private func hasLegalEnPassantCapture() -> Bool {
        guard let ep = enPassantTarget else { return false }
        let pawnRow = turn == .white ? ep.row + 1 : ep.row - 1
        guard pawnRow >= 0 && pawnRow < 8 else { return false }
        for dc in [-1, 1] {
            let col = ep.col + dc
            guard col >= 0 && col < 8 else { continue }
            let from = ChessSquare(row: pawnRow, col: col)
            guard self[from] == ChessPiece(color: turn, kind: .pawn) else { continue }
            let cap = ChessPiece(color: turn.opposite, kind: .pawn)
            let mv = ChessMove(from: from, to: ep, isEnPassant: true, captured: cap)
            var next = self
            next.applyUnchecked(mv)
            if !next.isKingInCheck(turn) { return true }
        }
        return false
    }

    private func positionSignature() -> String {
        var chars = [Character]()
        chars.reserveCapacity(72)
        for idx in 0..<64 {
            if let p = board[idx] {
                let base: Character
                switch p.kind {
                case .pawn: base = "p"
                case .knight: base = "n"
                case .bishop: base = "b"
                case .rook: base = "r"
                case .queen: base = "q"
                case .king: base = "k"
                }
                chars.append(p.color == .white ? Character(base.uppercased()) : base)
            } else {
                chars.append(".")
            }
        }
        chars.append(turn == .white ? "w" : "b")
        chars.append(castling.whiteKingside ? "K" : "-")
        chars.append(castling.whiteQueenside ? "Q" : "-")
        chars.append(castling.blackKingside ? "k" : "-")
        chars.append(castling.blackQueenside ? "q" : "-")
        if hasLegalEnPassantCapture(), let ep = enPassantTarget {
            chars.append(contentsOf: ep.algebraic)
        }
        return String(chars)
    }

    private func formatSANBase(_ move: ChessMove, legalPool: [ChessMove]) -> String {
        if move.isCastleKingside { return "O-O" }
        if move.isCastleQueenside { return "O-O-O" }
        guard let piece = self[move.from] else { return move.to.algebraic }
        let isCapture = move.captured != nil
        var out = ""
        if piece.kind == .pawn {
            if isCapture { out += "\(move.from.fileChar)x" }
            out += move.to.algebraic
            if let promo = move.promotion { out += "=\(promo.sanLetter)" }
            return out
        }
        out += piece.kind.sanLetter
        let ambiguous = legalPool.filter {
            $0.from != move.from && $0.to == move.to && self[$0.from]?.kind == piece.kind
        }
        if !ambiguous.isEmpty {
            let sameFile = ambiguous.contains { $0.from.col == move.from.col }
            let sameRank = ambiguous.contains { $0.from.row == move.from.row }
            if !sameFile { out += "\(move.from.fileChar)" }
            else if !sameRank { out += "\(move.from.rankNumber)" }
            else { out += move.from.algebraic }
        }
        if isCapture { out += "x" }
        out += move.to.algebraic
        return out
    }
}
