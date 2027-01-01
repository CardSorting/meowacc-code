// [LAYER: PLUMBING]
import Foundation

extension ChessMove {
    /// Standard 4- or 5-character UCI move string (e.g. "e2e4", "e7e8q").
    var uciString: String {
        let promo: String
        switch promotion {
        case .queen: promo = "q"
        case .rook: promo = "r"
        case .bishop: promo = "b"
        case .knight: promo = "n"
        default: promo = ""
        }
        return "\(from.algebraic)\(to.algebraic)\(promo)"
    }

    init?(uci: String) {
        let trimmed = uci.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard trimmed.count == 4 || trimmed.count == 5 else { return nil }
        let chars = Array(trimmed)
        guard let from = ChessSquare(algebraic: String(chars[0...1])),
              let to = ChessSquare(algebraic: String(chars[2...3])) else { return nil }
        var promo: ChessPieceKind? = nil
        if chars.count == 5 {
            switch chars[4] {
            case "q": promo = .queen
            case "r": promo = .rook
            case "b": promo = .bishop
            case "n": promo = .knight
            default: return nil
            }
        }
        self.init(from: from, to: to, promotion: promo)
    }
}

extension MeowChessState {
    static func serializeFEN(
        board: [ChessPiece?],
        turn: ChessColor,
        castling: ChessCastlingRights,
        enPassantTarget: ChessSquare?,
        halfmoveClock: Int,
        fullmoveNumber: Int
    ) -> String {
        var ranks = [String]()
        ranks.reserveCapacity(8)
        for row in 0..<8 {
            var rankStr = ""
            var empty = 0
            for col in 0..<8 {
                if let piece = board[row * 8 + col] {
                    if empty > 0 { rankStr += "\(empty)"; empty = 0 }
                    let ch: Character
                    switch piece.kind {
                    case .pawn: ch = "p"
                    case .knight: ch = "n"
                    case .bishop: ch = "b"
                    case .rook: ch = "r"
                    case .queen: ch = "q"
                    case .king: ch = "k"
                    }
                    rankStr.append(piece.color == .white ? Character(ch.uppercased()) : ch)
                } else {
                    empty += 1
                }
            }
            if empty > 0 { rankStr += "\(empty)" }
            ranks.append(rankStr)
        }
        let placement = ranks.joined(separator: "/")
        let side = turn == .white ? "w" : "b"
        var castlingStr = ""
        if castling.whiteKingside { castlingStr += "K" }
        if castling.whiteQueenside { castlingStr += "Q" }
        if castling.blackKingside { castlingStr += "k" }
        if castling.blackQueenside { castlingStr += "q" }
        if castlingStr.isEmpty { castlingStr = "-" }
        let epStr = enPassantTarget?.algebraic ?? "-"
        return "\(placement) \(side) \(castlingStr) \(epStr) \(halfmoveClock) \(fullmoveNumber)"
    }

    func toFEN() -> String {
        Self.serializeFEN(
            board: board,
            turn: turn,
            castling: castling,
            enPassantTarget: enPassantTarget,
            halfmoveClock: halfmoveClock,
            fullmoveNumber: fullmoveNumber
        )
    }

    /// Strict FIDE FEN parser supporting 4-field or 6-field FEN strings.
    init?(fen: String) {
        let parts = fen.trimmingCharacters(in: .whitespacesAndNewlines).split(whereSeparator: \.isWhitespace).map(String.init)
        guard parts.count >= 4 && parts.count <= 6 else { return nil }

        let ranks = parts[0].split(separator: "/")
        guard ranks.count == 8 else { return nil }

        var parsedBoard = Array<ChessPiece?>(repeating: nil, count: 64)
        var whiteKings = 0
        var blackKings = 0

        for (row, rankStr) in ranks.enumerated() {
            var col = 0
            for ch in rankStr {
                if let emptyCount = ch.wholeNumberValue {
                    guard emptyCount >= 1 && emptyCount <= 8 else { return nil }
                    col += emptyCount
                } else {
                    guard col < 8 else { return nil }
                    let color: ChessColor = ch.isUppercase ? .white : .black
                    let kind: ChessPieceKind
                    switch ch.lowercased() {
                    case "p": kind = .pawn
                    case "n": kind = .knight
                    case "b": kind = .bishop
                    case "r": kind = .rook
                    case "q": kind = .queen
                    case "k":
                        kind = .king
                        if color == .white { whiteKings += 1 } else { blackKings += 1 }
                    default: return nil
                    }
                    parsedBoard[row * 8 + col] = ChessPiece(color: color, kind: kind)
                    col += 1
                }
            }
            guard col == 8 else { return nil }
        }
        guard whiteKings == 1 && blackKings == 1 else { return nil }

        let parsedTurn: ChessColor
        switch parts[1] {
        case "w": parsedTurn = .white
        case "b": parsedTurn = .black
        default: return nil
        }

        var rights = ChessCastlingRights(whiteKingside: false, whiteQueenside: false, blackKingside: false, blackQueenside: false)
        if parts[2] != "-" {
            for ch in parts[2] {
                switch ch {
                case "K": rights.whiteKingside = true
                case "Q": rights.whiteQueenside = true
                case "k": rights.blackKingside = true
                case "q": rights.blackQueenside = true
                default: return nil
                }
            }
        }

        var ep: ChessSquare? = nil
        if parts[3] != "-" {
            guard let parsedEP = ChessSquare(algebraic: parts[3]),
                  parsedEP.row == 2 || parsedEP.row == 5 else { return nil }
            ep = parsedEP
        }

        let halfmove = parts.count >= 5 ? (Int(parts[4]) ?? -1) : 0
        let fullmove = parts.count >= 6 ? (Int(parts[5]) ?? -1) : 1
        guard halfmove >= 0 && fullmove >= 1 else { return nil }

        self.init(
            customBoard: parsedBoard,
            turn: parsedTurn,
            castling: rights,
            enPassantTarget: ep,
            halfmoveClock: halfmove,
            fullmoveNumber: fullmove
        )
    }

    @discardableResult
    mutating func makeUCIMove(_ uci: String) -> Bool {
        guard let parsed = ChessMove(uci: uci) else { return false }
        return makeMove(parsed)
    }

    /// Parses and applies a single Standard Algebraic Notation move (e.g., "Nf3", "exd5", "O-O", "e8=Q+").
    @discardableResult
    mutating func makeSANMove(_ rawSAN: String) -> Bool {
        let cleaned = rawSAN
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "+", with: "")
            .replacingOccurrences(of: "#", with: "")
            .replacingOccurrences(of: "!", with: "")
            .replacingOccurrences(of: "?", with: "")
        guard !cleaned.isEmpty else { return false }

        let legal = allLegalMoves()
        if cleaned == "O-O" || cleaned == "0-0" {
            guard let m = legal.first(where: \.isCastleKingside) else { return false }
            return makeMove(m)
        }
        if cleaned == "O-O-O" || cleaned == "0-0-0" {
            guard let m = legal.first(where: \.isCastleQueenside) else { return false }
            return makeMove(m)
        }

        var working = cleaned
        var promo: ChessPieceKind? = nil
        if let eqIdx = working.firstIndex(of: "=") {
            let afterEq = working[working.index(after: eqIdx)...]
            guard let first = afterEq.first else { return false }
            promo = pieceKindFromSAN(first)
            guard promo != nil else { return false }
            working = String(working[..<eqIdx])
        } else if let last = working.last, "QRBN".contains(last), working.count >= 3 {
            // Support compact promotion notation like "e8Q"
            let candidateDest = String(working.dropLast().suffix(2))
            if ChessSquare(algebraic: candidateDest) != nil {
                promo = pieceKindFromSAN(last)
                working = String(working.dropLast())
            }
        }

        working = working.replacingOccurrences(of: "x", with: "")
        guard working.count >= 2 else { return false }
        let destStr = String(working.suffix(2))
        guard let dest = ChessSquare(algebraic: destStr) else { return false }
        var prefix = String(working.dropLast(2))

        let pieceKind: ChessPieceKind
        if let first = prefix.first, "NBRQK".contains(first) {
            pieceKind = pieceKindFromSAN(first) ?? .pawn
            prefix = String(prefix.dropFirst())
        } else {
            pieceKind = .pawn
        }

        var filterCol: Int? = nil
        var filterRow: Int? = nil
        for ch in prefix {
            if let scalar = ch.unicodeScalars.first, scalar.value >= 97 && scalar.value <= 104 {
                filterCol = Int(scalar.value - 97)
            } else if let rank = ch.wholeNumberValue, rank >= 1 && rank <= 8 {
                filterRow = 8 - rank
            }
        }

        let matches = legal.filter { move in
            guard move.to == dest,
                  move.promotion == promo,
                  self[move.from]?.kind == pieceKind else { return false }
            if let c = filterCol, move.from.col != c { return false }
            if let r = filterRow, move.from.row != r { return false }
            return true
        }
        guard matches.count == 1 else { return false }
        return makeMove(matches[0])
    }

    private func pieceKindFromSAN(_ ch: Character) -> ChessPieceKind? {
        switch ch.uppercased() {
        case "N": return .knight
        case "B": return .bishop
        case "R": return .rook
        case "Q": return .queen
        case "K": return .king
        default: return nil
        }
    }

    /// Exports full standard PGN including headers (and SetUp/FEN tags when starting from a custom position).
    func toPGN(white: String = "Player", black: String = "Kuroha", event: String = "Meow/ACC Chess") -> String {
        let resultToken: String
        switch status {
        case .checkmate(let w), .resigned(let w):
            resultToken = w == .white ? "1-0" : "0-1"
        case .stalemate, .drawInsufficientMaterial, .drawFiftyMoveRule, .drawSeventyFiveMoveRule,
             .drawThreefoldRepetition, .drawFivefoldRepetition, .drawByAgreement:
            resultToken = "1/2-1/2"
        default:
            resultToken = "*"
        }

        var headers = [
            "[Event \"\(event)\"]",
            "[Site \"MEOW/ACC IDE\"]",
            "[White \"\(white)\"]",
            "[Black \"\(black)\"]",
            "[Result \"\(resultToken)\"]"
        ]
        let standardStart = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        if initialFEN != standardStart {
            headers.append("[SetUp \"1\"]")
            headers.append("[FEN \"\(initialFEN)\"]")
        }

        var moveTokens = [String]()
        var idx = 0
        while idx < history.count {
            let rec = history[idx]
            if rec.mover == .white {
                if idx + 1 < history.count, history[idx + 1].mover == .black {
                    moveTokens.append("\(rec.fullmoveNumber). \(rec.san) \(history[idx + 1].san)")
                    idx += 2
                } else {
                    moveTokens.append("\(rec.fullmoveNumber). \(rec.san)")
                    idx += 1
                }
            } else {
                moveTokens.append("\(rec.fullmoveNumber)... \(rec.san)")
                idx += 1
            }
        }
        moveTokens.append(resultToken)
        return headers.joined(separator: "\n") + "\n\n" + moveTokens.joined(separator: " ")
    }

    /// Parses standard PGN (with optional tag pairs, `[FEN "..."]`, comments, NAGs, and variations).
    static func fromPGN(_ pgn: String) -> MeowChessState? {
        var customFEN: String? = nil
        var movetextLines = [String]()

        for rawLine in pgn.components(separatedBy: .newlines) {
            let trimmed = rawLine.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("[") && trimmed.hasSuffix("]") {
                if trimmed.hasPrefix("[FEN \"") {
                    let start = trimmed.index(trimmed.startIndex, offsetBy: 6)
                    if let end = trimmed[start...].firstIndex(of: "\"") {
                        customFEN = String(trimmed[start..<end])
                    }
                }
                continue
            }
            if let semi = trimmed.firstIndex(of: ";") {
                movetextLines.append(String(trimmed[..<semi]))
            } else {
                movetextLines.append(trimmed)
            }
        }

        var state: MeowChessState
        if let fen = customFEN {
            guard let parsed = MeowChessState(fen: fen) else { return nil }
            state = parsed
        } else {
            state = MeowChessState()
        }

        // Strip {brace comments} and nested (RAV variations)
        let joined = movetextLines.joined(separator: " ")
        var stripped = ""
        var braceDepth = 0
        var parenDepth = 0
        for ch in joined {
            if ch == "{" { braceDepth += 1; continue }
            if ch == "}" { braceDepth = max(0, braceDepth - 1); continue }
            if braceDepth > 0 { continue }
            if ch == "(" { parenDepth += 1; continue }
            if ch == ")" { parenDepth = max(0, parenDepth - 1); continue }
            if parenDepth > 0 { continue }
            stripped.append(ch)
        }

        let resultTokens: Set<String> = ["1-0", "0-1", "1/2-1/2", "*"]
        let rawTokens = stripped.split(whereSeparator: \.isWhitespace).map(String.init)
        for token in rawTokens {
            if resultTokens.contains(token) { break }
            if token.hasPrefix("$") { continue }
            // Strip move number prefix like "12." or "12..."
            let san: String
            if let dotIdx = token.lastIndex(of: ".") {
                san = String(token[token.index(after: dotIdx)...])
            } else {
                san = token
            }
            guard !san.isEmpty else { continue }
            guard state.makeSANMove(san) else { return nil }
        }
        return state
    }

    /// Reconstructs the exact board state at any historical ply (`0...history.count`) for review navigation.
    func state(atPly ply: Int) -> MeowChessState {
        let clamped = max(0, min(ply, history.count))
        var replay = MeowChessState(fen: initialFEN) ?? MeowChessState()
        for i in 0..<clamped {
            replay.makeMove(history[i].move)
        }
        return replay
    }

    /// Recursive FIDE Perft leaf-node counter used to mathematically prove legal move generation accuracy.
    func perft(depth: Int) -> UInt64 {
        guard depth > 0 else { return 1 }
        let legal = allLegalMoves()
        if depth == 1 { return UInt64(legal.count) }
        var total: UInt64 = 0
        for move in legal {
            var next = self
            next.applyUnchecked(move)
            total += next.perft(depth: depth - 1)
        }
        return total
    }
}
