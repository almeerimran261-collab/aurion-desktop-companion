//! Tauri commands exposed to the UI. Thin wrappers over `aurion_core::Assistant`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aurion_core::Assistant;
use contracts::{ActionResult, SettingsSnapshot, UserSettings};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::autostart;
use crate::shortcut;
use crate::voice_runtime::VoiceRuntime;

/// Where `settings.json` lives.
pub struct SettingsPath(pub PathBuf);

/// The settings currently in force (and any startup warning).
pub struct ActiveSettings(pub Mutex<SettingsSnapshot>);

/// Name of the event that carries `contracts::AssistantEvent` to the UI.
/// Must match `EVENT_NAME` in `ui/src/tauriApi.ts`.
pub const EVENT_NAME: &str = "assistant://event";

/// Run one typed command. Runs on a blocking thread so the UI stays responsive.
#[tauri::command]
pub async fn submit_command(
    text: String,
    assistant: State<'_, Arc<Assistant>>,
) -> Result<ActionResult, String> {
    let assistant = Arc::clone(&assistant);
    tauri::async_runtime::spawn_blocking(move || assistant.submit(&text))
        .await
        .map_err(|err| err.to_string())
}

/// Stop whatever the assistant is doing and return to Idle: closes the microphone, throws the
/// audio away, stops the recognizer and stops speech.
#[tauri::command]
pub fn cancel(voice: State<'_, Arc<VoiceRuntime>>) {
    // One step: the runtime cancels the assistant too, under its own lock.
    voice.on_cancel();
}

/// The settings in force, and a warning to show if the file had to be set aside.
#[tauri::command]
pub fn get_settings(active: State<'_, ActiveSettings>) -> SettingsSnapshot {
    lock(&active.0).clone()
}

/// Validate, apply and save new settings. Either everything happens or nothing does:
/// a failure leaves the previous shortcut, start-with-Windows entry, file and allowlist in place.
#[tauri::command]
pub fn save_settings(
    settings: UserSettings,
    app: AppHandle,
    assistant: State<'_, Arc<Assistant>>,
    path: State<'_, SettingsPath>,
    active: State<'_, ActiveSettings>,
) -> Result<(), String> {
    settings::validate(&settings).map_err(|err| err.to_string())?;

    let registered = lock(&app.state::<shortcut::ActiveShortcut>().0).clone();
    let wanted = shortcut::Registered::both(&settings.shortcut, &settings.push_to_talk);
    let shortcut_changed = registered != wanted;
    if shortcut_changed {
        shortcut::register(&app, &settings.shortcut, &settings.push_to_talk)?;
    }

    // Autostart goes before the file write, so a failure here has nothing on disk to undo.
    let previous_autostart = match autostart::apply(&app, settings.start_with_windows) {
        Ok(previous) => previous,
        Err(mut message) => {
            if shortcut_changed {
                if let Err(restore_error) = shortcut::restore(&app, &registered) {
                    message = format!("{message} {restore_error}");
                }
            }
            return Err(message);
        }
    };

    if let Err(err) = settings::save(&path.0, &settings) {
        let mut message = err.to_string();
        if let Err(restore_error) = autostart::apply(&app, previous_autostart) {
            message = format!("{message} {restore_error}");
        }
        if shortcut_changed {
            // Undo to what was actually registered before, not to what the settings say.
            if let Err(restore_error) = shortcut::restore(&app, &registered) {
                message = format!("{message} {restore_error}");
            }
        }
        return Err(message);
    }

    assistant.set_config(settings::build_config(&settings));
    assistant.set_speak_replies(settings.speak_replies);
    *lock(&active.0) = SettingsSnapshot {
        settings,
        warning: None,
    };
    Ok(())
}

/// Hide the window to the tray (used by Escape when nothing is running).
#[tauri::command]
pub fn hide_window(window: WebviewWindow, voice: State<'_, Arc<VoiceRuntime>>) {
    // A hidden window must never leave the microphone on.
    voice.on_window_hidden();
    let _ = window.hide();
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
