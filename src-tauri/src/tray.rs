use tauri::{menu::{Menu, MenuItem}, tray::TrayIconBuilder, App, AppHandle, Listener, Manager};

use crate::{commands::AppState, models::TimerStatus, timer_engine};

const PAUSE: &str = "timer-pause";
const RESUME: &str = "timer-resume";
const SKIP: &str = "timer-skip";
const RESET: &str = "timer-reset";
const SHOW: &str = "timer-show";
const QUIT: &str = "timer-quit";

fn tooltip(snapshot: &crate::models::TimerSnapshot, now: i64) -> String {
    let remaining = match snapshot.status {
        TimerStatus::Running => timer_engine::remaining_phase_ms(snapshot, now),
        TimerStatus::Paused => snapshot.paused_remaining_ms.unwrap_or(snapshot.phase_duration_ms),
        TimerStatus::Completed => 0,
        TimerStatus::Idle => snapshot.phase_duration_ms,
    } / 1000;
    let state = match snapshot.status { TimerStatus::Running => "Running", TimerStatus::Paused => "Paused", TimerStatus::Completed => "Complete", TimerStatus::Idle => "Ready" };
    format!("Composite Pomodoro · {state} · {}:{:02}", remaining / 60, remaining % 60)
}

fn perform(app: &AppHandle, id: &str) {
    let Some(state) = app.try_state::<AppState>() else { return; };
    let Ok(store) = state.store.lock() else { return; };
    let Ok(base) = store.load_best_snapshot() else { return; };
    let base = base.unwrap_or_default();
    let now = chrono::Utc::now().timestamp_millis();
    let next = match id {
        PAUSE => timer_engine::pause_timer(&timer_engine::reconcile(&base, now).snapshot, now),
        RESUME => timer_engine::resume_timer(&base, now),
        SKIP => timer_engine::skip_phase(&base, now),
        RESET => timer_engine::reset_timer(&base, now),
        _ => return,
    };
    if store.save_snapshot_and_checkpoint(&next).is_ok() {
        if let Ok(settings) = store.get_settings() { let _ = crate::commands::sync_schedule(app, &next, &settings); }
    }
}

pub fn install(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let pause = MenuItem::with_id(app, PAUSE, "Pause", true, None::<&str>)?;
    let resume = MenuItem::with_id(app, RESUME, "Resume", true, None::<&str>)?;
    let skip = MenuItem::with_id(app, SKIP, "Skip Phase", true, None::<&str>)?;
    let reset = MenuItem::with_id(app, RESET, "Stop / Reset", true, None::<&str>)?;
    let show = MenuItem::with_id(app, SHOW, "Show", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&pause, &resume, &skip, &reset, &show, &quit])?;
    let initial = app.state::<AppState>().store.lock().ok().and_then(|store| store.load_best_snapshot().ok().flatten()).unwrap_or_default();
    let tray = TrayIconBuilder::new().menu(&menu).tooltip(tooltip(&initial, chrono::Utc::now().timestamp_millis()))
        .on_menu_event(|app, event| match event.id().as_ref() {
            PAUSE | RESUME | SKIP | RESET => perform(app, event.id().as_ref()),
            SHOW => { if let Some(window) = app.get_webview_window("main") { let _ = window.show(); let _ = window.set_focus(); } }
            QUIT => app.exit(0),
            _ => {}
        }).build(app)?;

    let tray = tray.clone();
    let app_handle = app.handle().clone();
    app.listen("timer-state-updated", move |_| {
        if let Some(state) = app_handle.try_state::<AppState>() {
            if let Ok(store) = state.store.lock() {
                if let Ok(Some(snapshot)) = store.load_best_snapshot() {
                    let _ = tray.set_tooltip(Some(tooltip(&snapshot, chrono::Utc::now().timestamp_millis()).as_str()));
                }
            }
        }
    });
    Ok(())
}
