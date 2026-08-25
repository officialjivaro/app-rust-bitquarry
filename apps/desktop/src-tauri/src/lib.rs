mod activation;
mod autostart;
mod blocklist;
mod commands;
mod credentials;
mod distribution;
mod dto;
mod error;
mod events;
mod external_links;
mod instance;
mod lifecycle;
mod logging;
mod metainfo;
mod notifications;
mod paths;
mod port_mapping;
mod privacy;
mod proxy_health;
mod settings;
mod startup;
mod state;
mod tray;
mod updates;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, arguments, cwd| {
            instance::handle_second_instance(app, arguments, cwd);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--autostart")
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_app_snapshot,
            commands::desktop_ready,
            commands::take_activation_preview,
            commands::update_settings,
            commands::manage_proxy_password,
            commands::clear_proxy_password,
            commands::add_torrent_file,
            commands::add_magnet,
            commands::inspect_torrent_file,
            commands::inspect_magnet,
            commands::add_preview,
            commands::get_preview_files,
            commands::pause_torrent,
            commands::resume_torrent,
            commands::cancel_torrent,
            commands::retry_torrent,
            commands::remove_torrent,
            commands::move_torrent,
            commands::get_torrent_files,
            commands::shutdown,
            commands::open_external_action,
            commands::check_for_updates,
            commands::download_update,
            commands::apply_update,
        ])
        .setup(startup::setup)
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let state = window.state::<state::DesktopState>();
                    match state.transition_lifecycle(lifecycle::LifecycleEvent::CloseRequested) {
                        Some(lifecycle::LifecycleAction::HideWindow) => {
                            let _ = window.hide();
                            if let Some(message) = state.close_to_tray_notification() {
                                notifications::show(window.app_handle(), message);
                            }
                        }
                        Some(lifecycle::LifecycleAction::BeginShutdown) => {
                            state::DesktopState::begin_app_shutdown(window.app_handle().clone());
                        }
                        _ => {}
                    }
                }
                tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Enter { paths, .. }) => {
                    events::emit_drag_state(window.app_handle(), true, paths.len());
                }
                tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                    events::emit_drag_state(window.app_handle(), false, 0);
                    let state = window.state::<state::DesktopState>();
                    let summary = state.enqueue_activation_paths(paths.clone());
                    events::emit_activation_summary(window.app_handle(), summary);
                }
                tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Leave) => {
                    events::emit_drag_state(window.app_handle(), false, 0);
                }
                _ => {}
            }
        });

    let application = match builder.build(tauri::generate_context!()) {
        Ok(application) => application,
        Err(error) => {
            startup::show_startup_error(&error);
            return;
        }
    };
    application.run(|app, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event
            && let Some(state) = app.try_state::<state::DesktopState>()
            && !state.shutdown_has_started()
        {
            api.prevent_exit();
            if state.transition_lifecycle(lifecycle::LifecycleEvent::OsExitRequested)
                == Some(lifecycle::LifecycleAction::BeginShutdown)
            {
                state::DesktopState::begin_app_shutdown(app.clone());
            }
        }
    });
}
