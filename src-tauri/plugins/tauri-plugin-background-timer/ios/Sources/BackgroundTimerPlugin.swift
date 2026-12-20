import Foundation
import SwiftRs
import Tauri
import UIKit
import UserNotifications

private struct ScheduledTimerEventArgs: Decodable {
    let id: String
    let kind: String
    let triggerAtMs: Int64
    let title: String
    let body: String
    let sound: Bool
    let phase: String
    let cycleIndex: UInt32
}

private struct SyncScheduleArgs: Decodable {
    let events: [ScheduledTimerEventArgs]
    let state: StoredTimerState
    let soundEnabled: Bool
    let notificationsEnabled: Bool
}

private struct SyncScheduleResult: Encodable {
    let scheduledCount: Int
    let revision: UInt64
    let platform: String
}

private struct ConsumePendingActionsResult: Encodable {
    let actions: [StoredPendingAction]
}

private struct BackgroundCapabilitiesResult: Encodable {
    let platform: String
    let supportsExactAlarms: Bool
    let exactAlarmGranted: Bool
    let notificationsGranted: Bool
    let batteryOptimizationExempt: Bool?
    let supportsForegroundService: Bool
    let supportsSystemTray: Bool
    let forceStopCancelsAlarms: Bool
    let maxScheduledEvents: Int
    let statusNote: String
}

private struct PermissionRequestResultPayload: Encodable {
    let notificationsGranted: Bool
    let exactAlarmGranted: Bool
    let capabilities: BackgroundCapabilitiesResult
}

@objc(BackgroundTimerPlugin)
public class BackgroundTimerPlugin: Plugin {
    private let store = TimerUserDefaultsStore.shared
    private let delegate = TimerNotificationDelegate.shared
    private let center = UNUserNotificationCenter.current()

    override public func load() {
        super.load()
        center.delegate = delegate
        delegate.registerCategories()
    }

    @objc public func syncSchedule(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(SyncScheduleArgs.self)
            store.saveState(
                args.state,
                soundEnabled: args.soundEnabled,
                notificationsEnabled: args.notificationsEnabled
            )

            delegate.cancelAllManagedNotifications(removeDelivered: false) { [weak self] in
                guard let self = self else {
                    invoke.resolve(SyncScheduleResult(
                        scheduledCount: 0,
                        revision: args.state.revision,
                        platform: "ios"
                    ))
                    return
                }

                guard args.state.isRunning, !args.state.isPaused, args.notificationsEnabled else {
                    invoke.resolve(SyncScheduleResult(
                        scheduledCount: 0,
                        revision: args.state.revision,
                        platform: "ios"
                    ))
                    return
                }

                let nowMs = TimerUserDefaultsStore.currentWallClockMs()
                let upcoming = args.events
                    .filter { $0.triggerAtMs > nowMs }
                    .sorted { $0.triggerAtMs < $1.triggerAtMs }
                    .prefix(TimerNotificationDelegate.maxPendingNotifications)

                if upcoming.isEmpty {
                    invoke.resolve(SyncScheduleResult(
                        scheduledCount: 0,
                        revision: args.state.revision,
                        platform: "ios"
                    ))
                    return
                }

                let group = DispatchGroup()
                let idsLock = NSLock()
                var scheduledIds: [String] = []

                for event in upcoming {
                    let delaySec = max(1.0, TimeInterval(event.triggerAtMs - nowMs) / 1000.0)
                    let content = UNMutableNotificationContent()
                    content.title = event.title
                    content.body = event.body
                    content.categoryIdentifier = TimerNotificationDelegate.categoryIdentifier
                    content.interruptionLevel = .timeSensitive
                    if args.soundEnabled && event.sound {
                        content.sound = .default
                    }
                    content.userInfo = [
                        "eventId": event.id,
                        "kind": event.kind,
                        "phase": event.phase,
                        "cycleIndex": Int(event.cycleIndex),
                        "revision": Int(args.state.revision)
                    ]

                    let requestId = "\(TimerNotificationDelegate.requestIdPrefix)\(event.id)"
                    let trigger = UNTimeIntervalNotificationTrigger(timeInterval: delaySec, repeats: false)
                    let request = UNNotificationRequest(identifier: requestId, content: content, trigger: trigger)

                    group.enter()
                    self.center.add(request) { error in
                        if error == nil {
                            idsLock.lock()
                            scheduledIds.append(requestId)
                            idsLock.unlock()
                        }
                        group.leave()
                    }
                }

                group.notify(queue: .global(qos: .userInitiated)) {
                    self.store.saveScheduledIds(scheduledIds)
                    invoke.resolve(SyncScheduleResult(
                        scheduledCount: scheduledIds.count,
                        revision: args.state.revision,
                        platform: "ios"
                    ))
                }
            }
        } catch {
            invoke.reject("Invalid syncSchedule payload: \(error.localizedDescription)")
        }
    }

    @objc public func cancelSchedule(_ invoke: Invoke) {
        store.markStoppedAndClearState()
        delegate.cancelAllManagedNotifications(removeDelivered: true) {
            invoke.resolve()
        }
    }

    @objc public func consumePendingActions(_ invoke: Invoke) {
        let actions = store.consumePendingActions()
        invoke.resolve(ConsumePendingActionsResult(actions: actions))
    }

    @objc public func getCapabilities(_ invoke: Invoke) {
        fetchCapabilities { capabilities in
            invoke.resolve(capabilities)
        }
    }

    @objc public func requestPermissions(_ invoke: Invoke) {
        center.requestAuthorization(options: [.alert, .sound, .badge]) { [weak self] granted, error in
            if let error = error {
                invoke.reject("Failed to request iOS notification permissions: \(error.localizedDescription)")
                return
            }

            guard let self = self else {
                invoke.reject("Plugin instance deallocated")
                return
            }

            self.delegate.registerCategories()
            self.fetchCapabilities { capabilities in
                invoke.resolve(PermissionRequestResultPayload(
                    notificationsGranted: granted || capabilities.notificationsGranted,
                    exactAlarmGranted: false,
                    capabilities: capabilities
                ))
            }
        }
    }

    private func fetchCapabilities(completion: @escaping (BackgroundCapabilitiesResult) -> Void) {
        center.getNotificationSettings { settings in
            let notificationsGranted: Bool
            switch settings.authorizationStatus {
            case .authorized, .provisional, .ephemeral:
                notificationsGranted = true
            default:
                notificationsGranted = false
            }

            let timeSensitiveEnabled = settings.timeSensitiveSetting == .enabled
            let statusNote: String
            if !notificationsGranted {
                statusNote = "iOS notifications are disabled. Enable notifications in iOS Settings so up to 60 upcoming phase and 20-20-20 alerts fire across lock screen, swipe-away, and reboot."
            } else if timeSensitiveEnabled {
                statusNote = "iOS Time-Sensitive notifications are enabled. Up to 60 upcoming phase and 20-20-20 alerts are pre-scheduled and survive backgrounding, lock screen, swipe-away, and reboot."
            } else {
                statusNote = "iOS notifications are enabled (Time-Sensitive is off or unsupported). Up to 60 upcoming phase and 20-20-20 alerts are pre-scheduled and survive backgrounding, lock screen, swipe-away, and reboot."
            }

            completion(BackgroundCapabilitiesResult(
                platform: "ios",
                supportsExactAlarms: false,
                exactAlarmGranted: false,
                notificationsGranted: notificationsGranted,
                batteryOptimizationExempt: nil,
                supportsForegroundService: false,
                supportsSystemTray: false,
                forceStopCancelsAlarms: false,
                maxScheduledEvents: TimerNotificationDelegate.maxPendingNotifications,
                statusNote: statusNote
            ))
        }
    }
}

@_cdecl("init_plugin_background_timer")
func initPlugin() -> Plugin {
    return BackgroundTimerPlugin()
}
