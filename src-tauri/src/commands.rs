use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_background_timer::{
    models::{NotificationActionKind, ScheduledTimerEvent, SyncScheduleRequest, TimerEventKind, TimerNotificationState},
    BackgroundTimerExt,
};

use crate::{models::*, state_store::StateStore, timer_engine};

const MAX_BACKUP_BYTES: usize = 10 * 1024 * 1024;

pub struct AppState {
    pub store: Mutex<StateStore>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPayload {
    pub schema_version: u32,
    pub exported_at_ms: i64,
    pub settings: AppSettings,
    pub presets: Vec<Preset>,
    pub history: Vec<SessionHistoryRecord>,
    pub snapshot: TimerSnapshot,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn locked_store<'a, 'r>(state: &'a State<'r, AppState>) -> Result<std::sync::MutexGuard<'a, StateStore>, String> {
    state.store.lock().map_err(|_| "State store lock poisoned".to_string())
}

fn to_plugin_event(event: &ScheduledEvent) -> ScheduledTimerEvent {
    let kind = match event.kind {
        ScheduledEventKind::EyeBreakStart => TimerEventKind::EyeBreakStart,
        ScheduledEventKind::EyeBreakEnd => TimerEventKind::EyeBreakEnd,
        ScheduledEventKind::SessionComplete => TimerEventKind::SessionComplete,
        _ => TimerEventKind::PhaseComplete,
    };
    ScheduledTimerEvent {
        id: event.id.clone(), kind, trigger_at_ms: event.trigger_at_ms,
        title: event.title.clone(), body: event.body.clone(), sound: true,
        phase: format!("{:?}", event.kind).to_lowercase(), cycle_index: event.cycle,
    }
}

pub(crate) fn sync_schedule<R: tauri::Runtime>(app: &AppHandle<R>, snapshot: &TimerSnapshot, settings: &AppSettings) -> Result<(), String> {
    let events = timer_engine::build_scheduled_events(snapshot, now_ms()).iter().map(to_plugin_event).collect();
    let state = TimerNotificationState {
        is_running: snapshot.status == TimerStatus::Running,
        is_paused: snapshot.status == TimerStatus::Paused,
        phase: format!("{:?}", snapshot.phase).to_lowercase(),
        phase_label: format!("{:?}", snapshot.phase),
        phase_ends_at_ms: snapshot.phase_started_at_ms.map(|v| v.saturating_add(snapshot.phase_duration_ms as i64)),
        paused_remaining_ms: snapshot.paused_remaining_ms.map(|v| v.min(i64::MAX as u64) as i64),
        eye_break_active: snapshot.active_eye_break_ends_at_ms.is_some(),
        eye_break_ends_at_ms: snapshot.active_eye_break_ends_at_ms,
        cycle_index: snapshot.current_cycle,
        total_cycles: snapshot.config.total_cycles,
        revision: snapshot.revision,
    };
    app.background_timer().sync_schedule(SyncScheduleRequest {
        events, state, sound_enabled: settings.sound_enabled,
        notifications_enabled: settings.notifications_enabled,
    }).map_err(|e| e.to_string())?;
    let _ = app.emit("timer-state-updated", snapshot);
    Ok(())
}

fn record_new_phases(store: &StateStore, snapshot: &TimerSnapshot, before: usize) -> Result<(), String> {
    for (idx, entry) in snapshot.completed_phases_log.iter().enumerate().skip(before) {
        let rec = SessionHistoryRecord {
            id: format!("{}-{}-{}", entry.completed_at_ms, snapshot.revision, idx),
            preset_id: snapshot.preset_id.clone(), mode: snapshot.mode, phase: entry.kind,
            cycle: entry.cycle, started_at_ms: entry.started_at_ms,
            completed_at_ms: entry.completed_at_ms, duration_ms: entry.duration_ms,
            was_skipped: entry.was_skipped,
        };
        store.append_history(&rec).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn get_timer_state(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let store = locked_store(&state)?;
    let mut snapshot = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    if snapshot.status == TimerStatus::Running {
        let reconciled = timer_engine::reconcile(&snapshot, now_ms());
        if reconciled.changed {
            let before = snapshot.completed_phases_log.len();
            snapshot = reconciled.snapshot;
            record_new_phases(&store, &snapshot, before)?;
            store.save_snapshot_and_checkpoint(&snapshot).map_err(|e| e.to_string())?;
            let settings = store.get_settings().map_err(|e| e.to_string())?;
            sync_schedule(&app, &snapshot, &settings)?;
        }
    }
    Ok(snapshot)
}

#[tauri::command]
pub fn start_timer(app: AppHandle, state: State<'_, AppState>, preset_id: Option<String>) -> Result<TimerSnapshot, String> {
    let store = locked_store(&state)?;
    let mut snapshot = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    if let Some(id) = preset_id {
        if let Some(preset) = store.get_preset(&id).map_err(|e| e.to_string())? {
            snapshot.preset_id = preset.id; snapshot.mode = preset.mode; snapshot.config = preset.config;
            snapshot.phase_duration_ms = snapshot.config.focus_duration_ms;
        }
    }
    let snapshot = timer_engine::start_timer(&snapshot, now_ms());
    store.save_snapshot_and_checkpoint(&snapshot).map_err(|e| e.to_string())?;
    let settings = store.get_settings().map_err(|e| e.to_string())?;
    sync_schedule(&app, &snapshot, &settings)?;
    Ok(snapshot)
}

#[tauri::command]
pub fn pause_timer(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let store = locked_store(&state)?;
    let base = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    let before = base.completed_phases_log.len();
    let reconciled = timer_engine::reconcile(&base, now_ms()).snapshot;
    let next = timer_engine::pause_timer(&reconciled, now_ms());
    record_new_phases(&store, &next, before)?;
    store.save_snapshot_and_checkpoint(&next).map_err(|e| e.to_string())?;
    let settings = store.get_settings().map_err(|e| e.to_string())?;
    sync_schedule(&app, &next, &settings)?; Ok(next)
}

#[tauri::command]
pub fn resume_timer(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let store = locked_store(&state)?;
    let base = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    let next = timer_engine::resume_timer(&base, now_ms());
    store.save_snapshot_and_checkpoint(&next).map_err(|e| e.to_string())?;
    let settings = store.get_settings().map_err(|e| e.to_string())?;
    sync_schedule(&app, &next, &settings)?; Ok(next)
}

#[tauri::command]
pub fn skip_timer_phase(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let store = locked_store(&state)?;
    let base = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    let before = base.completed_phases_log.len();
    let next = timer_engine::skip_phase(&base, now_ms());
    record_new_phases(&store, &next, before)?;
    store.save_snapshot_and_checkpoint(&next).map_err(|e| e.to_string())?;
    let settings = store.get_settings().map_err(|e| e.to_string())?;
    sync_schedule(&app, &next, &settings)?; Ok(next)
}

#[tauri::command]
pub fn reset_timer(app: AppHandle, state: State<'_, AppState>) -> Result<TimerSnapshot, String> {
    let store = locked_store(&state)?;
    let base = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    let next = timer_engine::reset_timer(&base, now_ms());
    store.save_snapshot_and_checkpoint(&next).map_err(|e| e.to_string())?;
    let settings = store.get_settings().map_err(|e| e.to_string())?;
    sync_schedule(&app, &next, &settings)?; Ok(next)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    locked_store(&state)?.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: AppSettings) -> Result<AppSettings, String> {
    let store = locked_store(&state)?;
    let mut settings = settings; settings.updated_at_ms = now_ms();
    store.save_settings(&settings).map_err(|e| e.to_string())?;
    let snapshot = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    sync_schedule(&app, &snapshot, &settings)?; Ok(settings)
}

#[tauri::command]
pub fn list_presets(state: State<'_, AppState>) -> Result<Vec<Preset>, String> { locked_store(&state)?.list_presets().map_err(|e| e.to_string()) }

#[tauri::command]
pub fn save_preset(state: State<'_, AppState>, preset: Preset) -> Result<Preset, String> {
    if preset.id.is_empty() || preset.name.trim().is_empty() || preset.name.len() > 120 || preset.config.focus_duration_ms == 0 { return Err("Invalid preset".into()); }
    locked_store(&state)?.upsert_preset(&preset).map_err(|e| e.to_string())?; Ok(preset)
}

#[tauri::command]
pub fn delete_preset(state: State<'_, AppState>, id: String) -> Result<bool, String> { locked_store(&state)?.delete_preset(&id).map_err(|e| e.to_string()) }

#[tauri::command]
pub fn list_history(state: State<'_, AppState>, limit: Option<usize>, offset: Option<usize>) -> Result<Vec<SessionHistoryRecord>, String> {
    locked_store(&state)?.list_history(limit.unwrap_or(100).min(1000), offset.unwrap_or(0)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> Result<(), String> { locked_store(&state)?.clear_history().map_err(|e| e.to_string()) }

#[tauri::command]
pub fn export_backup(state: State<'_, AppState>) -> Result<String, String> {
    let store = locked_store(&state)?;
    let snapshot = store.load_best_snapshot().map_err(|e| e.to_string())?.unwrap_or_default();
    let payload = BackupPayload { schema_version: 1, exported_at_ms: now_ms(), settings: store.get_settings().map_err(|e| e.to_string())?, presets: store.list_presets().map_err(|e| e.to_string())?, history: store.list_history(100_000, 0).map_err(|e| e.to_string())?, snapshot };
    serde_json::to_string(&payload).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_backup(app: AppHandle, state: State<'_, AppState>, json: String) -> Result<TimerSnapshot, String> {
    if json.len() > MAX_BACKUP_BYTES { return Err("Backup exceeds 10 MiB".into()); }
    let payload: BackupPayload = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if payload.schema_version != 1 || payload.presets.len() > 500 || payload.history.len() > 100_000 { return Err("Unsupported or invalid backup".into()); }
    let store = locked_store(&state)?;
    for preset in &payload.presets { if preset.id.is_empty() || preset.name.trim().is_empty() || preset.config.focus_duration_ms == 0 { return Err("Invalid preset in backup".into()); } }
    for preset in &payload.presets { store.upsert_preset(preset).map_err(|e| e.to_string())?; }
    store.save_settings(&payload.settings).map_err(|e| e.to_string())?;
    store.clear_history().map_err(|e| e.to_string())?;
    for record in &payload.history { store.append_history(record).map_err(|e| e.to_string())?; }
    let mut snapshot = payload.snapshot;
    if snapshot.status == TimerStatus::Running { snapshot = timer_engine::reconcile(&snapshot, now_ms()).snapshot; }
    store.save_snapshot_and_checkpoint(&snapshot).map_err(|e| e.to_string())?;
    sync_schedule(&app, &snapshot, &payload.settings)?; Ok(snapshot)
}

#[tauri::command]
pub fn get_background_status(app: AppHandle) -> Result<tauri_plugin_background_timer::models::BackgroundCapabilities, String> {
    app.background_timer().get_capabilities().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn request_background_permissions(app: AppHandle) -> Result<tauri_plugin_background_timer::models::PermissionRequestResult, String> {
    app.background_timer().request_permissions().map_err(|e| e.to_string())
}

/// Applies actions queued by the native notification bridge while the UI was closed.
pub fn apply_pending_actions(app: &AppHandle, state: &State<'_, AppState>) -> Result<(), String> {
    let actions = app.background_timer().consume_pending_actions().map_err(|e| e.to_string())?.actions;
    for queued in actions {
        match queued.action {
            NotificationActionKind::Pause => { let _ = pause_timer(app.clone(), state.clone())?; }
            NotificationActionKind::Resume => { let _ = resume_timer(app.clone(), state.clone())?; }
            NotificationActionKind::Skip => { let _ = skip_timer_phase(app.clone(), state.clone())?; }
            NotificationActionKind::Reset => { let _ = reset_timer(app.clone(), state.clone())?; }
            NotificationActionKind::Open => {}
        }
    }
    Ok(())
}
