pub mod commands;
mod tray;

use std::sync::Arc;

use actions::WindowsAdapter;
use aurion_core::Assistant;
use safety::{AuditLog, SafetyConfig};
use tauri::{Emitter, Manager, WindowEvent};

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::submit_command,
            commands::cancel
        ])
        .setup(|app| {
            tray::setup(app)?;

            let audit_path = app.path().app_data_dir()?.join("audit.jsonl");
            let handle = app.handle().clone();
            let assistant = Assistant::new(
                SafetyConfig::default_windows(),
                Box::new(WindowsAdapter),
                AuditLog::new(audit_path),
                Box::new(move |event| {
                    if let Err(err) = handle.emit(commands::EVENT_NAME, &event) {
                        eprintln!("aurion: could not send event to the UI: {err}");
                    }
                }),
            );
            app.manage(Arc::new(assistant));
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
