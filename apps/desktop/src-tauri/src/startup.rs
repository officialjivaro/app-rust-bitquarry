use std::error::Error;

use bitquarry_engine::{Engine, EngineConfig, TorrentRateLimits};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use crate::instance::StateLock;
use crate::paths::AppPaths;
use crate::settings::{AppSettings, SeedingMode};
use crate::state::DesktopState;

pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn Error>> {
    let paths = AppPaths::resolve()?;
    paths.prepare()?;
    let state_lock = StateLock::acquire(&paths.lock_file)?;
    crate::logging::initialize(&paths.logs_dir)?;
    tracing::info!("BitQuarry desktop startup began");

    let settings = crate::settings::load_or_create(
        &paths.settings_file,
        AppSettings::defaults(paths.downloads_dir.clone()),
    )?;
    let mut config = EngineConfig::new(&settings.downloads.default_path, &paths.engine_state_dir);
    config.stop_seeding_when_complete = settings.seeding.mode == SeedingMode::Disabled;
    config.default_seeding_policy = settings.seeding.engine_policy();
    config.managed_metainfo_dir = Some(paths.metainfo_dir.clone());
    config.global_rate_limits = TorrentRateLimits {
        download_limit_kbps: settings.bandwidth.download_limit_kbps,
        upload_limit_kbps: settings.bandwidth.upload_limit_kbps,
    };
    config.max_active_downloads = usize::from(settings.queue.max_active_downloads);
    config.max_active_seeds = usize::from(settings.queue.max_active_seeds);
    let engine = tauri::async_runtime::block_on(Engine::start(config))?;
    let handle = engine.handle();
    let webview_dir = paths.webview_dir.clone();
    app.manage(DesktopState::new(engine, settings, paths, state_lock));
    crate::events::forward(app.handle().clone(), handle);

    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("BitQuarry")
        .inner_size(1280.0, 720.0)
        .min_inner_size(960.0, 540.0)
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
        AppPaths::log_hint().display()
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
