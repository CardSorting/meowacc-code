// [LAYER: UI]
import AppKit
import Foundation

/// Unified, resource-aware motion scheduler for the entire Meow Nocturne chess environment.
/// Replaces independent competing timers across BoardCanvas and CompanionStage with a single
/// coalesced clock that automatically drops to 0 timers (0% idle CPU) when no subscriber is active.
final class MeowChessMotionScheduler {
    static let shared = MeowChessMotionScheduler()

    enum Cadence: Int, Comparable {
        case ambient24Hz = 24
        case interactive60Hz = 60

        static func < (lhs: Cadence, rhs: Cadence) -> Bool { lhs.rawValue < rhs.rawValue }
    }

    private struct Subscription {
        let cadence: Cadence
        let handler: (TimeInterval) -> Void
        var lastDispatchedAt: TimeInterval
    }

    private var subscriptions = [UUID: Subscription]()
    private var timer: Timer?
    private(set) var activeIntervalHz: Int = 0

    var activeSubscriberCount: Int { subscriptions.count }
    var isRunning: Bool { timer != nil }

    init() {}

    deinit { dispose() }

    func dispose() {
        timer?.invalidate()
        timer = nil
        subscriptions.removeAll()
        activeIntervalHz = 0
    }

    @discardableResult
    func subscribe(cadence: Cadence, handler: @escaping (TimeInterval) -> Void) -> UUID {
        let id = UUID()
        subscriptions[id] = Subscription(cadence: cadence, handler: handler, lastDispatchedAt: 0)
        reconcileTimer()
        return id
    }

    func unsubscribe(_ id: UUID?) {
        guard let id else { return }
        guard subscriptions.removeValue(forKey: id) != nil else { return }
        reconcileTimer()
    }

    private func reconcileTimer() {
        guard let highest = subscriptions.values.map(\.cadence).max() else {
            timer?.invalidate()
            timer = nil
            activeIntervalHz = 0
            return
        }
        let targetHz = highest.rawValue
        guard timer == nil || activeIntervalHz != targetHz else { return }
        timer?.invalidate()
        activeIntervalHz = targetHz
        let interval = 1.0 / Double(targetHz)
        let newTimer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            self?.tick()
        }
        RunLoop.main.add(newTimer, forMode: .common)
        timer = newTimer
    }

    private func tick() {
        let now = Date().timeIntervalSinceReferenceDate
        let keys = Array(subscriptions.keys)
        for key in keys {
            guard var sub = subscriptions[key] else { continue }
            let minPeriod = (1.0 / Double(sub.cadence.rawValue)) * 0.85
            if now - sub.lastDispatchedAt >= minPeriod {
                sub.lastDispatchedAt = now
                subscriptions[key] = sub
                sub.handler(now)
            }
        }
        if subscriptions.isEmpty {
            reconcileTimer()
        }
    }
}
