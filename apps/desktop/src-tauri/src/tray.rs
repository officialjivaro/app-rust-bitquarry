use tauri::AppHandle;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

const OPEN_ID: &str = "tray-open";
const ADD_ID: &str = "tray-add";
const SETTINGS_ID: &str = "tray-settings";
const QUIT_ID: &str = "tray-quit";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN_ID, "Open BitQuarry", true, None::<&str>)?;
    let add = MenuItem::with_id(app, ADD_ID, "Add torrent…", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, SETTINGS_ID, "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ID, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &add, &settings, &quit])?;
    let mut builder = TrayIconBuilder::with_id("bitquarry-main-tray")
        .tooltip("BitQuarry")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_ID => crate::instance::focus_main_window(app),
            ADD_ID => {
                crate::instance::focus_main_window(app);
                crate::events::emit_open_add_torrent(app);
            }
            SETTINGS_ID => {
                crate::instance::focus_main_window(app);
                crate::events::emit_open_settings(app);
            }
            QUIT_ID => crate::state::DesktopState::request_app_shutdown(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                crate::instance::focus_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
