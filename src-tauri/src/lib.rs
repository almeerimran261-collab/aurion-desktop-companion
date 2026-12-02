pub mod commands;
mod tray;

use tauri::WindowEvent;

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![commands::ping])
        .setup(|app| {
            tray::setup(app)?;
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
