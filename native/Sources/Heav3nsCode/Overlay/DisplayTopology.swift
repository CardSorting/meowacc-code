// [LAYER: INFRASTRUCTURE]
import AppKit
import CoreGraphics
import Foundation

/// Authoritative macOS display topology & CGEvent/AX <-> AppKit coordinate conversion engine.
///
/// On macOS multi-monitor setups, `NSScreen.main` is the screen containing the key window,
/// whereas `CGMainDisplayID()` (and all global `CGEvent`/`AXUIElement` coordinates) are anchored
/// to the primary menu-bar display (`NSScreen.screens.first`). Pairing `CGMainDisplayID()` with
/// `NSScreen.main` causes coordinate drift on secondary monitors. `DisplayTopology` resolves the
/// exact `NSScreen` matching `CGMainDisplayID()` and performs pure, testable geometry conversions.
enum DisplayTopology {
    /// Returns the `CGDirectDisplayID` backing an `NSScreen`.
    static func displayID(for screen: NSScreen) -> CGDirectDisplayID {
        (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)
            .map { CGDirectDisplayID($0.uint32Value) } ?? CGMainDisplayID()
    }

    /// Returns the exact `NSScreen` corresponding to `CGMainDisplayID()` (primary display).
    static func primaryScreen() -> NSScreen? {
        let mainId = CGMainDisplayID()
        return NSScreen.screens.first(where: { displayID(for: $0) == mainId }) ?? NSScreen.screens.first ?? NSScreen.main
    }

    /// Resolves the `NSScreen` containing a top-left global CG/AX point across multi-display setups,
    /// falling back to `primaryScreen()` when out of bounds.
    static func screen(containingCGPoint cgPoint: CGPoint) -> NSScreen? {
        let primaryH = primaryLogicalMetrics().size.height
        let appKitPt = NSPoint(x: cgPoint.x, y: primaryH - cgPoint.y)
        return NSScreen.screens.first(where: { $0.frame.contains(appKitPt) }) ?? primaryScreen()
    }

    /// Resolves the `NSScreen` containing the center of a top-left global CG/AX rect.
    static func screen(containingCGRect cgRect: CGRect) -> NSScreen? {
        screen(containingCGPoint: CGPoint(x: cgRect.midX, y: cgRect.midY))
    }

    /// Logical size and backing scale factor of the primary display matching `CGMainDisplayID()`.
    static func primaryLogicalMetrics() -> (size: CGSize, scale: CGFloat) {
        guard let screen = primaryScreen() else {
            return (CGSize(width: 1440, height: 900), 1.0)
        }
        return (screen.frame.size, screen.backingScaleFactor)
    }

    /// Converts a top-left global CG/AX point into AppKit view coordinates inside a full-screen window.
    static func cgPointToWindowLocal(_ cgPoint: CGPoint, windowFrame: CGRect, primaryHeight: CGFloat) -> NSPoint {
        let appKitGlobalY = primaryHeight - cgPoint.y
        return NSPoint(
            x: cgPoint.x - windowFrame.origin.x,
            y: appKitGlobalY - windowFrame.origin.y
        )
    }

    /// Converts a top-left global CG/AX rectangle into AppKit view coordinates inside a full-screen window.
    static func cgRectToWindowLocal(_ cgRect: CGRect, windowFrame: CGRect, primaryHeight: CGFloat) -> NSRect {
        let appKitGlobalY = primaryHeight - cgRect.origin.y - cgRect.height
        return NSRect(
            x: cgRect.origin.x - windowFrame.origin.x,
            y: appKitGlobalY - windowFrame.origin.y,
            width: cgRect.width,
            height: cgRect.height
        )
    }

    /// Inverse conversion: transforms a global AppKit `NSWindow.frame` (bottom-left primary origin)
    /// into top-left global CG/AX screen coordinates (`[x, y, width, height]`) matching `CGEvent`
    /// and the Rust `HS-27` overlay self-click guard (`check_overlay_self_click_guard`).
    static func appKitRectToCG(_ appKitRect: NSRect, primaryHeight: CGFloat) -> CGRect {
        let cgY = primaryHeight - appKitRect.origin.y - appKitRect.size.height
        return CGRect(
            x: appKitRect.origin.x,
            y: cgY,
            width: appKitRect.size.width,
            height: appKitRect.size.height
        )
    }
}
