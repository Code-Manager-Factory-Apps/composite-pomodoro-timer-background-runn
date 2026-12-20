import Foundation
import UserNotifications

/// Handles `UNUserNotificationCenter` categories, foreground presentation,
/// and background interactive notification actions (`PAUSE_RESUME`, `SKIP_PHASE`, `STOP_RESET`).
public final class TimerNotificationDelegate: NSObject, UNUserNotificationCenterDelegate {
    public static let shared = TimerNotificationDelegate()

    public static let categoryIdentifier = "COM_CODEMANAGERFACTORY_TIMER_CATEGORY"
    public static let actionPauseResume = "PAUSE_RESUME"
    public static let actionSkipPhase = "SKIP_PHASE"
    public static let actionStopReset = "STOP_RESET"
    public static let requestIdPrefix = "cpt-timer-"
    public static let maxPendingNotifications = 60

    private let store: TimerUserDefaultsStore
    private let center: UNUserNotificationCenter

    public init(
        store: TimerUserDefaultsStore = .shared,
        center: UNUserNotificationCenter = .current()
    ) {
        self.store = store
        self.center = center
        super.init()
    }

    /// Registers interactive notification actions for timer alerts.
    public func registerCategories() {
        let pauseResume = UNNotificationAction(
            identifier: Self.actionPauseResume,
            title: "Pause / Resume",
            options: []
        )
        let skipPhase = UNNotificationAction(
            identifier: Self.actionSkipPhase,
            title: "Skip Phase",
            options: []
        )
        let stopReset = UNNotificationAction(
            identifier: Self.actionStopReset,
            title: "Stop & Reset",
            options: [.destructive]
        )

        let category = UNNotificationCategory(
            identifier: Self.categoryIdentifier,
            actions: [pauseResume, skipPhase, stopReset],
            intentIdentifiers: [],
            options: [.customDismissAction]
        )

        center.setNotificationCategories([category])
    }

    /// Cancels all pending (and optionally delivered) notifications created by this plugin.
    public func cancelAllManagedNotifications(removeDelivered: Bool = false, completion: (() -> Void)? = nil) {
        let storedIds = store.loadScheduledIds()
        center.getPendingNotificationRequests { [weak self] pending in
            guard let self = self else {
                completion?()
                return
            }

            let managedPendingIds = pending
                .map(\.identifier)
                .filter { $0.hasPrefix(Self.requestIdPrefix) }
            let allIds = Array(Set(storedIds + managedPendingIds))

            if !allIds.isEmpty {
                self.center.removePendingNotificationRequests(withIdentifiers: allIds)
            }
            if removeDelivered {
                self.center.getDeliveredNotifications { delivered in
                    let deliveredIds = delivered
                        .map { $0.request.identifier }
                        .filter { $0.hasPrefix(Self.requestIdPrefix) }
                    let toRemove = Array(Set(allIds + deliveredIds))
                    if !toRemove.isEmpty {
                        self.center.removeDeliveredNotifications(withIdentifiers: toRemove)
                    }
                    self.store.saveScheduledIds([])
                    completion?()
                }
            } else {
                self.store.saveScheduledIds([])
                completion?()
            }
        }
    }

    public func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        let hasSound = notification.request.content.sound != nil
        if hasSound {
            completionHandler([.banner, .sound, .list])
        } else {
            completionHandler([.banner, .list])
        }
    }

    public func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let nowMs = TimerUserDefaultsStore.currentWallClockMs()
        let rawId = response.notification.request.identifier
        let eventId = rawId.hasPrefix(Self.requestIdPrefix)
            ? String(rawId.dropFirst(Self.requestIdPrefix.count))
            : rawId

        switch response.actionIdentifier {
        case Self.actionPauseResume:
            let currentState = store.loadState()
            let actionKind = (currentState?.isPaused == true) ? "resume" : "pause"
            let updated = store.applyBackgroundAction(actionKind, timestampMs: nowMs, eventId: eventId)

            if actionKind == "pause" {
                cancelAllManagedNotifications(removeDelivered: false) {
                    completionHandler()
                }
            } else {
                scheduleFallbackPhaseEndIfNeeded(state: updated, nowMs: nowMs) {
                    completionHandler()
                }
            }

        case Self.actionSkipPhase:
            store.applyBackgroundAction("skip", timestampMs: nowMs, eventId: eventId)
            cancelAllManagedNotifications(removeDelivered: false) {
                completionHandler()
            }

        case Self.actionStopReset:
            store.applyBackgroundAction("reset", timestampMs: nowMs, eventId: eventId)
            cancelAllManagedNotifications(removeDelivered: true) {
                completionHandler()
            }

        case UNNotificationDefaultActionIdentifier:
            store.applyBackgroundAction("open", timestampMs: nowMs, eventId: eventId)
            completionHandler()

        default:
            completionHandler()
        }
    }

    /// When a user resumes from a notification action in the background, schedules a
    /// fallback phase-end notification so the alert still fires on time if the app
    /// is not reopened first.
    private func scheduleFallbackPhaseEndIfNeeded(
        state: StoredTimerState?,
        nowMs: Int64,
        completion: @escaping () -> Void
    ) {
        guard
            let state = state,
            state.isRunning,
            !state.isPaused,
            store.isNotificationsEnabled(),
            let phaseEndsAtMs = state.phaseEndsAtMs,
            phaseEndsAtMs > nowMs
        else {
            completion()
            return
        }

        cancelAllManagedNotifications(removeDelivered: false) { [weak self] in
            guard let self = self else {
                completion()
                return
            }

            let delaySec = max(1.0, TimeInterval(phaseEndsAtMs - nowMs) / 1000.0)
            let content = UNMutableNotificationContent()
            content.title = "\(state.phaseLabel) Complete"
            content.body = "Your \(state.phaseLabel.lowercased()) phase has finished."
            content.categoryIdentifier = Self.categoryIdentifier
            content.interruptionLevel = .timeSensitive
            if self.store.isSoundEnabled() {
                content.sound = .default
            }
            content.userInfo = [
                "eventId": "resumed-phase-end-\(state.revision)",
                "kind": "phaseComplete",
                "phase": state.phase,
                "cycleIndex": Int(state.cycleIndex),
                "revision": Int(state.revision)
            ]

            let requestId = "\(Self.requestIdPrefix)resumed-\(state.revision)"
            let trigger = UNTimeIntervalNotificationTrigger(timeInterval: delaySec, repeats: false)
            let request = UNNotificationRequest(identifier: requestId, content: content, trigger: trigger)

            self.center.add(request) { error in
                if error == nil {
                    self.store.saveScheduledIds([requestId])
                }
                completion()
            }
        }
    }
}
