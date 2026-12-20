# Background timer behavior

Timer timestamps are stored as wall-clock epoch milliseconds. When the app is
opened or restored, reconciliation advances all elapsed phases and reports the
actual remaining time. It does not depend on a WebView interval surviving
suspension. Paused time is frozen and remains unchanged while the app is closed.

The TypeScript and Rust timer engines cover catch-up across phase boundaries,
pause/reopen preservation, reboot recovery, and 20-20-20 event planning. The
native adapters schedule those events using platform facilities. Native alerts
still require notification permission and enabled sound/notification settings.

## Platform behavior

| Platform | While backgrounded or locked | After app is closed/swiped away | After restart or process termination |
| --- | --- | --- | --- |
| Android | A native foreground service and alarms are needed to deliver alerts while the UI is absent. Exact-alarm permission and battery policies can affect delivery. | Android normally permits scheduled alarms after a Recents swipe-away. | A system Force Stop blocks app work, alarms, and boot broadcasts until the user launches the app. At launch, persisted wall-clock state must be reconciled; missed alerts cannot be delivered retroactively. **This lane has no Android plugin source, so Android delivery is not build-verified here.** |
| iOS | Pre-scheduled local notifications can alert without keeping the app process resident. The current native bridge caps its notification horizon below iOS's pending-request limit. | App Switcher swipe-away does not cancel already scheduled local notifications. Notification authorization and device notification settings control presentation and sound. | Local notifications are managed by iOS across device restart. On next launch the app reconciles its persisted timer state. If notifications are disabled, the timer state can still recover but alerts do not appear. |
| macOS, Windows, Linux | The desktop scheduler uses Tokio wall-clock tasks independently of WebView throttling. | The planned desktop behavior is to keep an active timer in the system tray when its window is closed. | Shutting down or terminating the process ends in-memory scheduler tasks. On the next launch, persisted wall-clock state reconciles elapsed time; an alert that was due while the process was down cannot be emitted at its original time. |

### Android Force Stop clarification

Swiping the app away from Recents is distinct from selecting **Settings → App
Info → Force stop**. Android places a Force-Stopped package in a stopped state:
its service and alarms do not run, and it does not receive boot recovery until
the user manually opens it again. During that period the user receives no timer
or 20-20-20 alerts. On the next manual launch, the saved wall-clock timestamp
lets the timer show the correct current phase, remaining time, or completed
state. Any alert whose trigger passed during Force Stop was missed; it cannot
be delivered retroactively. This is an operating-system restriction, not a
timer-state loss.

## Notification Stop & Reset synchronization

The iOS notification category includes **Stop & Reset**. Its native handler
immediately writes an idle, reset timer state, clears managed pending and
delivered notifications, and queues the action for the app to consume on
activation. Resetting from the app produces the equivalent idle state and
refreshes/cancels its schedule. The deterministic scenario test checks that
either reset state has no future timer events. Desktop schedule synchronization
cancels pending tasks on reset. Android notification-action delivery cannot be
verified in this checkout because its native plugin source is absent.

The state engines and scheduler adapters can be exercised locally. These tests
do not emulate physical-device OS delivery, notification permission prompts,
OEM battery restrictions, or reboot broadcasts. Android and iOS device builds
are needed to verify those OS integrations end to end.
