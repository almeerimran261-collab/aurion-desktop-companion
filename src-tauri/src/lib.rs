pub mod commands;
pub mod shortcut;
mod tray;
pub mod voice_runtime;

use std::sync::Arc;

use actions::WindowsAdapter;
use aurion_core::Assistant;
use safety::AuditLog;
use tauri::{Emitter, Manager, WindowEvent};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(shortcut::ActiveShortcut::default())
        .invoke_handler(tauri::generate_handler![
            commands::submit_command,
            commands::cancel,
            commands::get_settings,
            commands::save_settings,
            commands::hide_window
        ])
        .setup(|app| {
            tray::setup(app)?;

            let data_dir = app.path().app_data_dir()?;
            let audit_path = data_dir.join("audit.jsonl");
            let settings_path = data_dir.join("settings.json");
            let mut snapshot = settings::load(&settings_path);
            if let Err(message) = shortcut::register(app.handle(), &snapshot.settings.shortcut) {
                eprintln!("aurion: {message}");
                snapshot.warning = Some(match snapshot.warning.take() {
                    Some(existing) => format!("{existing} {message}"),
                    None => message,
                });
            }
            let handle = app.handle().clone();
            let assistant = Assistant::new(
                settings::build_config(&snapshot.settings),
                Box::new(WindowsAdapter),
                AuditLog::new(audit_path),
                Box::new(move |event| {
                    if let Err(err) = handle.emit(commands::EVENT_NAME, &event) {
                        eprintln!("aurion: could not send event to the UI: {err}");
                    }
                }),
            );
            app.manage(Arc::new(assistant));
            app.manage(commands::SettingsPath(settings_path));
            app.manage(commands::ActiveSettings(std::sync::Mutex::new(snapshot)));
            Ok(())
        })
        // Closing the window hides it to the tray; "Quit" in the tray menu exits.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running AURION");
}
