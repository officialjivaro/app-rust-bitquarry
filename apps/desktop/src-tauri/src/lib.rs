mod commands;
mod dto;
mod error;
mod events;
mod instance;
mod logging;
mod metainfo;
mod paths;
mod privacy;
mod settings;
mod startup;
mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(
            |app, _arguments, _cwd| {
                instance::focus_main_window(app);
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_app_snapshot,
            commands::update_settings,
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
        ])
        .setup(startup::setup)
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                state::DesktopState::request_app_shutdown(window.app_handle().clone());
            }
        });

    if let Err(error) = builder.run(tauri::generate_context!()) {
        startup::show_startup_error(&error);
    }
}
