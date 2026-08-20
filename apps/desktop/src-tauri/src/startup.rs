use std::error::Error;

use bitquarry_engine::{Engine, EngineConfig};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use crate::dto::SettingsDto;
use crate::instance::StateLock;
use crate::paths::PortablePaths;
use crate::state::DesktopState;

pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn Error>> {
    let paths = PortablePaths::resolve()?;
    paths.prepare()?;
    let state_lock = StateLock::acquire(&paths.lock_file)?;
    crate::logging::initialize(&paths.logs_dir)?;
    tracing::info!("BitQuarry desktop startup began");

    let config = EngineConfig::new(&paths.downloads_dir, &paths.state_dir);
    let settings = SettingsDto::new(
        &config.default_download_dir,
        config.stop_seeding_when_complete,
    );
    let engine = tauri::async_runtime::block_on(Engine::start(config))?;
    let handle = engine.handle();
    let webview_dir = paths.webview_dir.clone();
    app.manage(DesktopState::new(engine, settings.clone(), state_lock));
    crate::events::forward(app.handle().clone(), handle, settings);

    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("BitQuarry")
        .inner_size(1240.0, 780.0)
        .min_inner_size(920.0, 620.0)
        .resizable(true)
        .center()
        .visible(false)
        .data_directory(webview_dir)
        .build()?;
    window.show()?;
    window.set_focus()?;
    tracing::info!("BitQuarry desktop startup completed");
    Ok(())
}

pub fn show_startup_error(error: &dyn Error) {
    let message = format!(
        "BitQuarry could not start.\n\n{}\n\nDiagnostic logs: {}",
        error,
        PortablePaths::log_hint().display()
    );
    #[cfg(windows)]
    show_windows_error(&message);
    #[cfg(not(windows))]
    eprintln!("{message}");
}

#[cfg(windows)]
fn show_windows_error(message: &str) {
    use std::iter;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let title: Vec<u16> = "BitQuarry desktop startup failed"
        .encode_utf16()
        .chain(iter::once(0))
        .collect();
    let body: Vec<u16> = message.encode_utf16().chain(iter::once(0)).collect();
    // SAFETY: both pointers reference NUL-terminated UTF-16 buffers for the
    // duration of this synchronous Win32 call, and a null owner is permitted.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
