import Foundation

/// Mirrors `TimerNotificationState` from `src/models.rs`.
public struct StoredTimerState: Codable, Equatable {
    public var isRunning: Bool
    public var isPaused: Bool
    public var phase: String
    public var phaseLabel: String
    public var phaseEndsAtMs: Int64?
    public var pausedRemainingMs: Int64?
    public var eyeBreakActive: Bool
    public var eyeBreakEndsAtMs: Int64?
    public var cycleIndex: UInt32
    public var totalCycles: UInt32
    public var revision: UInt64

    public init(
        isRunning: Bool,
        isPaused: Bool,
        phase: String,
        phaseLabel: String,
        phaseEndsAtMs: Int64?,
        pausedRemainingMs: Int64?,
        eyeBreakActive: Bool,
        eyeBreakEndsAtMs: Int64?,
        cycleIndex: UInt32,
        totalCycles: UInt32,
        revision: UInt64
    ) {
        self.isRunning = isRunning
        self.isPaused = isPaused
        self.phase = phase
        self.phaseLabel = phaseLabel
        self.phaseEndsAtMs = phaseEndsAtMs
        self.pausedRemainingMs = pausedRemainingMs
        self.eyeBreakActive = eyeBreakActive
        self.eyeBreakEndsAtMs = eyeBreakEndsAtMs
        self.cycleIndex = cycleIndex
        self.totalCycles = totalCycles
        self.revision = revision
    }
}

/// Mirrors `PendingNotificationAction` from `src/models.rs`.
public struct StoredPendingAction: Codable, Equatable {
    public let action: String
    public let timestampMs: Int64
    public let eventId: String?

    public init(action: String, timestampMs: Int64, eventId: String?) {
        self.action = action
        self.timestampMs = timestampMs
        self.eventId = eventId
    }
}

/// Thread-safe `UserDefaults` persistence for background timer state,
/// scheduled notification identifiers, and queued notification actions.
public final class TimerUserDefaultsStore {
    public static let shared = TimerUserDefaultsStore()

    private enum Keys {
        static let prefix = "com.codemanagerfactory.compositepomodorotimer.bg."
        static let state = prefix + "state"
        static let pendingActions = prefix + "pendingActions"
        static let scheduledIds = prefix + "scheduledIds"
        static let soundEnabled = prefix + "soundEnabled"
        static let notificationsEnabled = prefix + "notificationsEnabled"
    }

    private static let maxQueuedActions = 100

    private let lock = NSLock()
    private let defaults: UserDefaults
    private let encoder = JSONEncoder()
    private let decoder = JSONDecoder()

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    public static func currentWallClockMs() -> Int64 {
        Int64(Date().timeIntervalSince1970 * 1000.0)
    }

    public func saveState(_ state: StoredTimerState, soundEnabled: Bool, notificationsEnabled: Bool) {
        lock.lock()
        defer { lock.unlock() }

        if let data = try? encoder.encode(state) {
            defaults.set(data, forKey: Keys.state)
        }
        defaults.set(soundEnabled, forKey: Keys.soundEnabled)
        defaults.set(notificationsEnabled, forKey: Keys.notificationsEnabled)
    }

    public func loadState() -> StoredTimerState? {
        lock.lock()
        defer { lock.unlock() }

        return loadStateLocked()
    }

    public func isSoundEnabled() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if defaults.object(forKey: Keys.soundEnabled) == nil {
            return true
        }
        return defaults.bool(forKey: Keys.soundEnabled)
    }

    public func isNotificationsEnabled() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if defaults.object(forKey: Keys.notificationsEnabled) == nil {
            return true
        }
        return defaults.bool(forKey: Keys.notificationsEnabled)
    }

    public func markStoppedAndClearState() {
        lock.lock()
        defer { lock.unlock() }

        if var current = loadStateLocked() {
            current.isRunning = false
            current.isPaused = false
            current.phaseEndsAtMs = nil
            current.pausedRemainingMs = nil
            current.eyeBreakActive = false
            current.eyeBreakEndsAtMs = nil
            current.revision &+= 1
            if let data = try? encoder.encode(current) {
                defaults.set(data, forKey: Keys.state)
            }
        }
        defaults.removeObject(forKey: Keys.scheduledIds)
    }

    /// Immediately mutates the persisted timer state for a background notification
    /// action (`pause`, `resume`, `skip`, `reset`, `open`) and enqueues it for
    /// the frontend to consume on next activation.
    @discardableResult
    public func applyBackgroundAction(
        _ actionKind: String,
        timestampMs: Int64 = TimerUserDefaultsStore.currentWallClockMs(),
        eventId: String? = nil
    ) -> StoredTimerState? {
        lock.lock()
        defer { lock.unlock() }

        var state = loadStateLocked()
        if var s = state {
            switch actionKind {
            case "pause":
                if s.isRunning && !s.isPaused {
                    let remaining = max(0, (s.phaseEndsAtMs ?? timestampMs) - timestampMs)
                    s.isPaused = true
                    s.pausedRemainingMs = remaining
                    s.phaseEndsAtMs = nil
                    s.revision &+= 1
                }
            case "resume":
                if s.isRunning && s.isPaused {
                    let remaining = max(0, s.pausedRemainingMs ?? 0)
                    s.isPaused = false
                    s.phaseEndsAtMs = timestampMs + remaining
                    s.pausedRemainingMs = nil
                    s.revision &+= 1
                }
            case "skip":
                s.revision &+= 1
            case "reset":
                s.isRunning = false
                s.isPaused = false
                s.phaseEndsAtMs = nil
                s.pausedRemainingMs = nil
                s.eyeBreakActive = false
                s.eyeBreakEndsAtMs = nil
                s.revision &+= 1
            default:
                break
            }
            if let data = try? encoder.encode(s) {
                defaults.set(data, forKey: Keys.state)
            }
            state = s
        }

        var queue = loadPendingActionsLocked()
        queue.append(StoredPendingAction(action: actionKind, timestampMs: timestampMs, eventId: eventId))
        if queue.count > Self.maxQueuedActions {
            queue.removeFirst(queue.count - Self.maxQueuedActions)
        }
        if let data = try? encoder.encode(queue) {
            defaults.set(data, forKey: Keys.pendingActions)
        }

        return state
    }

    public func consumePendingActions() -> [StoredPendingAction] {
        lock.lock()
        defer { lock.unlock() }

        let actions = loadPendingActionsLocked()
        defaults.removeObject(forKey: Keys.pendingActions)
        return actions
    }

    public func saveScheduledIds(_ ids: [String]) {
        lock.lock()
        defer { lock.unlock() }
        defaults.set(ids, forKey: Keys.scheduledIds)
    }

    public func loadScheduledIds() -> [String] {
        lock.lock()
        defer { lock.unlock() }
        return defaults.stringArray(forKey: Keys.scheduledIds) ?? []
    }

    private func loadStateLocked() -> StoredTimerState? {
        guard let data = defaults.data(forKey: Keys.state) else {
            return nil
        }
        return try? decoder.decode(StoredTimerState.self, from: data)
    }

    private func loadPendingActionsLocked() -> [StoredPendingAction] {
        guard let data = defaults.data(forKey: Keys.pendingActions) else {
            return []
        }
        return (try? decoder.decode([StoredPendingAction].self, from: data)) ?? []
    }
}
