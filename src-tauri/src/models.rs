use serde::{Deserialize, Serialize};

/// Default 20-20-20 interval: 20 minutes in milliseconds.
pub const DEFAULT_EYE_BREAK_INTERVAL_MS: u64 = 20 * 60 * 1000;
/// Default 20-20-20 rest duration: 20 seconds in milliseconds.
pub const DEFAULT_EYE_BREAK_DURATION_MS: u64 = 20 * 1000;
/// Maximum number of scheduled notifications in the horizon (safely under iOS's 64 limit).
pub const MAX_SCHEDULED_EVENTS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerMode {
    Work,
    Study,
    Custom,
}

impl Default for TimerMode {
    fn default() -> Self {
        Self::Work
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerStatus {
    Idle,
    Running,
    Paused,
    Completed,
}

impl Default for TimerStatus {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerPhase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Default for TimerPhase {
    fn default() -> Self {
        Self::Focus
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompletedPhaseKind {
    Focus,
    ShortBreak,
    LongBreak,
    EyeBreak,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletedPhaseEntry {
    pub kind: CompletedPhaseKind,
    pub cycle: u32,
    pub started_at_ms: i64,
    pub completed_at_ms: i64,
    pub duration_ms: u64,
    pub was_skipped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerConfig {
    pub focus_duration_ms: u64,
    pub short_break_duration_ms: u64,
    pub long_break_duration_ms: u64,
    pub cycles_before_long_break: u32,
    pub total_cycles: u32,
    pub auto_advance: bool,
    pub eye_break_enabled: bool,
    pub eye_break_interval_ms: u64,
    pub eye_break_duration_ms: u64,
}

impl Default for TimerConfig {
    fn default() -> Self {
        Self {
            focus_duration_ms: 25 * 60 * 1000,
            short_break_duration_ms: 5 * 60 * 1000,
            long_break_duration_ms: 15 * 60 * 1000,
            cycles_before_long_break: 4,
            total_cycles: 4,
            auto_advance: true,
            eye_break_enabled: true,
            eye_break_interval_ms: DEFAULT_EYE_BREAK_INTERVAL_MS,
            eye_break_duration_ms: DEFAULT_EYE_BREAK_DURATION_MS,
        }
    }
}

impl TimerConfig {
    /// Returns the duration in milliseconds for the given phase.
    pub fn duration_for_phase(&self, phase: TimerPhase) -> u64 {
        match phase {
            TimerPhase::Focus => self.focus_duration_ms,
            TimerPhase::ShortBreak => self.short_break_duration_ms,
            TimerPhase::LongBreak => self.long_break_duration_ms,
        }
    }

    /// Standard 50/10/20 Study preset configuration.
    pub fn study_default() -> Self {
        Self {
            focus_duration_ms: 50 * 60 * 1000,
            short_break_duration_ms: 10 * 60 * 1000,
            long_break_duration_ms: 20 * 60 * 1000,
            cycles_before_long_break: 4,
            total_cycles: 4,
            auto_advance: true,
            eye_break_enabled: true,
            eye_break_interval_ms: DEFAULT_EYE_BREAK_INTERVAL_MS,
            eye_break_duration_ms: DEFAULT_EYE_BREAK_DURATION_MS,
        }
    }
}

/// Authoritative wall-clock timer state shared between TypeScript, Rust, and native bridges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerSnapshot {
    pub revision: u64,
    pub status: TimerStatus,
    pub phase: TimerPhase,
    pub mode: TimerMode,
    pub preset_id: String,
    pub config: TimerConfig,
    pub current_cycle: u32,
    pub phase_duration_ms: u64,
    pub phase_started_at_ms: Option<i64>,
    pub paused_remaining_ms: Option<u64>,
    pub eye_break_anchor_ms: Option<i64>,
    pub active_eye_break_ends_at_ms: Option<i64>,
    pub eye_break_paused_remaining_ms: Option<u64>,
    pub eye_break_rest_paused_remaining_ms: Option<u64>,
    pub completed_phases_log: Vec<CompletedPhaseEntry>,
    pub last_reconciled_at_ms: i64,
    pub updated_at_ms: i64,
}

impl Default for TimerSnapshot {
    fn default() -> Self {
        let config = TimerConfig::default();
        Self {
            revision: 0,
            status: TimerStatus::Idle,
            phase: TimerPhase::Focus,
            mode: TimerMode::Work,
            preset_id: "work-default".to_string(),
            phase_duration_ms: config.focus_duration_ms,
            config,
            current_cycle: 1,
            phase_started_at_ms: None,
            paused_remaining_ms: None,
            eye_break_anchor_ms: None,
            active_eye_break_ends_at_ms: None,
            eye_break_paused_remaining_ms: None,
            eye_break_rest_paused_remaining_ms: None,
            completed_phases_log: Vec::new(),
            last_reconciled_at_ms: 0,
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduledEventKind {
    FocusComplete,
    ShortBreakComplete,
    LongBreakComplete,
    SessionComplete,
    EyeBreakStart,
    EyeBreakEnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledEvent {
    pub id: String,
    pub kind: ScheduledEventKind,
    pub trigger_at_ms: i64,
    pub cycle: u32,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileResult {
    pub snapshot: TimerSnapshot,
    pub newly_completed_phases: Vec<CompletedPhaseEntry>,
    pub eye_breaks_triggered: u32,
    pub eye_breaks_completed: u32,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub mode: TimerMode,
    pub config: TimerConfig,
    pub is_default: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub sound_enabled: bool,
    pub notifications_enabled: bool,
    pub eye_break_sound_enabled: bool,
    pub eye_break_notifications_enabled: bool,
    pub selected_preset_id: String,
    pub theme: String,
    pub updated_at_ms: i64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            sound_enabled: true,
            notifications_enabled: true,
            eye_break_sound_enabled: true,
            eye_break_notifications_enabled: true,
            selected_preset_id: "work-default".to_string(),
            theme: "system".to_string(),
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHistoryRecord {
    pub id: String,
    pub preset_id: String,
    pub mode: TimerMode,
    pub phase: CompletedPhaseKind,
    pub cycle: u32,
    pub started_at_ms: i64,
    pub completed_at_ms: i64,
    pub duration_ms: u64,
    pub was_skipped: bool,
}
