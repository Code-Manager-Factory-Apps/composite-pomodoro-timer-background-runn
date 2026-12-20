mod commands;
pub mod models;
pub mod state_store;
pub mod timer_engine;

#[cfg(desktop)]
mod tray;

use std::{path::PathBuf, sync::Mutex};
use tauri::{Listener, Manager};
use commands::AppState;
use state_store::StateStore;

fn app_paths<R: tauri::Runtime>(app: &tauri::App<R>) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    Ok((dir.join("pomodoro.sqlite3"), dir.join("active_timer.json")))
}

fn initialize_state<R: tauri::Runtime>(app: &tauri::App<R>) -> Result<AppState, Box<dyn std::error::Error>> {
    let (db, checkpoint) = app_paths(app)?;
    let store = StateStore::open(&db, &checkpoint)?;
    let mut snapshot = store.load_best_snapshot()?.unwrap_or_default();
    if snapshot.status == models::TimerStatus::Running {
        let before = snapshot.completed_phases_log.len();
        let result = timer_engine::reconcile(&snapshot, chrono::Utc::now().timestamp_millis());
        snapshot = result.snapshot;
        if result.changed {
            for (index, entry) in snapshot.completed_phases_log.iter().enumerate().skip(before) {
                store.append_history(&models::SessionHistoryRecord {
                    id: format!("{}-{}-{}", entry.completed_at_ms, snapshot.revision, index),
                    preset_id: snapshot.preset_id.clone(), mode: snapshot.mode, phase: entry.kind,
                    cycle: entry.cycle, started_at_ms: entry.started_at_ms, completed_at_ms: entry.completed_at_ms,
                    duration_ms: entry.duration_ms, was_skipped: entry.was_skipped,
                })?;
            }
        }
    }
    store.save_snapshot_and_checkpoint(&snapshot)?;
    Ok(AppState { store: Mutex::new(store) })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_background_timer::init())
        .setup(|app| {
            let state = initialize_state(app).expect("failed to initialize local timer state");
            app.manage(state);
            #[cfg(desktop)]
            tray::install(app)?;
            let handle = app.handle().clone();
            #[cfg(desktop)]
            {
            let alarm_handle = handle.clone();
            app.listen(
                tauri_plugin_background_timer::EVENT_TIMER_FIRED,
                move |_| {
                    if let Some(state) = alarm_handle.try_state::<AppState>() {
                        let _ = commands::get_timer_state(alarm_handle.clone(), state);
                    }
                },
            );
            }
            let state = app.state::<AppState>();
            commands::apply_pending_actions(&handle, &state).map_err(std::io::Error::other)?;
            let snapshot = state.store.lock().map_err(|_| "State store lock poisoned")?.load_best_snapshot()?.unwrap_or_default();
            let settings = state.store.lock().map_err(|_| "State store lock poisoned")?.get_settings()?;
            commands::sync_schedule(&handle, &snapshot, &settings).map_err(std::io::Error::other)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_timer_state, commands::start_timer, commands::pause_timer,
            commands::resume_timer, commands::skip_timer_phase, commands::reset_timer,
            commands::get_settings, commands::save_settings, commands::list_presets,
            commands::save_preset, commands::delete_preset, commands::list_history,
            commands::clear_history, commands::export_backup, commands::import_backup,
            commands::get_background_status, commands::request_background_permissions,
        ]);

    #[cfg(desktop)]
    let builder = builder.on_window_event(|window, event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            let running = window.app_handle().try_state::<AppState>().and_then(|state| {
                state.store.lock().ok().and_then(|store| store.load_best_snapshot().ok().flatten())
            }).is_some_and(|snapshot| snapshot.status == models::TimerStatus::Running);
            if running { api.prevent_close(); let _ = window.hide(); }
        }
    });

    builder.run(tauri::generate_context!()).expect("error while running Composite Pomodoro Timer");
}
