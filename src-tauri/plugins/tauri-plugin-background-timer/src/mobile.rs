use serde::de::DeserializeOwned;
use tauri::{
    AppHandle, Runtime,
    plugin::{PluginApi, PluginHandle},
};

use crate::models::{
    BackgroundCapabilities, ConsumePendingActionsResponse, PermissionRequestResult,
    SyncScheduleRequest, SyncScheduleResponse,
};

#[cfg(target_os = "android")]
const PLUGIN_IDENTIFIER: &str = "com.codemanagerfactory.backgroundtimer";

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_background_timer);

/// Mobile JNI (Android) / Swift FFI (iOS) bridge for `tauri-plugin-background-timer`.
pub struct BackgroundTimer<R: Runtime>(PluginHandle<R>);

/// Initializes the mobile background timer plugin bridge.
pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<BackgroundTimer<R>> {
    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "BackgroundTimerPlugin")?;
    #[cfg(target_os = "ios")]
    let handle = api.register_ios_plugin(init_plugin_background_timer)?;
    Ok(BackgroundTimer(handle))
}

impl<R: Runtime> BackgroundTimer<R> {
    pub fn sync_schedule(&self, payload: SyncScheduleRequest) -> crate::Result<SyncScheduleResponse> {
        self.0
            .run_mobile_plugin("syncSchedule", payload)
            .map_err(Into::into)
    }

    pub fn cancel_schedule(&self) -> crate::Result<()> {
        self.0
            .run_mobile_plugin("cancelSchedule", ())
            .map_err(Into::into)
    }

    pub fn consume_pending_actions(&self) -> crate::Result<ConsumePendingActionsResponse> {
        self.0
            .run_mobile_plugin("consumePendingActions", ())
            .map_err(Into::into)
    }

    pub fn get_capabilities(&self) -> crate::Result<BackgroundCapabilities> {
        self.0
            .run_mobile_plugin("getCapabilities", ())
            .map_err(Into::into)
    }

    pub fn request_permissions(&self) -> crate::Result<PermissionRequestResult> {
        self.0
            .run_mobile_plugin("requestPermissions", ())
            .map_err(Into::into)
    }
}
