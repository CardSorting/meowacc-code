// [LAYER: INFRASTRUCTURE]
import CoreGraphics
import Foundation

/// Input delivery discipline salvaged & upgraded from `distilled-cua`:
/// `backgroundPreferred` attempts AX/PID delivery before foreground fallback;
/// `backgroundStrict` refuses desktop-targeted/focus-stealing delivery with structured escalation;
/// `foreground` directly uses global `.cghidEventTap`.
enum CuaDeliveryMode: String, CaseIterable {
    case backgroundPreferred = "background_preferred"
    case backgroundStrict = "background_strict"
    case foreground = "foreground"

    var label: String {
        switch self {
        case .backgroundPreferred: return "Background-First"
        case .backgroundStrict: return "Strict Background"
        case .foreground: return "Foreground"
        }
    }

    static func parse(_ raw: String?, fallback: CuaDeliveryMode = .backgroundPreferred) -> CuaDeliveryMode {
        let norm = (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .replacingOccurrences(of: "-", with: "_")
        switch norm {
        case "background_strict", "strict_background": return .backgroundStrict
        case "foreground", "fg": return .foreground
        case "background", "background_preferred", "bg": return .backgroundPreferred
        default: return fallback
        }
    }
}

enum CuaDeliveryRoute: String {
    case accessibility = "accessibility"
    case syntheticEvents = "synthetic_events"
    case globalInput = "global_input"
    case systemApi = "system_api"
}

enum CuaTokenResolution {
    case resolved(snapshot: CuaSnapshotRecord, element: ObservedUIElement)
    case stale(currentSnapshots: [String])
    case invalidFormat
    case unknownSnapshot
    case elementNotFound
}

struct CuaSnapshotRecord {
    let snapshotId: String
    let pid: pid_t
    let windowId: String
    let uiTreeRevision: UInt64
    let elements: [ObservedUIElement]
    let elementTokens: [String]
}

struct CuaObservationStamp {
    let snapshotId: String
    let uiTreeRevision: UInt64
    let elementTokens: [String]
    let changedIndices: [Int]
    let removedTokens: [String]
    let incremental: Bool
}

/// Native macOS Snapshot Token (`s<8hex>:<idx>`), Monotonic UI Tree Revision Ledger,
/// and Incremental AX Diff store preventing stale-target misclicks across rapid UI changes.
final class CuaSnapshotLedger {
    static let lruCapPerWindow = 8
    static let retiredMemoryCap = 256

    private let lock = NSLock()
    private var nextSnapshotSeq: UInt32 = 0
    private var nextRevision: UInt64 = 0
    private var lanes: [String: [CuaSnapshotRecord]] = [:]
    private var retiredOrder: [String] = []
    private var retiredSet: Set<String> = []
    private var revisions: [String: (digest: UInt64, rev: UInt64)] = [:]
    private var lastElements: [String: [(token: String, element: ObservedUIElement)]] = [:]

    private static func computeDigest(_ elements: [ObservedUIElement]) -> UInt64 {
        var h: UInt64 = 14695981039346656037
        let mix: (String) -> Void = { s in
            for b in s.utf8 {
                h ^= UInt64(b)
                h &*= 1099511628211
            }
            h ^= 0xFF
            h &*= 1099511628211
        }
        @inline(__always)
        func mixInt(_ v: Int) {
            var x = UInt64(bitPattern: Int64(v))
            for _ in 0..<8 {
                h ^= x & 0xFF
                h &*= 1099511628211
                x >>= 8
            }
        }
        for el in elements {
            mix(el.id)
            mix(el.role)
            mix(el.label)
            mix(el.isSecureField ? "[SEC]" : el.value)
            mixInt(Int(el.bounds.origin.x.rounded()))
            mixInt(Int(el.bounds.origin.y.rounded()))
            mixInt(Int(el.bounds.width.rounded()))
            mixInt(Int(el.bounds.height.rounded()))
            h ^= UInt64((el.enabled ? 2 : 0) | (el.focused ? 1 : 0))
            h &*= 1099511628211
        }
        return h
    }

    func record(scene: ObservedDesktopScene, sinceLatest: Bool = false) -> CuaObservationStamp {
        lock.lock()
        defer { lock.unlock() }

        nextSnapshotSeq &+= 1
        if nextSnapshotSeq == 0 { nextSnapshotSeq = 1 }
        let snapId = String(format: "s%08x", nextSnapshotSeq)
        let tokens = scene.elements.indices.map { "\(snapId):\($0)" }

        let key = "\(scene.pid):\(scene.windowId)"
        let digest = Self.computeDigest(scene.elements)
        let rev: UInt64
        if let prev = revisions[key], prev.digest == digest {
            rev = prev.rev
        } else {
            nextRevision += 1
            rev = nextRevision
            if revisions.count >= 64, let firstKey = revisions.keys.first {
                revisions.removeValue(forKey: firstKey)
            }
            revisions[key] = (digest, rev)
        }

        let record = CuaSnapshotRecord(
            snapshotId: snapId,
            pid: scene.pid,
            windowId: scene.windowId,
            uiTreeRevision: rev,
            elements: scene.elements,
            elementTokens: tokens
        )

        var lane = lanes[key] ?? []
        if lane.count >= Self.lruCapPerWindow {
            let evicted = lane.removeFirst()
            if retiredOrder.count >= Self.retiredMemoryCap {
                let oldest = retiredOrder.removeFirst()
                retiredSet.remove(oldest)
            }
            retiredSet.insert(evicted.snapshotId)
            retiredOrder.append(evicted.snapshotId)
        }
        lane.append(record)
        lanes[key] = lane

        var changedIndices = Array(scene.elements.indices)
        var removedTokens = [String]()
        var incremental = false
        if sinceLatest, let prev = lastElements[key] {
            incremental = true
            // O(N) hash-indexed incremental diff (eliminates O(N^2) `prev.contains` scan!)
            var curKeys = Set<String>(minimumCapacity: scene.elements.count)
            for el in scene.elements { curKeys.insert("\(el.id)|\(el.role)") }
            var prevByKey = [String: ObservedUIElement](minimumCapacity: prev.count)
            for item in prev {
                let k = "\(item.element.id)|\(item.element.role)"
                if !curKeys.contains(k) { removedTokens.append(item.token) }
                if prevByKey[k] == nil { prevByKey[k] = item.element }
            }
            changedIndices = scene.elements.indices.filter { idx in
                let cur = scene.elements[idx]
                return prevByKey["\(cur.id)|\(cur.role)"] != cur
            }
        }
        lastElements[key] = zip(tokens, scene.elements).map { ($0, $1) }

        return CuaObservationStamp(
            snapshotId: snapId,
            uiTreeRevision: rev,
            elementTokens: tokens,
            changedIndices: changedIndices,
            removedTokens: removedTokens,
            incremental: incremental
        )
    }

    func resolveToken(_ token: String) -> CuaTokenResolution {
        lock.lock()
        defer { lock.unlock() }

        let parts = token.split(separator: ":", maxSplits: 1)
        guard parts.count == 2 else { return .invalidFormat }
        let snapId = String(parts[0])
        guard snapId.hasPrefix("s"), snapId.count == 9, let idx = Int(parts[1]), idx >= 0 else {
            return .invalidFormat
        }
        for lane in lanes.values {
            if let snap = lane.first(where: { $0.snapshotId == snapId }) {
                guard idx < snap.elements.count else { return .elementNotFound }
                return .resolved(snapshot: snap, element: snap.elements[idx])
            }
        }
        if retiredSet.contains(snapId) {
            let current = lanes.values.compactMap { $0.last?.snapshotId }
            return .stale(currentSnapshots: current)
        }
        return .unknownSnapshot
    }

    func checkRevision(pid: pid_t, windowId: String, expected: UInt64) -> String? {
        lock.lock()
        defer { lock.unlock() }
        let key = "\(pid):\(windowId)"
        guard let cur = revisions[key] else { return "unknown_window" }
        return cur.rev == expected ? nil : "changed"
    }

    func currentRevision(pid: pid_t, windowId: String) -> UInt64? {
        lock.lock()
        defer { lock.unlock() }
        return revisions["\(pid):\(windowId)"]?.rev
    }

    /// Evaluates declarative `verify_state` predicates against an observed macOS scene.
    static func matchesPredicates(_ predicates: [[String: Any]], scene: ObservedDesktopScene) -> Bool {
        for pred in predicates {
            if let win = pred["window"] as? [String: Any],
               let expectedTitle = win["title_contains"] as? String,
               !scene.windowTitle.localizedCaseInsensitiveContains(expectedTitle) {
                return false
            }
            if let elPred = pred["element"] as? [String: Any] {
                let selector = elPred["selector"] as? [String: Any] ?? [:]
                let role = selector["role"] as? String
                let title = (selector["title"] as? String) ?? (selector["label"] as? String)
                let id = selector["id"] as? String
                let valEq = elPred["value_equals"] as? String
                let valContains = elPred["value_contains"] as? String
                let focused = elPred["focused"] as? Bool
                let enabled = elPred["enabled"] as? Bool

                let matched = scene.elements.contains { el in
                    if let role, el.role.caseInsensitiveCompare(role) != .orderedSame { return false }
                    if let title, el.label.caseInsensitiveCompare(title) != .orderedSame { return false }
                    if let id, el.id.caseInsensitiveCompare(id) != .orderedSame { return false }
                    if let valEq, el.value != valEq { return false }
                    if let valContains, !el.value.contains(valContains) { return false }
                    if let focused, el.focused != focused { return false }
                    if let enabled, el.enabled != enabled { return false }
                    return true
                }
                if !matched { return false }
            }
        }
        return true
    }
}

/// Non-waiting per-PID input admission lock (salvaged from `distilled-cua/driver/state.rs::InputAdmission`)
/// preventing two concurrent desktop actions from interleaving into the same application PID.
final class CuaInputAdmission {
    private let lock = NSLock()
    private var busyPids: Set<pid_t> = []

    func tryAcquire(pid: pid_t) -> Bool {
        guard pid > 0 else { return true }
        lock.lock()
        defer { lock.unlock() }
        if busyPids.contains(pid) { return false }
        busyPids.insert(pid)
        return true
    }

    func release(pid: pid_t) {
        guard pid > 0 else { return }
        lock.lock()
        busyPids.remove(pid)
        lock.unlock()
    }
}

/// Defense-in-depth Swift mirror of Rust `HS-27` (`check_overlay_self_click_guard`), inspecting
/// top-level coordinates, `from`/`to`, `path[]`, `actions[]` batch sub-steps, and array/chord confirmation keys.
enum CuaOverlaySelfGuard {
    private static let pointerActions: Set<String> = [
        "click", "left_click", "double_click", "triple_click", "right_click",
        "middle_click", "mouse_down", "mouse_up", "drag", "mouse_drag",
        "move", "mouse_move", "hover", "scroll"
    ]
    private static let keyActions: Set<String> = [
        "key", "hotkey", "key_press", "keypress", "type", "type_text", "set_value", "fill"
    ]

    static func validate(
        action: String,
        params: [String: Any],
        overlayBounds: CGRect?,
        approvalModalOpen: Bool
    ) -> String? {
        if let err = validateSingle(action: action, params: params, overlayBounds: overlayBounds, approvalModalOpen: approvalModalOpen) {
            return err
        }
        if let steps = params["actions"] as? [[String: Any]] {
            for step in steps {
                let sub = ((step["type"] as? String) ?? (step["action"] as? String) ?? "").lowercased()
                if !sub.isEmpty, let err = validateSingle(action: sub, params: step, overlayBounds: overlayBounds, approvalModalOpen: approvalModalOpen) {
                    return err
                }
            }
        }
        return nil
    }

    private static func validateSingle(
        action: String,
        params: [String: Any],
        overlayBounds: CGRect?,
        approvalModalOpen: Bool
    ) -> String? {
        let act = action.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if let bounds = overlayBounds, bounds.width > 0, bounds.height > 0, pointerActions.contains(act) {
            let checkPt: (Double, Double, String) -> String? = { x, y, lbl in
                if x.isFinite && y.isFinite && bounds.contains(CGPoint(x: x, y: y)) {
                    return "OVERLAY_SELF_CLICK_BLOCKED: \(lbl) (\(Int(x)), \(Int(y))) falls inside HEAV3NS-OVER overlay bounds."
                }
                return nil
            }
            if let x = (params["x"] as? NSNumber)?.doubleValue, let y = (params["y"] as? NSNumber)?.doubleValue,
               let err = checkPt(x, y, "target") { return err }
            for key in ["from", "to"] {
                if let arr = params[key] as? [NSNumber], arr.count >= 2,
                   let err = checkPt(arr[0].doubleValue, arr[1].doubleValue, key) { return err }
            }
            if let path = params["path"] as? [[String: Any]] {
                for (i, wp) in path.enumerated() {
                    if let x = (wp["x"] as? NSNumber)?.doubleValue, let y = (wp["y"] as? NSNumber)?.doubleValue,
                       let err = checkPt(x, y, "path[\(i)]") { return err }
                }
            }
        }
        if approvalModalOpen && keyActions.contains(act) {
            var candidates = [String]()
            for k in ["key", "text", "keys", "value"] {
                if let s = params[k] as? String { candidates.append(s) }
                else if let arr = params[k] as? [String] { candidates.append(contentsOf: arr) }
            }
            for raw in candidates {
                let low = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                if ["return", "enter", "space", "kp_enter"].contains(low)
                    || low.hasSuffix("+return") || low.hasSuffix("+enter") || low.hasSuffix("+space")
                    || raw.contains("\n") || raw.contains("\r") || raw == " " {
                    return "APPROVAL_MODAL_SYNTHETIC_CONFIRM_BLOCKED: synthetic Return/Enter/Space keystrokes are forbidden while an approval modal is open."
                }
            }
        }
        return nil
    }
}
