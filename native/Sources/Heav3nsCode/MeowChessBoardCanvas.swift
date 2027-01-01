// [LAYER: UI]
import AppKit
import Foundation

/// High-craft responsive 8x8 AppKit chessboard centerpiece supporting click-to-move,
/// smooth drag-and-drop, 60fps authoritative piece slide/castling animations, capture ripples,
/// legal-target hover illumination, engine hint arrows, and full keyboard accessibility.
final class MeowChessBoardCanvas: NSView {
    private struct PieceSlide {
        let piece: ChessPiece
        let from: ChessSquare
        let to: ChessSquare
        let startedAt: TimeInterval
        let duration: TimeInterval
    }

    private struct CaptureRipple {
        let square: ChessSquare
        let startedAt: TimeInterval
        let duration: TimeInterval
        let isCheck: Bool
    }

    private struct InvalidShake {
        let square: ChessSquare
        let startedAt: TimeInterval
        let duration: TimeInterval
    }

    /// Semantic VoiceOver element for an individual board square (`a1`..`h8`).
    final class SquareAccessibilityElement: NSAccessibilityElement {
        let square: ChessSquare
        weak var owner: MeowChessBoardCanvas?

        init(square: ChessSquare, owner: MeowChessBoardCanvas) {
            self.square = square
            self.owner = owner
            super.init()
            setAccessibilityRole(.button)
            setAccessibilityParent(owner)
        }

        override func accessibilityLabel() -> String? {
            owner?.accessibilityDescription(for: square)
        }

        override func accessibilityFrame() -> NSRect {
            owner?.screenFrame(for: square) ?? .zero
        }

        override func accessibilityPerformPress() -> Bool {
            owner?.activateSquareFromAccessibility(square) ?? false
        }

        func dispose() {
            owner = nil
        }
    }

    var onMoveRequested: ((ChessSquare, ChessSquare) -> Void)?
    var onEscapePressed: (() -> Void)?
    var onBoardFrameChanged: ((CGRect) -> Void)?
    var onPremoveChanged: (((from: ChessSquare, to: ChessSquare)?) -> Void)?
    var onHistoryScrubRequested: ((Int) -> Void)?
    var onFlipRequested: (() -> Void)?

    private(set) var state = MeowChessState()
    var theme: ChessBoardTheme = .nocturneViolet { didSet { needsDisplay = true } }
    var boardFlipped: Bool = false { didSet { cancelAnimations(); needsDisplay = true } }
    var showCoordinates: Bool = true { didSet { needsDisplay = true } }
    var animationsEnabled: Bool = true { didSet { if !animationsEnabled { cancelAnimations() } } }
    var reduceMotionOverride: Bool? { didSet { if isReducedMotion { cancelAnimations() } } }
    var interactionEnabled: Bool = true { didSet { if !interactionEnabled && !allowPremove { clearSelection() } } }
    var allowBothColors: Bool = false
    var allowPremove: Bool = false { didSet { if !allowPremove { clearPremove() } } }
    var playerColor: ChessColor = .white
    var hintArrow: (from: ChessSquare, to: ChessSquare)? { didSet { needsDisplay = true } }
    private(set) var queuedPremove: (from: ChessSquare, to: ChessSquare)? { didSet { needsDisplay = true } }
    private var premoveOrigin: ChessSquare?
    var annotatedSquares: Set<ChessSquare> = []
    var annotatedArrows: [ChessBoardArrow] = []
    var rightDragOrigin: ChessSquare?
    var pieceRenderer: MeowChessPieceRenderer = .shared
    var motionScheduler: MeowChessMotionScheduler = .shared

    private(set) var selectedSquare: ChessSquare?
    private(set) var legalTargets: [ChessSquare: [ChessMove]] = [:]
    private(set) var hoveredSquare: ChessSquare?
    private(set) var isAnimatingPiece: Bool = false
    private(set) var invalidShakeCount: Int = 0
    private var focusedSquare: ChessSquare = ChessSquare(row: 6, col: 4)
    private var showingKeyboardFocus: Bool = false

    private var draggingFrom: ChessSquare?
    private var draggingPiece: ChessPiece?
    private var dragPoint: NSPoint = .zero
    private var didDragBeyondThreshold: Bool = false
    private var dragOriginPoint: NSPoint = .zero

    private var activeSlides = [PieceSlide]()
    private var activeRipple: CaptureRipple?
    private var activeShake: InvalidShake?
    private var motionToken: UUID?
    private var trackingAreaRef: NSTrackingArea?
    private lazy var squareAccessibilityElements: [SquareAccessibilityElement] = (0..<64).map {
        SquareAccessibilityElement(square: ChessSquare(index: $0), owner: self)
    }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    private var isReducedMotion: Bool {
        reduceMotionOverride ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("8 by 8 Chessboard. Use mouse drag or click, or arrow keys and Space to move pieces.")
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        cancelAnimations()
        squareAccessibilityElements.forEach { $0.dispose() }
        if let trackingAreaRef { removeTrackingArea(trackingAreaRef); self.trackingAreaRef = nil }
        onMoveRequested = nil
        onEscapePressed = nil
        onBoardFrameChanged = nil
        onPremoveChanged = nil
        onHistoryScrubRequested = nil
        onFlipRequested = nil
    }

    override func layout() {
        super.layout()
        let outer = outerFrameRect()
        if outer.height >= 64 {
            onBoardFrameChanged?(outer)
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingAreaRef { removeTrackingArea(trackingAreaRef) }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingAreaRef = area
    }

    /// Authoritative state update without animation (e.g., reset, undo, history scrub, restore).
    func update(state: MeowChessState) {
        cancelAnimations()
        self.state = state
        clearSelection()
        updateAccessibilityValue()
        needsDisplay = true
    }

    /// Commits authoritative `newState` immediately while smoothly animating the moved piece(s)
    /// (including castling rook) and optional capture/check ripple. Interruptions always settle cleanly.
    func animateTransition(move: ChessMove, into newState: MeowChessState, skipSlide: Bool = false) {
        cancelAnimations()
        self.state = newState
        clearSelection()
        updateAccessibilityValue()

        let duration = MeowNocturneMotion.effectiveDuration(MeowNocturneMotion.pieceSlideDuration, reduceMotion: isReducedMotion || !animationsEnabled)
        guard duration > 0 else {
            needsDisplay = true
            return
        }

        let now = Date().timeIntervalSinceReferenceDate
        if !skipSlide, let landedPiece = newState[move.to] {
            activeSlides.append(PieceSlide(piece: landedPiece, from: move.from, to: move.to, startedAt: now, duration: duration))
            if move.isCastleKingside {
                let row = move.from.row
                let rookTo = ChessSquare(row: row, col: 5)
                if let rook = newState[rookTo] {
                    activeSlides.append(PieceSlide(piece: rook, from: ChessSquare(row: row, col: 7), to: rookTo, startedAt: now, duration: duration))
                }
            } else if move.isCastleQueenside {
                let row = move.from.row
                let rookTo = ChessSquare(row: row, col: 3)
                if let rook = newState[rookTo] {
                    activeSlides.append(PieceSlide(piece: rook, from: ChessSquare(row: row, col: 0), to: rookTo, startedAt: now, duration: duration))
                }
            }
        }

        let isCheck: Bool
        if case .check = newState.status { isCheck = true }
        else if case .checkmate = newState.status { isCheck = true }
        else { isCheck = false }

        if move.captured != nil || isCheck {
            let rippleSq = isCheck ? (newState.kingSquare(for: newState.turn) ?? move.to) : move.to
            activeRipple = CaptureRipple(square: rippleSq, startedAt: now, duration: MeowNocturneMotion.capturePulseDuration, isCheck: isCheck)
        }

        if !activeSlides.isEmpty || activeRipple != nil {
            startAnimationTimer()
        }
        needsDisplay = true
    }

    func cancelAnimations() {
        motionScheduler.unsubscribe(motionToken)
        motionToken = nil
        activeSlides.removeAll()
        activeRipple = nil
        activeShake = nil
        isAnimatingPiece = false
    }

    private func startAnimationTimer() {
        isAnimatingPiece = true
        guard motionToken == nil else { return }
        motionToken = motionScheduler.subscribe(cadence: .interactive60Hz) { [weak self] now in
            self?.stepAnimations(now: now)
        }
    }

    private func stepAnimations(now: TimeInterval) {
        activeSlides.removeAll { now - $0.startedAt >= $0.duration }
        if let ripple = activeRipple, now - ripple.startedAt >= ripple.duration {
            activeRipple = nil
        }
        if let shake = activeShake, now - shake.startedAt >= shake.duration {
            activeShake = nil
        }
        if activeSlides.isEmpty && activeRipple == nil && activeShake == nil {
            cancelAnimations()
        }
        needsDisplay = true
    }

    func triggerInvalidMoveFeedback(on sq: ChessSquare) {
        invalidShakeCount += 1
        let duration = MeowNocturneMotion.effectiveDuration(MeowNocturneMotion.invalidShakeDuration, reduceMotion: isReducedMotion || !animationsEnabled)
        guard duration > 0 else { return }
        activeShake = InvalidShake(square: sq, startedAt: Date().timeIntervalSinceReferenceDate, duration: duration)
        startAnimationTimer()
        needsDisplay = true
    }

    // MARK: - Semantic 64-Square Accessibility

    override func accessibilityChildren() -> [Any]? {
        squareAccessibilityElements
    }

    func accessibilityDescription(for sq: ChessSquare) -> String {
        var parts = [sq.algebraic]
        if let piece = state[sq] {
            parts.append(piece.accessibleLabel)
        } else {
            parts.append("empty square")
        }
        if selectedSquare == sq {
            parts.append("selected")
        }
        if let targets = legalTargets[sq] {
            let isCap = state[sq] != nil || targets.contains(where: \.isEnPassant)
            parts.append(isCap ? "legal capture" : "legal destination")
        }
        return parts.joined(separator: ", ")
    }

    func screenFrame(for sq: ChessSquare) -> NSRect {
        let bRect = boardRect()
        guard bRect.width > 0 else { return .zero }
        let local = squareRect(for: sq, in: bRect)
        let inWin = convert(local, to: nil)
        return window?.convertToScreen(inWin) ?? inWin
    }

    func activateSquareFromAccessibility(_ sq: ChessSquare) -> Bool {
        guard interactionEnabled, !state.status.isGameOver, (allowBothColors || state.turn == playerColor) else { return false }
        focusedSquare = sq
        showingKeyboardFocus = true
        if let from = selectedSquare, legalTargets[sq] != nil {
            onMoveRequested?(from, sq)
            return true
        }
        if let piece = state[sq], piece.color == state.turn {
            selectSquare(sq)
            return true
        }
        if let from = selectedSquare {
            triggerInvalidMoveFeedback(on: from)
        }
        clearSelection()
        return true
    }

    func announceAccessibility(_ message: String) {
        guard window?.isKeyWindow == true, !message.isEmpty else { return }
        NSAccessibility.post(
            element: self,
            notification: .announcementRequested,
            userInfo: [.announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue]
        )
    }

    private func updateAccessibilityValue() {
        setAccessibilityValue("\(state.turn.name) to move. \(state.status.headline).")
    }

    func clearPremove() {
        let had = queuedPremove != nil || premoveOrigin != nil
        queuedPremove = nil
        premoveOrigin = nil
        if had {
            onPremoveChanged?(nil)
            needsDisplay = true
        }
    }

    func setQueuedPremove(from: ChessSquare, to: ChessSquare) {
        guard from != to else { return }
        premoveOrigin = nil
        queuedPremove = (from, to)
        onPremoveChanged?(queuedPremove)
        needsDisplay = true
    }

    func clearSelection() {
        selectedSquare = nil
        legalTargets.removeAll()
        premoveOrigin = nil
        draggingFrom = nil
        draggingPiece = nil
        didDragBeyondThreshold = false
        needsDisplay = true
    }

    private func outerFrameRect() -> CGRect {
        let side = floor(min(bounds.width, bounds.height) - 6)
        guard side >= 76 else { return .zero }
        let framePad: CGFloat = 6
        let innerSide = floor((side - framePad * 2) / 8.0) * 8.0
        let total = innerSide + framePad * 2
        let x = floor((bounds.width - total) * 0.5)
        let y = floor((bounds.height - total) * 0.5)
        return CGRect(x: x, y: y, width: total, height: total)
    }

    private func boardRect() -> CGRect {
        let outer = outerFrameRect()
        guard outer.width >= 76 else { return .zero }
        return outer.insetBy(dx: 6, dy: 6)
    }

    func squareRect(for sq: ChessSquare, in bRect: CGRect) -> CGRect {
        let cell = bRect.width / 8.0
        let displayRow = boardFlipped ? (7 - sq.row) : sq.row
        let displayCol = boardFlipped ? (7 - sq.col) : sq.col
        return CGRect(x: bRect.minX + CGFloat(displayCol) * cell, y: bRect.minY + CGFloat(displayRow) * cell, width: cell, height: cell)
    }

    private func square(at point: NSPoint) -> ChessSquare? {
        let bRect = boardRect()
        guard bRect.contains(point), bRect.width > 0 else { return nil }
        let cell = bRect.width / 8.0
        let dCol = Int(floor((point.x - bRect.minX) / cell))
        let dRow = Int(floor((point.y - bRect.minY) / cell))
        guard dRow >= 0 && dRow < 8 && dCol >= 0 && dCol < 8 else { return nil }
        let row = boardFlipped ? (7 - dRow) : dRow
        let col = boardFlipped ? (7 - dCol) : dCol
        return ChessSquare(row: row, col: col)
    }

    private func selectSquare(_ sq: ChessSquare) {
        let moves = state.legalMoves(from: sq)
        selectedSquare = sq
        legalTargets = Dictionary(grouping: moves, by: \.to)
        needsDisplay = true
    }

    // MARK: - Hover, Pointer & Drag-and-Drop Interaction

    override func mouseMoved(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        let next = square(at: pt)
        if next != hoveredSquare {
            hoveredSquare = next
            if selectedSquare != nil || next.flatMap({ state[$0] }) != nil {
                needsDisplay = true
            }
        }
    }

    override func mouseExited(with event: NSEvent) {
        if hoveredSquare != nil {
            hoveredSquare = nil
            needsDisplay = true
        }
    }

    override func rightMouseDown(with event: NSEvent) {
        if queuedPremove != nil || premoveOrigin != nil {
            clearPremove()
            return
        }
        let pt = convert(event.locationInWindow, from: nil)
        rightDragOrigin = square(at: pt)
    }

    override func rightMouseUp(with event: NSEvent) {
        guard let origin = rightDragOrigin else { return }
        rightDragOrigin = nil
        let pt = convert(event.locationInWindow, from: nil)
        let target = square(at: pt) ?? origin
        if target == origin {
            if annotatedSquares.contains(origin) { annotatedSquares.remove(origin) }
            else { annotatedSquares.insert(origin) }
            needsDisplay = true
        } else {
            toggleAnnotatedArrow(from: origin, to: target)
        }
    }

    override func mouseDown(with event: NSEvent) {
        showingKeyboardFocus = false
        window?.makeFirstResponder(self)
        clearBoardAnnotations()
        let pt = convert(event.locationInWindow, from: nil)
        guard let sq = square(at: pt) else {
            clearSelection()
            return
        }

        // Lichess / Chess.com premove queueing when waiting for opponent's online move
        if allowPremove && !state.status.isGameOver && !allowBothColors && state.turn != playerColor {
            if let origin = premoveOrigin {
                if sq == origin {
                    clearPremove()
                } else if let p = state[sq], p.color == playerColor {
                    premoveOrigin = sq
                    needsDisplay = true
                } else {
                    setQueuedPremove(from: origin, to: sq)
                }
                return
            }
            if let piece = state[sq], piece.color == playerColor {
                premoveOrigin = sq
                draggingFrom = sq
                draggingPiece = piece
                dragOriginPoint = pt
                dragPoint = pt
                didDragBeyondThreshold = false
                needsDisplay = true
            } else {
                clearPremove()
            }
            return
        }

        guard interactionEnabled, !state.status.isGameOver, (allowBothColors || state.turn == playerColor) else { return }

        if let from = selectedSquare, legalTargets[sq] != nil {
            onMoveRequested?(from, sq)
            return
        }

        if let piece = state[sq], piece.color == state.turn {
            selectSquare(sq)
            draggingFrom = sq
            draggingPiece = piece
            dragOriginPoint = pt
            dragPoint = pt
            didDragBeyondThreshold = false
        } else {
            if let from = selectedSquare {
                triggerInvalidMoveFeedback(on: from)
            }
            clearSelection()
        }
    }

    override func mouseDragged(with event: NSEvent) {
        guard draggingPiece != nil else { return }
        let pt = convert(event.locationInWindow, from: nil)
        dragPoint = pt
        hoveredSquare = square(at: pt)
        if hypot(pt.x - dragOriginPoint.x, pt.y - dragOriginPoint.y) > 6 {
            didDragBeyondThreshold = true
        }
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        guard let from = draggingFrom else { return }
        let pt = convert(event.locationInWindow, from: nil)
        let wasDrag = didDragBeyondThreshold
        draggingFrom = nil
        draggingPiece = nil
        didDragBeyondThreshold = false

        if allowPremove && !allowBothColors && state.turn != playerColor {
            if wasDrag, let target = square(at: pt), target != from {
                setQueuedPremove(from: from, to: target)
            } else {
                needsDisplay = true
            }
            return
        }

        if wasDrag, let target = square(at: pt), target != from, legalTargets[target] != nil {
            onMoveRequested?(from, target)
        } else {
            needsDisplay = true
        }
    }

    // MARK: - Keyboard Navigation

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 { // Escape
            if queuedPremove != nil || premoveOrigin != nil { clearPremove() }
            else if selectedSquare != nil { clearSelection() }
            else { onEscapePressed?() }
            return
        }
        if let chars = event.charactersIgnoringModifiers?.lowercased() {
            if chars == "f" { onFlipRequested?(); return }
            if chars == "[" { onHistoryScrubRequested?(-1); return }
            if chars == "]" { onHistoryScrubRequested?(1); return }
        }
        let step = boardFlipped ? -1 : 1
        switch event.keyCode {
        case 126:
            showingKeyboardFocus = true
            focusedSquare = ChessSquare(row: max(0, min(7, focusedSquare.row - step)), col: focusedSquare.col)
            needsDisplay = true
        case 125:
            showingKeyboardFocus = true
            focusedSquare = ChessSquare(row: max(0, min(7, focusedSquare.row + step)), col: focusedSquare.col)
            needsDisplay = true
        case 123:
            showingKeyboardFocus = true
            focusedSquare = ChessSquare(row: focusedSquare.row, col: max(0, min(7, focusedSquare.col - step)))
            needsDisplay = true
        case 124:
            showingKeyboardFocus = true
            focusedSquare = ChessSquare(row: focusedSquare.row, col: max(0, min(7, focusedSquare.col + step)))
            needsDisplay = true
        case 36, 49:
            showingKeyboardFocus = true
            guard interactionEnabled, !state.status.isGameOver, (allowBothColors || state.turn == playerColor) else { return }
            if let from = selectedSquare, legalTargets[focusedSquare] != nil {
                onMoveRequested?(from, focusedSquare)
            } else if let p = state[focusedSquare], p.color == state.turn {
                selectSquare(focusedSquare)
            } else {
                clearSelection()
            }
        default:
            super.keyDown(with: event)
        }
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let outer = outerFrameRect()
        let bRect = boardRect()
        guard bRect.width >= 64 else { return }
        let cell = bRect.width / 8.0
        let now = Date().timeIntervalSinceReferenceDate

        // 0. Architectural outer frame separating the board cleanly from the Meow Nocturne backdrop
        ctx.saveGState()
        let framePath = NSBezierPath(roundedRect: outer, xRadius: 13, yRadius: 13)
        ctx.setShadow(offset: CGSize(width: 0, height: -4), blur: 16, color: NSColor.black.withAlphaComponent(0.42).cgColor)
        theme.frameColor.setFill()
        framePath.fill()
        ctx.restoreGState()

        MeowNocturnePalette.boardFrameRim.setStroke()
        framePath.lineWidth = 1.0
        framePath.stroke()

        // 1. Rounded inner board clip
        ctx.saveGState()
        let innerPath = NSBezierPath(roundedRect: bRect, xRadius: 8, yRadius: 8)
        innerPath.addClip()

        let checkedKingSq: ChessSquare? = {
            if case .check(let side) = state.status { return state.kingSquare(for: side) }
            if case .checkmate(let winner) = state.status { return state.kingSquare(for: winner.opposite) }
            return nil
        }()
        let winningKingSq: ChessSquare? = {
            if case .checkmate(let winner) = state.status { return state.kingSquare(for: winner) }
            return nil
        }()
        let slidingDestinations = Set(activeSlides.map(\.to))

        for row in 0..<8 {
            for col in 0..<8 {
                let sq = ChessSquare(row: row, col: col)
                let rect = squareRect(for: sq, in: bRect)
                let baseColor = sq.isLightSquare ? theme.lightSquare : theme.darkSquare
                ctx.setFillColor(baseColor.cgColor)
                ctx.fill(rect)

                // Last move golden amber wash
                if let last = state.lastMove, last.from == sq || last.to == sq {
                    ctx.setFillColor(MeowNocturnePalette.goldMove.withAlphaComponent(0.38).cgColor)
                    ctx.fill(rect)
                }

                // Selected square violet illumination
                if selectedSquare == sq {
                    ctx.setFillColor(MeowNocturnePalette.violetPrimary.withAlphaComponent(0.46).cgColor)
                    ctx.fill(rect)
                }

                // Queued premove (magenta/amber tint per Lichess/Chess.com ergonomics)
                if premoveOrigin == sq || queuedPremove?.from == sq || queuedPremove?.to == sq {
                    ctx.setFillColor(MeowNocturnePalette.magentaSubtle.withAlphaComponent(0.42).cgColor)
                    ctx.fill(rect)
                }

                // Right-click tactical annotation ring
                if annotatedSquares.contains(sq) {
                    ctx.setStrokeColor(MeowNocturnePalette.emeraldSuccess.withAlphaComponent(0.85).cgColor)
                    ctx.setLineWidth(max(3.0, cell * 0.08))
                    ctx.strokeEllipse(in: rect.insetBy(dx: cell * 0.08, dy: cell * 0.08))
                }

                // Legal hover highlight (tactile feedback before click/drop!)
                if hoveredSquare == sq && legalTargets[sq] != nil {
                    ctx.setFillColor(MeowNocturnePalette.lavenderHighlight.withAlphaComponent(0.32).cgColor)
                    ctx.fill(rect)
                    ctx.setStrokeColor(MeowNocturnePalette.lavenderHighlight.withAlphaComponent(0.85).cgColor)
                    ctx.setLineWidth(2.0)
                    ctx.stroke(rect.insetBy(dx: 1.5, dy: 1.5))
                }

                // Checked / Checkmated King crimson glow
                if checkedKingSq == sq {
                    ctx.setFillColor(MeowNocturnePalette.crimsonCheck.withAlphaComponent(0.56).cgColor)
                    ctx.fillEllipse(in: rect.insetBy(dx: cell * 0.05, dy: cell * 0.05))
                }

                // Winning King emerald crown ring on checkmate
                if winningKingSq == sq {
                    ctx.setStrokeColor(MeowNocturnePalette.emeraldSuccess.withAlphaComponent(0.90).cgColor)
                    ctx.setLineWidth(max(3.0, cell * 0.07))
                    ctx.strokeEllipse(in: rect.insetBy(dx: cell * 0.07, dy: cell * 0.07))
                }

                // Legal destination markers (including en passant capture rings)
                if let targetMoves = legalTargets[sq] {
                    let isCaptureTarget = state[sq] != nil || targetMoves.contains(where: \.isEnPassant)
                    if isCaptureTarget {
                        ctx.setStrokeColor(NSColor(calibratedWhite: 0.07, alpha: 0.38).cgColor)
                        ctx.setLineWidth(max(3.5, cell * 0.09))
                        ctx.strokeEllipse(in: rect.insetBy(dx: cell * 0.10, dy: cell * 0.10))
                    } else {
                        let dotR = max(5, cell * 0.155)
                        ctx.setFillColor(NSColor(calibratedWhite: 0.07, alpha: 0.28).cgColor)
                        ctx.fillEllipse(in: CGRect(x: rect.midX - dotR, y: rect.midY - dotR, width: dotR * 2, height: dotR * 2))
                    }
                }

                // Configurable coordinate labels
                if showCoordinates {
                    let dRow = boardFlipped ? (7 - row) : row
                    let dCol = boardFlipped ? (7 - col) : col
                    let coordColor = sq.isLightSquare ? theme.darkSquare : theme.lightSquare
                    let coordFont = NSFont.monospacedSystemFont(ofSize: max(9, cell * 0.155), weight: .semibold)
                    if dCol == 0 {
                        let rankStr = NSAttributedString(string: "\(sq.rankNumber)", attributes: [.font: coordFont, .foregroundColor: coordColor])
                        rankStr.draw(at: NSPoint(x: rect.minX + 3, y: rect.minY + 2))
                    }
                    if dRow == 7 {
                        let fileStr = NSAttributedString(string: String(sq.fileChar), attributes: [.font: coordFont, .foregroundColor: coordColor])
                        let sz = fileStr.size()
                        fileStr.draw(at: NSPoint(x: rect.maxX - sz.width - 3, y: rect.maxY - sz.height - 1))
                    }
                }

                // Keyboard focus ring
                if showingKeyboardFocus && focusedSquare == sq {
                    ctx.setStrokeColor(MeowNocturnePalette.cyanHint.cgColor)
                    ctx.setLineWidth(2.6)
                    ctx.stroke(rect.insetBy(dx: 1.5, dy: 1.5))
                }

                // Draw stationary piece (with gentle invalid-move horizontal shake if active)
                if let piece = state[sq],
                   !(didDragBeyondThreshold && draggingFrom == sq),
                   !slidingDestinations.contains(sq) {
                    var drawRect = rect
                    if let shake = activeShake, shake.square == sq {
                        let t = CGFloat(max(0, min(1, (now - shake.startedAt) / shake.duration)))
                        let damp = 1.0 - t
                        let dx = sin(t * .pi * 5.0) * (cell * 0.08) * damp
                        drawRect = drawRect.offsetBy(dx: dx, dy: 0)
                    }
                    pieceRenderer.draw(piece, in: drawRect, onDarkSquare: !sq.isLightSquare, elevated: false, in: ctx)
                }
            }
        }

        // 2. Refined capture / check expanding ripple
        if let ripple = activeRipple {
            let t = CGFloat(max(0, min(1, (now - ripple.startedAt) / ripple.duration)))
            let eased = MeowNocturneMotion.easeOutCubic(t)
            let rRect = squareRect(for: ripple.square, in: bRect)
            let inset = cell * (0.34 - eased * 0.30)
            let ringColor = ripple.isCheck ? MeowNocturnePalette.crimsonCheck : MeowNocturnePalette.lavenderHighlight
            ctx.setStrokeColor(ringColor.withAlphaComponent((1.0 - eased) * 0.78).cgColor)
            ctx.setLineWidth(max(2.0, cell * 0.07 * (1.0 - eased * 0.5)))
            ctx.strokeEllipse(in: rRect.insetBy(dx: inset, dy: inset))
        }

        // 3. Smoothly interpolated sliding pieces (ordinary, capture, castling rook)
        for slide in activeSlides {
            let rawT = CGFloat(max(0, min(1, (now - slide.startedAt) / slide.duration)))
            let eased = MeowNocturneMotion.easeOutCubic(rawT)
            let rFrom = squareRect(for: slide.from, in: bRect)
            let rTo = squareRect(for: slide.to, in: bRect)
            let curX = rFrom.minX + (rTo.minX - rFrom.minX) * eased
            let curY = rFrom.minY + (rTo.minY - rFrom.minY) * eased
            let lift = sin(rawT * .pi) * (cell * 0.08)
            let interpRect = CGRect(x: curX, y: curY - lift, width: cell, height: cell)
            pieceRenderer.draw(slide.piece, in: interpRect, onDarkSquare: !slide.to.isLightSquare, elevated: lift > 1, in: ctx)
        }

        // 4. User right-click tactical arrows + engine hint / coaching arrow
        for userArrow in annotatedArrows {
            drawBoardArrow(
                from: userArrow.from,
                to: userArrow.to,
                color: MeowNocturnePalette.emeraldSuccess.withAlphaComponent(0.76),
                in: bRect,
                cell: cell,
                ctx: ctx
            )
        }
        if let arrow = hintArrow {
            drawBoardArrow(
                from: arrow.from,
                to: arrow.to,
                color: MeowNocturnePalette.cyanHint.withAlphaComponent(0.86),
                in: bRect,
                cell: cell,
                ctx: ctx
            )
        }
        ctx.restoreGState()

        // 5. Floating dragged piece above frame
        if didDragBeyondThreshold, let piece = draggingPiece {
            let dragRect = CGRect(x: dragPoint.x - cell * 0.55, y: dragPoint.y - cell * 0.55, width: cell * 1.1, height: cell * 1.1)
            pieceRenderer.draw(piece, in: dragRect, onDarkSquare: false, elevated: true, in: ctx)
        }
    }
}
