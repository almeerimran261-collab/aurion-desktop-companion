use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const SHOW_ID: &str = "show";
const SETTINGS_ID: &str = "settings";
const VISUALIZER_ID: &str = "visualizer";
const QUIT_ID: &str = "quit";

/// Create the tray icon: left click toggles the window; the menu has Show, Settings,
/// Visualizer (opens on bubble sort) and Quit.
pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, SHOW_ID, "Show", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, SETTINGS_ID, "Settings", true, None::<&str>)?;
    let visualizer = MenuItem::with_id(app, VISUALIZER_ID, "Visualizer", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_ID, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &settings, &visualizer, &quit])?;

    let mut builder = TrayIconBuilder::new()
        .tooltip("Milo")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            SHOW_ID => show_window(app),
            SETTINGS_ID => crate::commands::open_settings_window(app),
            // On the main thread: never wait for the outcome (the worker needs this thread).
            VISUALIZER_ID => {
                let _ = crate::visualizer::open(app, contracts::VisualizerView::Bubble);
            }
            QUIT_ID => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn show_window(app: &AppHandle) {
    crate::island::show(app);
}

fn toggle_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) {
            crate::window::hide_main(app);
        } else {
            show_window(app);
        }
    }
}
