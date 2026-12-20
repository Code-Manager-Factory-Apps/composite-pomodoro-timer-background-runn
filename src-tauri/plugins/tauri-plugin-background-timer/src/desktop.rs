use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use tauri::{AppHandle, Emitter, Runtime, plugin::PluginApi};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::models::{
    BackgroundCapabilities, ConsumePendingActionsResponse, FiredTimerEvent,
    PendingNotificationAction, PermissionRequestResult, SyncScheduleRequest, SyncScheduleResponse,
    TimerNotificationState,
};

/// Callback invoked when a scheduled desktop wall-clock alarm fires.
pub type FiredEventSink = Arc<dyn Fn(FiredTimerEvent) + Send + Sync>;

/// Event name emitted to Tauri listeners when a desktop alarm fires.
pub const EVENT_TIMER_FIRED: &str = "background-timer://event-fired";

struct SchedulerInner {
    generation: u64,
    handles: Vec<JoinHandle<()>>,
    last_state: Option<TimerNotificationState>,
    pending_actions: Vec<PendingNotificationAction>,
}

/// Pure Tokio wall-clock alarm scheduler with zero WebView dependency.
///
/// Uses UTC epoch timestamps (`trigger_at_ms`) and `tokio::time::sleep` so
/// phase transitions and 20-20-20 eye-break alerts fire on time even when
/// the WebView is hidden, minimized, or throttled.
pub struct DesktopAlarmScheduler {
    inner: Arc<Mutex<SchedulerInner>>,
    sink: FiredEventSink,
}

impl DesktopAlarmScheduler {
    /// Creates a new desktop scheduler that delivers fired events to `sink`.
    pub fn new(sink: FiredEventSink) -> Self {
        Self {
            inner: Arc::new(Mutex::new(SchedulerInner {
                generation: 0,
                handles: Vec::new(),
                last_state: None,
                pending_actions: Vec::new(),
            })),
            sink,
        }
    }

    /// Synchronizes scheduled wall-clock alarms with the given request.
    ///
    /// Cancels all previously armed Tokio timers before arming the new set.
    /// When the timer is paused or stopped, all timers remain cancelled.
    pub fn sync_schedule(&self, request: SyncScheduleRequest) -> crate::Result<SyncScheduleResponse> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| crate::Error::LockPoisoned)?;

        abort_all_handles(&mut inner);
        inner.generation = inner.generation.wrapping_add(1);
        let my_generation = inner.generation;
        let revision = request.state.revision;
        inner.last_state = Some(request.state.clone());

        if !request.state.is_running || request.state.is_paused {
            return Ok(SyncScheduleResponse {
                scheduled_count: 0,
                revision,
                platform: desktop_platform_name().to_string(),
            });
        }

        let handle = Handle::try_current().map_err(|_| crate::Error::RuntimeUnavailable)?;
        let now_ms = current_wall_clock_ms();
        let mut scheduled_count = 0usize;

        for event in request.events {
            let delay_ms = (event.trigger_at_ms - now_ms).max(0) as u64;
            let inner_ref = Arc::clone(&self.inner);
            let sink_ref = Arc::clone(&self.sink);

            let join_handle = handle.spawn(async move {
                if delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                }

                {
                    let Ok(guard) = inner_ref.lock() else {
                        return;
                    };
                    if guard.generation != my_generation {
                        return;
                    }
                }

                let fired = FiredTimerEvent {
                    event,
                    fired_at_ms: current_wall_clock_ms(),
                    revision,
                };
                (sink_ref)(fired);
            });

            inner.handles.push(join_handle);
            scheduled_count += 1;
        }

        Ok(SyncScheduleResponse {
            scheduled_count,
            revision,
            platform: desktop_platform_name().to_string(),
        })
    }

    /// Cancels all pending scheduled alarms immediately.
    pub fn cancel_schedule(&self) -> crate::Result<()> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| crate::Error::LockPoisoned)?;

        abort_all_handles(&mut inner);
        inner.generation = inner.generation.wrapping_add(1);
        inner.last_state = None;
        Ok(())
    }

    /// Queues a notification or tray action to be consumed by the frontend.
    pub fn push_pending_action(&self, action: PendingNotificationAction) -> crate::Result<()> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| crate::Error::LockPoisoned)?;
        inner.pending_actions.push(action);
        Ok(())
    }

    /// Drains and returns all pending notification or tray actions.
    pub fn consume_pending_actions(&self) -> crate::Result<ConsumePendingActionsResponse> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| crate::Error::LockPoisoned)?;
        let actions = std::mem::take(&mut inner.pending_actions);
        Ok(ConsumePendingActionsResponse { actions })
    }

    /// Returns the number of currently armed Tokio timer tasks.
    pub fn active_task_count(&self) -> usize {
        self.inner
            .lock()
            .map(|guard| guard.handles.iter().filter(|h| !h.is_finished()).count())
            .unwrap_or(0)
    }

    /// Returns the most recently synced timer notification state, if any.
    pub fn last_state(&self) -> Option<TimerNotificationState> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.last_state.clone())
    }
}

impl Drop for DesktopAlarmScheduler {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            abort_all_handles(&mut inner);
        }
    }
}

fn abort_all_handles(inner: &mut SchedulerInner) {
    for handle in inner.handles.drain(..) {
        handle.abort();
    }
}

/// Returns the current UTC wall-clock time in milliseconds.
pub fn current_wall_clock_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn desktop_platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

fn desktop_capabilities() -> BackgroundCapabilities {
    BackgroundCapabilities {
        platform: desktop_platform_name().to_string(),
        supports_exact_alarms: true,
        exact_alarm_granted: true,
        notifications_granted: true,
        battery_optimization_exempt: None,
        supports_foreground_service: false,
        supports_system_tray: true,
        force_stop_cancels_alarms: false,
        max_scheduled_events: 60,
        status_note: "Desktop Tokio wall-clock scheduler runs independently of WebView throttling; closing the window hides to the system tray while a session is active.".to_string(),
    }
}

/// Tauri desktop plugin handle wrapping `DesktopAlarmScheduler`.
pub struct BackgroundTimer<R: Runtime> {
    _app: AppHandle<R>,
    scheduler: Arc<DesktopAlarmScheduler>,
}

/// Initializes the desktop background timer plugin state.
pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<BackgroundTimer<R>> {
    let app_handle = app.clone();
    let scheduler = Arc::new(DesktopAlarmScheduler::new(Arc::new(move |fired| {
        let _ = app_handle.emit(EVENT_TIMER_FIRED, &fired);
    })));

    Ok(BackgroundTimer {
        _app: app.clone(),
        scheduler,
    })
}

impl<R: Runtime> BackgroundTimer<R> {
    /// Returns a reference to the underlying Tokio wall-clock scheduler.
    pub fn scheduler(&self) -> &Arc<DesktopAlarmScheduler> {
        &self.scheduler
    }

    pub fn sync_schedule(&self, payload: SyncScheduleRequest) -> crate::Result<SyncScheduleResponse> {
        self.scheduler.sync_schedule(payload)
    }

    pub fn cancel_schedule(&self) -> crate::Result<()> {
        self.scheduler.cancel_schedule()
    }

    pub fn consume_pending_actions(&self) -> crate::Result<ConsumePendingActionsResponse> {
        self.scheduler.consume_pending_actions()
    }

    pub fn get_capabilities(&self) -> crate::Result<BackgroundCapabilities> {
        Ok(desktop_capabilities())
    }

    pub fn request_permissions(&self) -> crate::Result<PermissionRequestResult> {
        let capabilities = desktop_capabilities();
        Ok(PermissionRequestResult {
            notifications_granted: capabilities.notifications_granted,
            exact_alarm_granted: capabilities.exact_alarm_granted,
            capabilities,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{NotificationActionKind, ScheduledTimerEvent, TimerEventKind};
    use tokio::sync::mpsc;

    fn sample_state(is_running: bool, is_paused: bool, revision: u64) -> TimerNotificationState {
        TimerNotificationState {
            is_running,
            is_paused,
            phase: "focus".to_string(),
            phase_label: "Focus".to_string(),
            phase_ends_at_ms: Some(current_wall_clock_ms() + 60_000),
            paused_remaining_ms: None,
            eye_break_active: false,
            eye_break_ends_at_ms: None,
            cycle_index: 1,
            total_cycles: 4,
            revision,
        }
    }

    fn sample_event(id: &str, kind: TimerEventKind, offset_ms: i64) -> ScheduledTimerEvent {
        ScheduledTimerEvent {
            id: id.to_string(),
            kind,
            trigger_at_ms: current_wall_clock_ms() + offset_ms,
            title: format!("Event {id}"),
            body: "Timer notification".to_string(),
            sound: true,
            phase: "focus".to_string(),
            cycle_index: 1,
        }
    }

    #[tokio::test]
    async fn fires_phase_and_eye_break_events_on_time_without_webview() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let scheduler = DesktopAlarmScheduler::new(Arc::new(move |fired| {
            let _ = tx.send(fired);
        }));

        let start_ms = current_wall_clock_ms();
        let req = SyncScheduleRequest {
            events: vec![
                sample_event("eye-start-1", TimerEventKind::EyeBreakStart, 45),
                sample_event("phase-focus-1", TimerEventKind::PhaseComplete, 95),
            ],
            state: sample_state(true, false, 1),
            sound_enabled: true,
            notifications_enabled: true,
        };

        let resp = scheduler.sync_schedule(req).expect("sync_schedule succeeds");
        assert_eq!(resp.scheduled_count, 2);
        assert_eq!(resp.revision, 1);

        let first = tokio::time::timeout(Duration::from_millis(500), rx.recv())
            .await
            .expect("first event arrives before timeout")
            .expect("channel open");
        assert_eq!(first.event.id, "eye-start-1");
        assert_eq!(first.event.kind, TimerEventKind::EyeBreakStart);
        assert!(first.fired_at_ms >= start_ms + 35);

        let second = tokio::time::timeout(Duration::from_millis(500), rx.recv())
            .await
            .expect("second event arrives before timeout")
            .expect("channel open");
        assert_eq!(second.event.id, "phase-focus-1");
        assert_eq!(second.event.kind, TimerEventKind::PhaseComplete);
        assert!(second.fired_at_ms >= first.fired_at_ms);
    }

    #[tokio::test]
    async fn cancels_pending_events_cleanly_on_pause() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let scheduler = DesktopAlarmScheduler::new(Arc::new(move |fired| {
            let _ = tx.send(fired);
        }));

        let req = SyncScheduleRequest {
            events: vec![sample_event("phase-1", TimerEventKind::PhaseComplete, 80)],
            state: sample_state(true, false, 1),
            sound_enabled: true,
            notifications_enabled: true,
        };
        let resp = scheduler.sync_schedule(req).expect("arm schedule");
        assert_eq!(resp.scheduled_count, 1);
        assert_eq!(scheduler.active_task_count(), 1);

        // Pause immediately before the 80ms alarm fires.
        let pause_req = SyncScheduleRequest {
            events: vec![],
            state: sample_state(true, true, 2),
            sound_enabled: true,
            notifications_enabled: true,
        };
        let pause_resp = scheduler.sync_schedule(pause_req).expect("pause schedule");
        assert_eq!(pause_resp.scheduled_count, 0);
        assert_eq!(scheduler.active_task_count(), 0);

        let received = tokio::time::timeout(Duration::from_millis(160), rx.recv()).await;
        assert!(received.is_err(), "paused alarm must not fire");
    }

    #[tokio::test]
    async fn cancels_pending_events_cleanly_on_reset() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let scheduler = DesktopAlarmScheduler::new(Arc::new(move |fired| {
            let _ = tx.send(fired);
        }));

        let req = SyncScheduleRequest {
            events: vec![
                sample_event("eye-1", TimerEventKind::EyeBreakStart, 60),
                sample_event("phase-1", TimerEventKind::PhaseComplete, 110),
            ],
            state: sample_state(true, false, 1),
            sound_enabled: true,
            notifications_enabled: true,
        };
        scheduler.sync_schedule(req).expect("arm schedule");
        assert_eq!(scheduler.active_task_count(), 2);

        scheduler.cancel_schedule().expect("cancel schedule");
        assert_eq!(scheduler.active_task_count(), 0);
        assert!(scheduler.last_state().is_none());

        let received = tokio::time::timeout(Duration::from_millis(180), rx.recv()).await;
        assert!(received.is_err(), "reset alarms must not fire");
    }

    #[tokio::test]
    async fn replaces_previous_revision_without_duplicate_firing() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let scheduler = DesktopAlarmScheduler::new(Arc::new(move |fired| {
            let _ = tx.send(fired);
        }));

        scheduler
            .sync_schedule(SyncScheduleRequest {
                events: vec![sample_event("old-event", TimerEventKind::PhaseComplete, 60)],
                state: sample_state(true, false, 1),
                sound_enabled: true,
                notifications_enabled: true,
            })
            .expect("arm v1");

        scheduler
            .sync_schedule(SyncScheduleRequest {
                events: vec![sample_event("new-event", TimerEventKind::SessionComplete, 90)],
                state: sample_state(true, false, 2),
                sound_enabled: true,
                notifications_enabled: true,
            })
            .expect("arm v2");

        let fired = tokio::time::timeout(Duration::from_millis(300), rx.recv())
            .await
            .expect("new event arrives")
            .expect("channel open");
        assert_eq!(fired.event.id, "new-event");
        assert_eq!(fired.revision, 2);

        let extra = tokio::time::timeout(Duration::from_millis(120), rx.recv()).await;
        assert!(extra.is_err(), "old event must have been cancelled");
    }

    #[test]
    fn pending_actions_drain_atomically() {
        let scheduler = DesktopAlarmScheduler::new(Arc::new(|_| {}));
        scheduler
            .push_pending_action(PendingNotificationAction {
                action: NotificationActionKind::Pause,
                timestamp_ms: 1000,
                event_id: None,
            })
            .expect("push pause");
        scheduler
            .push_pending_action(PendingNotificationAction {
                action: NotificationActionKind::Reset,
                timestamp_ms: 2000,
                event_id: Some("phase-1".to_string()),
            })
            .expect("push reset");

        let first_drain = scheduler.consume_pending_actions().expect("drain 1");
        assert_eq!(first_drain.actions.len(), 2);
        assert_eq!(first_drain.actions[0].action, NotificationActionKind::Pause);
        assert_eq!(first_drain.actions[1].action, NotificationActionKind::Reset);

        let second_drain = scheduler.consume_pending_actions().expect("drain 2");
        assert!(second_drain.actions.is_empty());
    }
}
