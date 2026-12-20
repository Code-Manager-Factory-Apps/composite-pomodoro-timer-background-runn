use serde::{Serialize, ser::Serializer};
use tauri::{
    AppHandle, Manager, Runtime,
    plugin::{Builder, TauriPlugin},
};

pub mod models;

#[cfg(desktop)]
pub mod desktop;
#[cfg(mobile)]
mod mobile;

#[cfg(desktop)]
use desktop::BackgroundTimer;
#[cfg(mobile)]
use mobile::BackgroundTimer;

#[cfg(desktop)]
pub use desktop::{DesktopAlarmScheduler, EVENT_TIMER_FIRED, FiredEventSink, current_wall_clock_ms};

/// Errors returned by `tauri-plugin-background-timer`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
    #[cfg(mobile)]
    #[error(transparent)]
    PluginInvoke(#[from] tauri::plugin::mobile::PluginInvokeError),
    #[error("scheduler lock poisoned")]
    LockPoisoned,
    #[error("tokio runtime unavailable")]
    RuntimeUnavailable,
}

impl Serialize for Error {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.to_string().as_ref())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Extension trait for accessing `BackgroundTimer` from `AppHandle` or `WebviewWindow`.
pub trait BackgroundTimerExt<R: Runtime> {
    fn background_timer(&self) -> &BackgroundTimer<R>;
}

impl<R: Runtime, T: Manager<R>> BackgroundTimerExt<R> for T {
    fn background_timer(&self) -> &BackgroundTimer<R> {
        self.state::<BackgroundTimer<R>>().inner()
    }
}

#[tauri::command]
async fn sync_schedule<R: Runtime>(
    app: AppHandle<R>,
    payload: models::SyncScheduleRequest,
) -> Result<models::SyncScheduleResponse> {
    app.background_timer().sync_schedule(payload)
}

#[tauri::command]
async fn cancel_schedule<R: Runtime>(app: AppHandle<R>) -> Result<()> {
    app.background_timer().cancel_schedule()
}

#[tauri::command]
async fn consume_pending_actions<R: Runtime>(
    app: AppHandle<R>,
) -> Result<models::ConsumePendingActionsResponse> {
    app.background_timer().consume_pending_actions()
}

#[tauri::command]
async fn get_capabilities<R: Runtime>(
    app: AppHandle<R>,
) -> Result<models::BackgroundCapabilities> {
    app.background_timer().get_capabilities()
}

#[tauri::command]
async fn request_permissions<R: Runtime>(
    app: AppHandle<R>,
) -> Result<models::PermissionRequestResult> {
    app.background_timer().request_permissions()
}

/// Initializes the `background-timer` Tauri v2 plugin.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("background-timer")
        .invoke_handler(tauri::generate_handler![
            sync_schedule,
            cancel_schedule,
            consume_pending_actions,
            get_capabilities,
            request_permissions,
        ])
        .setup(|app, api| {
            #[cfg(mobile)]
            let background_timer = mobile::init(app, api)?;
            #[cfg(desktop)]
            let background_timer = desktop::init(app, api)?;
            app.manage(background_timer);
            Ok(())
        })
        .build()
}
