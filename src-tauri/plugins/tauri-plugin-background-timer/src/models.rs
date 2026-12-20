use serde::{Deserialize, Serialize};

/// Category of a scheduled background timer alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerEventKind {
    PhaseComplete,
    EyeBreakStart,
    EyeBreakEnd,
    SessionComplete,
}

/// A single wall-clock event to be scheduled by the native background layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTimerEvent {
    pub id: String,
    pub kind: TimerEventKind,
    pub trigger_at_ms: i64,
    pub title: String,
    pub body: String,
    pub sound: bool,
    pub phase: String,
    pub cycle_index: u32,
}

/// Snapshot of active timer metadata used for foreground notifications and tray display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerNotificationState {
    pub is_running: bool,
    pub is_paused: bool,
    pub phase: String,
    pub phase_label: String,
    pub phase_ends_at_ms: Option<i64>,
    pub paused_remaining_ms: Option<i64>,
    pub eye_break_active: bool,
    pub eye_break_ends_at_ms: Option<i64>,
    pub cycle_index: u32,
    pub total_cycles: u32,
    pub revision: u64,
}

/// Request payload for synchronizing the native background schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncScheduleRequest {
    pub events: Vec<ScheduledTimerEvent>,
    pub state: TimerNotificationState,
    pub sound_enabled: bool,
    pub notifications_enabled: bool,
}

/// Response returned after synchronizing the native background schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncScheduleResponse {
    pub scheduled_count: usize,
    pub revision: u64,
    pub platform: String,
}

/// User action triggered from a native notification or system tray control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationActionKind {
    Pause,
    Resume,
    Skip,
    Reset,
    Open,
}

/// A queued notification action waiting to be consumed by the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingNotificationAction {
    pub action: NotificationActionKind,
    pub timestamp_ms: i64,
    pub event_id: Option<String>,
}

/// Response containing drained pending notification actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumePendingActionsResponse {
    pub actions: Vec<PendingNotificationAction>,
}

/// Platform background execution capabilities and permission status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundCapabilities {
    pub platform: String,
    pub supports_exact_alarms: bool,
    pub exact_alarm_granted: bool,
    pub notifications_granted: bool,
    pub battery_optimization_exempt: Option<bool>,
    pub supports_foreground_service: bool,
    pub supports_system_tray: bool,
    pub force_stop_cancels_alarms: bool,
    pub max_scheduled_events: usize,
    pub status_note: String,
}

/// Result of requesting native background/notification permissions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestResult {
    pub notifications_granted: bool,
    pub exact_alarm_granted: bool,
    pub capabilities: BackgroundCapabilities,
}

/// Event emitted when the desktop wall-clock scheduler fires an alarm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiredTimerEvent {
    pub event: ScheduledTimerEvent,
    pub fired_at_ms: i64,
    pub revision: u64,
}
