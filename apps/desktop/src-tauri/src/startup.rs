use std::error::Error;
use std::time::Instant;

use bitquarry_engine::{Engine, EngineConfig, TorrentRateLimits};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use crate::instance::StateLock;
use crate::lifecycle::{LifecycleEvent, WindowState};
use crate::paths::AppPaths;
use crate::settings::{AppSettings, SeedingMode};
use crate::state::{DesktopNetworkRuntime, DesktopState};

pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn Error>> {
    let paths = AppPaths::resolve()?;
    paths.prepare()?;
    let state_lock = match StateLock::acquire(&paths.lock_file) {
        Ok(lock) => lock,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            // The single-instance plugin has already forwarded this launch to
            // the primary process. Tauri treats setup errors as panics, so an
            // expected duplicate must leave before engine initialization.
            std::process::exit(0);
        }
        Err(error) => return Err(error.into()),
    };
    crate::logging::initialize(&paths.logs_dir)?;
    tracing::info!("BitQuarry desktop startup began");
    let startup_started = Instant::now();

    let settings = crate::settings::load_or_create(
        &paths.settings_file,
        AppSettings::defaults(paths.downloads_dir.clone()),
    )?;
    let mut proxy_password = match crate::credentials::read_proxy_password() {
        Ok(password) => password,
        Err(error) if settings.network.proxy.enabled => return Err(error.into()),
        Err(_) => None,
    };
    let proxy_password_saved = proxy_password.is_some();
    let effective_network = settings.network.effective(proxy_password.as_deref())?;
    let (proxy_health, proxy_health_status) = crate::proxy_health::ProxyHealthController::start(
        &settings.network.proxy,
        proxy_password.take(),
        app.handle().clone(),
    );
    let prepared_blocklist = tauri::async_runtime::block_on(crate::blocklist::prepare(
        &settings.network.blocklist,
        &paths.blocklist_cache_file,
        effective_network.proxy_url.as_deref(),
    ));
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
    config.enable_dht = effective_network.dht;
    config.enable_pex = effective_network.pex;
    config.enable_lsd = effective_network.lsd;
    config.listen_port = effective_network
        .incoming_connections
        .then_some(effective_network.listen_port);
    config.socks_proxy_url = effective_network.proxy_url.clone();
    config.disable_udp_trackers = !effective_network.udp_trackers;
    config.protocol_encryption = effective_network.protocol_encryption;
    config.blocklist_url = prepared_blocklist.engine_url;
    config.peer_limit_per_torrent = effective_network.peer_limit_per_torrent;
    config.peer_limit_total = effective_network.peer_limit_total;
    let engine_started = Instant::now();
    let engine = tauri::async_runtime::block_on(Engine::start(config))?;
    tracing::info!(
        elapsed_ms = engine_started.elapsed().as_millis(),
        "download engine startup completed"
    );
    let handle = engine.handle();
    let webview_dir = paths.webview_dir.clone();
    let arguments: Vec<String> = std::env::args().collect();
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let autostart_launch = arguments
        .iter()
        .any(|argument| argument.eq_ignore_ascii_case("--autostart"));
    let update_verification_launch = arguments
        .iter()
        .any(|argument| argument.eq_ignore_ascii_case("--verify-signed-update"));
    let start_hidden = autostart_launch && settings.desktop.start_minimized;
    let (port_mapping, port_mapping_status) = crate::port_mapping::PortMappingController::start(
        effective_network.upnp,
        effective_network.nat_pmp,
        effective_network.listen_port,
    );
    let applied_network = settings.network.clone();
    let desktop_state = DesktopState::new(
        engine,
        settings,
        paths,
        state_lock,
        if start_hidden {
            WindowState::Hidden
        } else {
            WindowState::Visible
        },
        DesktopNetworkRuntime {
            applied: applied_network,
            proxy_password_saved,
            proxy_health,
            proxy_health_status,
            blocklist_status: prepared_blocklist.status,
            port_mapping,
            port_mapping_status,
        },
    );
    let activation_summary = desktop_state.enqueue_activation_arguments(&arguments, &cwd);
    if start_hidden && activation_summary.accepted > 0 {
        let _ = desktop_state.transition_lifecycle(LifecycleEvent::ActivationRequested);
    }
    app.manage(desktop_state);
    crate::events::forward(app.handle().clone(), handle);

    if update_verification_launch {
        run_signed_update_verification(app.handle().clone());
        tracing::info!("signed updater verification launch began");
        return Ok(());
    }

    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("BitQuarry")
        .inner_size(1280.0, 720.0)
        .min_inner_size(960.0, 540.0)
        .resizable(true)
        .center()
        .visible(false)
        .data_directory(webview_dir)
        .build()?;
    crate::tray::create(app.handle())?;
    crate::autostart::reconcile(
        app.handle(),
        app.state::<DesktopState>()
            .settings()
            .desktop
            .start_with_windows,
    );
    if !start_hidden || activation_summary.accepted > 0 {
        window.show()?;
        window.set_focus()?;
    }
    crate::events::emit_activation_summary(app.handle(), activation_summary);
    tracing::info!(
        elapsed_ms = startup_started.elapsed().as_millis(),
        "BitQuarry desktop startup completed"
    );
    Ok(())
}

fn run_signed_update_verification(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let result = async {
            let check = app
                .state::<DesktopState>()
                .check_updates(&app, true)
                .await?;
            if check.status != crate::updates::UpdateCheckStatus::Available {
                return Err(crate::updates::UpdateServiceError::NoPendingUpdate);
            }
            let version = check
                .version
                .ok_or(crate::updates::UpdateServiceError::InvalidFeed)?;
            app.state::<DesktopState>()
                .download_update(&version)
                .await?;
            Ok::<_, crate::updates::UpdateServiceError>(())
        }
        .await;
        let exit_code = if result.is_ok() { 0 } else { 1 };
        match result {
            Ok(()) => tracing::info!("signed updater verification succeeded"),
            Err(error) => tracing::error!(
                error = %crate::privacy::redact_for_log(&error.to_string()),
                "signed updater verification failed"
            ),
        }
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            app.state::<DesktopState>().shutdown(),
        )
        .await;
        std::process::exit(exit_code);
    });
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
