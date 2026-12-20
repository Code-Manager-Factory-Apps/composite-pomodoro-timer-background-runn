# Composite Pomodoro Timer — Work / Study / 20-20-20

This Tauri app stores timer state locally. Running timers use persisted wall
clock timestamps so the app can recover the correct phase and remaining time
after backgrounding, closing, process termination, or a device restart. Paused
timers preserve their exact remaining milliseconds.

## Background behavior

Background alerts depend on the operating system and notification settings.
Android needs its native service/alarm integration; iOS uses scheduled local
notifications; desktop scheduling runs in the app process. See
[BACKGROUND_BEHAVIOR.md](docs/BACKGROUND_BEHAVIOR.md) for platform behavior,
notification actions, and verification limits.

**Android Force Stop:** Swiping away from Recents and using **Settings → App
Info → Force stop** are different actions. Android blocks a Force-Stopped app's
services, alarms, and boot receiver until the user manually launches the app.
The user will not get timer or 20-20-20 alerts while it remains Force-Stopped.
On the next launch, the app calculates the accurate current timer state from
saved wall-clock timestamps; alerts missed during Force Stop cannot be replayed.

## Local checks

```sh
npm run lint
npm run build
node --experimental-strip-types src/core/timerEngine.test.ts
node --experimental-strip-types src/core/backgroundScenarios.test.ts
node --experimental-strip-types src/storage/storage.test.ts
(cd src-tauri && cargo check && cargo test)
```

The deterministic scenarios cover swipe-away and screen-lock elapsed time,
pause/close/reopen, restart recovery, 20-20-20 scheduling, and reset schedule
invalidation. Physical Android/iOS builds are needed to verify OS alarm and
notification delivery. This checkout does not include Android native plugin
source, so Android delivery and notification action behavior are not verified
by the local checks above.
