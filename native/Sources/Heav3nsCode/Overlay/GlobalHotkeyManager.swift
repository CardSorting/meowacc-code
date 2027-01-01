// [LAYER: INFRASTRUCTURE]
import Carbon
import Foundation

enum OverlayGlobalHotkey: UInt32, CaseIterable {
    case toggleOverlayHUD = 1   // Option + Space
    case toggleHandsFreeVoice = 2 // Option + V
    case emergencyPanicStop = 3   // Control + Option + Escape

    var displayShortcut: String {
        switch self {
        case .toggleOverlayHUD: return "⌥Space"
        case .toggleHandsFreeVoice: return "⌥V"
        case .emergencyPanicStop: return "⌃⌥Esc"
        }
    }

    var keyCode: UInt32 {
        switch self {
        case .toggleOverlayHUD: return UInt32(kVK_Space)
        case .toggleHandsFreeVoice: return UInt32(kVK_ANSI_V)
        case .emergencyPanicStop: return UInt32(kVK_Escape)
        }
    }

    var modifiers: UInt32 {
        switch self {
        case .toggleOverlayHUD: return UInt32(optionKey)
        case .toggleHandsFreeVoice: return UInt32(optionKey)
        case .emergencyPanicStop: return UInt32(controlKey | optionKey)
        }
    }
}

/// Registers system-wide macOS Carbon hotkeys so the top-layer overlay, hands-free voice,
/// and emergency panic stop work reliably from any full-screen app or space.
final class GlobalHotkeyManager {
    var onHotkeyPressed: ((OverlayGlobalHotkey) -> Void)?

    private var eventHandlerRef: EventHandlerRef?
    private var hotkeyRefs = [EventHotKeyRef]()
    private static let signature: OSType = 0x484F5652 // 'HOVR'

    deinit { dispose() }

    func registerDefaults() {
        guard eventHandlerRef == nil else { return }
        var eventSpec = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        let status = InstallEventHandler(
            GetApplicationEventTarget(),
            { _, event, userData -> OSStatus in
                guard let userData, let event else { return OSStatus(eventNotHandledErr) }
                var hotKeyID = EventHotKeyID()
                let err = GetEventParameter(
                    event,
                    EventParamName(kEventParamDirectObject),
                    EventParamType(typeEventHotKeyID),
                    nil,
                    MemoryLayout<EventHotKeyID>.size,
                    nil,
                    &hotKeyID
                )
                guard err == noErr, let kind = OverlayGlobalHotkey(rawValue: hotKeyID.id) else {
                    return OSStatus(eventNotHandledErr)
                }
                let manager = Unmanaged<GlobalHotkeyManager>.fromOpaque(userData).takeUnretainedValue()
                DispatchQueue.main.async { [weak manager] in
                    manager?.onHotkeyPressed?(kind)
                }
                return noErr
            },
            1,
            &eventSpec,
            selfPtr,
            &eventHandlerRef
        )
        guard status == noErr else { return }

        for kind in OverlayGlobalHotkey.allCases {
            var ref: EventHotKeyRef?
            let hkID = EventHotKeyID(signature: Self.signature, id: kind.rawValue)
            if RegisterEventHotKey(kind.keyCode, kind.modifiers, hkID, GetApplicationEventTarget(), 0, &ref) == noErr,
               let ref {
                hotkeyRefs.append(ref)
            }
        }
    }

    func unregisterAll() {
        for ref in hotkeyRefs { UnregisterEventHotKey(ref) }
        hotkeyRefs.removeAll()
        if let handler = eventHandlerRef {
            RemoveEventHandler(handler)
            eventHandlerRef = nil
        }
    }

    func dispose() {
        unregisterAll()
        onHotkeyPressed = nil
    }
}
