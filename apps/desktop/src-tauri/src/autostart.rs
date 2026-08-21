use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

pub fn is_enabled(app: &AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

pub fn set_enabled(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    if enabled {
        manager.enable().map_err(|error| error.to_string())
    } else {
        manager.disable().map_err(|error| error.to_string())
    }
}

pub fn reconcile(app: &AppHandle, expected: bool) {
    match is_enabled(app) {
        Ok(actual) if actual == expected => {}
        Ok(_) => tracing::warn!("BitQuarry autostart registration differs from saved settings"),
        Err(error) => tracing::warn!(
            error = %crate::privacy::redact_for_log(&error),
            "BitQuarry autostart state could not be read"
        ),
    }
}
