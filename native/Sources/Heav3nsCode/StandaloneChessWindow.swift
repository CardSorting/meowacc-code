// [LAYER: UI]
import AppKit
import Foundation

/// First-class standalone Meow/ACC Chess window, launchable directly from the Launcher or Menu Bar
/// without requiring any open workspace or active agent diff.
final class StandaloneChessWindow: NSWindowController, NSWindowDelegate {
    static let shared = StandaloneChessWindow()

    let chessView: MeowChessView

    init(store: MeowChessPersistenceStore = .shared) {
        self.chessView = MeowChessView(frame: NSRect(x: 0, y: 0, width: 1040, height: 720), store: store)
        self.chessView.isStandalone = true
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1040, height: 720),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "MEOW/ACC Chess"
        window.appearance = NSAppearance(named: .darkAqua)
        window.backgroundColor = MeowNocturnePalette.canvasBase
        window.minSize = NSSize(width: 680, height: 520)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self

        if let content = window.contentView {
            content.addSubview(chessView)
            JourneyStyle.pin(chessView, to: content, inset: 0)
        }
        JourneyStyle.fitWindow(window, center: true)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) unavailable") }

    deinit { dispose() }

    func dispose() {
        chessView.dispose()
    }

    func present() {
        showWindow(nil)
        window?.makeKeyAndOrderFront(nil)
        window?.makeFirstResponder(chessView.boardCanvas)
        if chessView.mode == .onlineRanked {
            chessView.refreshOnlineArenaData()
        }
    }

    func windowWillClose(_ notification: Notification) {
        if !chessView.isOnlineMatchActive
            && chessView.onlineQueueState?.state != "queued"
            && chessView.activeChallengeInvite == nil
        {
            chessView.stopOnlineTimers()
        }
    }
}
