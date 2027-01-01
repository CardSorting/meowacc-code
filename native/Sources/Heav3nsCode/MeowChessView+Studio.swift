// [LAYER: UI]
import AppKit
import Foundation

extension MeowChessView {
    // MARK: - History Scrubbing & FEN/PGN Studio

    func stepHistoryStart() { if !game.history.isEmpty { jumpToHistoryPly(0) } }

    func stepHistoryBack() {
        guard !game.history.isEmpty else { return }
        jumpToHistoryPly(max(0, (reviewPlyIndex ?? game.history.count) - 1))
    }

    func stepHistoryForward() {
        guard let current = reviewPlyIndex else { return }
        jumpToHistoryPly(current + 1 >= game.history.count ? nil : current + 1)
    }

    func jumpToHistoryPly(_ ply: Int?) {
        reviewPlyIndex = (ply.flatMap { ($0 >= 0 && $0 < game.history.count) ? $0 : nil })
        boardCanvas.hintArrow = nil
        refreshBoardUI(commentary: nil)
    }

    func jumpToKeyMistake() {
        guard let ply = gameReviewSummary?.keyMistakePly else { return }
        jumpToHistoryPly(max(0, ply))
        if let assessment = moveAssessments.first(where: { $0.plyIndex == ply }) {
            commentaryLabel.stringValue = assessment.explanation
        }
    }

    func toggleFenPgnBar() {
        fenPgnBar.isHidden.toggle()
        if !fenPgnBar.isHidden {
            fenPgnField.stringValue = game.toFEN()
            window?.makeFirstResponder(fenPgnField)
        }
    }

    func loadCustomFENOrPGN() {
        let raw = fenPgnField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        let loaded: MeowChessState?
        if let fromFEN = MeowChessState(fen: raw) {
            loaded = fromFEN
        } else {
            loaded = MeowChessState.fromPGN(raw)
        }
        guard let valid = loaded else {
            commentaryLabel.stringValue = "Could not parse FEN or PGN — verify format and try again."
            return
        }
        cancelPendingAI()
        if mode == .onlineRanked {
            stopOnlineTimers()
            mode = .vsCompanion
            modeControl.selectedSegment = 0
            vsCompanionControls.isHidden = false
            onlineControls.isHidden = true
            boardCanvas.allowPremove = false
            boardCanvas.clearPremove()
        }
        reviewPlyIndex = nil
        boardCanvas.hintArrow = nil
        moveAssessments.removeAll()
        gameReviewSummary = nil
        game = valid
        if mode == .puzzles {
            mode = .vsCompanion
            modeControl.selectedSegment = 0
            vsCompanionControls.isHidden = false
            puzzleControls.isHidden = true
        }
        playerColor = valid.turn
        sideControl.selectedSegment = playerColor == .white ? 0 : 1
        boardCanvas.playerColor = playerColor
        boardCanvas.interactionEnabled = !valid.status.isGameOver
        fenPgnBar.isHidden = true
        refreshBoardUI(commentary: "Loaded custom position (\(valid.turn.name) to move).")
        scheduleBackgroundAnalysis(for: valid)
    }

    func copyFEN() {
        let state = displayedState()
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(state.toFEN(), forType: .string)
        commentaryLabel.stringValue = "Copied FEN to clipboard."
    }

    func copyPGN() {
        let pgn = exportPGN()
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(pgn, forType: .string)
        commentaryLabel.stringValue = "Copied PGN (\(game.history.count) ply) to clipboard."
    }

    func exportPGN() -> String {
        if mode == .onlineRanked, let match = activeOnlineMatch {
            let base = game.toPGN(white: match.whiteName, black: match.blackName)
            let ratedTag = match.rated ? "Rated" : "Casual"
            let tc = "\(match.initialMs / 1000)+\(match.incrementMs / 1000)"
            let extraHeaders = [
                "[Event \"MEOW/ACC \(ratedTag) \(match.pool.label) \(match.timeControlLabel)\"]",
                "[Site \"https://meowacc.com/chess\"]",
                "[WhiteElo \"\(match.whiteRatingBefore)\"]",
                "[BlackElo \"\(match.blackRatingBefore)\"]",
                "[TimeControl \"\(tc)\"]"
            ].joined(separator: "\n")
            if let splitRange = base.range(of: "\n\n") {
                return base[..<splitRange.lowerBound] + "\n" + extraHeaders + base[splitRange.lowerBound...]
            }
            return extraHeaders + "\n" + base
        }
        let whiteName = (mode == .vsCompanion && playerColor == .black) ? activeCompanion.name : "Player"
        let blackName = (mode == .vsCompanion && playerColor == .white) ? activeCompanion.name : (mode == .localTwoPlayer ? "Player 2" : "Player")
        return game.toPGN(white: whiteName, black: blackName)
    }

    // MARK: - Interactive Click-to-Jump SAN Move List (Lichess / Chess.com Ergonomics)

    func renderClickableMoveHistory(isReviewing: Bool) {
        let output = NSMutableAttributedString()
        let baseFont = MeowNocturneTypography.notationMono
        let boldFont = NSFont.monospacedSystemFont(ofSize: 11, weight: .bold)

        if game.history.isEmpty {
            output.append(NSAttributedString(string: "1. —", attributes: [
                .font: baseFont,
                .foregroundColor: MeowNocturnePalette.textMuted
            ]))
            moveHistoryText.textStorage?.setAttributedString(output)
            return
        }

        let qualityByPly = Dictionary(uniqueKeysWithValues: moveAssessments.map { ($0.plyIndex, $0.quality.symbol) })
        let activePly = reviewPlyIndex ?? game.history.count

        func appendPlyToken(plyNumber: Int, sanText: String, paddedWidth: Int) {
            let isSelected = (plyNumber == activePly)
            var attrs: [NSAttributedString.Key: Any] = [
                .font: isSelected ? boldFont : baseFont,
                .foregroundColor: isSelected ? MeowNocturnePalette.textPearl : MeowNocturnePalette.textSilver
            ]
            if let url = URL(string: "meowchess://ply/\(plyNumber)") {
                attrs[.link] = url
            }
            if isSelected {
                attrs[.backgroundColor] = MeowNocturnePalette.violetPrimary.withAlphaComponent(0.38)
            }
            output.append(NSAttributedString(string: sanText, attributes: attrs))
            let pad = max(1, paddedWidth - sanText.count)
            output.append(NSAttributedString(string: String(repeating: " ", count: pad), attributes: [
                .font: baseFont,
                .foregroundColor: MeowNocturnePalette.textMuted
            ]))
        }

        var i = 0
        while i < game.history.count {
            let w = game.history[i]
            let numStr = String(format: "%2d. ", w.fullmoveNumber)
            output.append(NSAttributedString(string: numStr, attributes: [
                .font: baseFont,
                .foregroundColor: MeowNocturnePalette.textMuted
            ]))

            let wMark = qualityByPly[i] ?? ""
            appendPlyToken(plyNumber: i + 1, sanText: w.san + wMark, paddedWidth: 9)

            if i + 1 < game.history.count {
                let b = game.history[i + 1]
                let bMark = qualityByPly[i + 1] ?? ""
                appendPlyToken(plyNumber: i + 2, sanText: b.san + bMark, paddedWidth: 1)
            }
            if i + 2 < game.history.count {
                output.append(NSAttributedString(string: "\n", attributes: [.font: baseFont]))
            }
            i += 2
        }

        moveHistoryText.textStorage?.setAttributedString(output)
        if !isReviewing {
            moveHistoryText.scrollToEndOfDocument(nil)
        }
    }

    @discardableResult
    func handleMoveHistoryLink(_ link: Any) -> Bool {
        let urlString: String?
        if let url = link as? URL { urlString = url.absoluteString }
        else if let str = link as? String { urlString = str }
        else { urlString = nil }
        guard let urlString, urlString.hasPrefix("meowchess://ply/"),
              let ply = Int(urlString.dropFirst("meowchess://ply/".count)) else {
            return false
        }
        jumpToHistoryPly(ply >= game.history.count ? nil : max(0, ply))
        return true
    }
}

extension MeowChessView: NSTextViewDelegate {
    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        handleMoveHistoryLink(link)
    }
}
