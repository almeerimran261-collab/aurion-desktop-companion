//! Tauri commands exposed to the UI. Thin wrappers over `milo_core::Assistant`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use contracts::{ActionResult, SettingsSnapshot, UserSettings, VoiceStatus};
use llm::SecretStore;
use milo_core::Assistant;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::autostart;
use crate::natural_voice::Speaker;
use crate::shortcut;
use crate::voice_runtime::VoiceRuntime;

/// Where `settings.json` lives.
pub struct SettingsPath(pub PathBuf);

/// The settings currently in force (and any startup warning).
pub struct ActiveSettings(pub Mutex<SettingsSnapshot>);

/// Where the cloud model's API key is kept; the same store the provider reads. No command
/// returns the key.
pub struct Secrets(pub Arc<dyn SecretStore>);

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

/// Answer the open question `id`. Yes runs the action, so it runs on a blocking thread.
#[tauri::command]
pub async fn answer_confirmation(
    id: u32,
    yes: bool,
    assistant: State<'_, Arc<Assistant>>,
) -> Result<ActionResult, String> {
    let assistant = Arc::clone(&assistant);
    tauri::async_runtime::spawn_blocking(move || {
        if yes {
            assistant.confirm(id)
        } else {
            assistant.decline(id)
        }
    })
    .await
    .map_err(|err| err.to_string())
}

/// Forget the conversation with the cloud model.
#[tauri::command]
pub fn clear_chat(app: AppHandle, assistant: State<'_, Arc<Assistant>>) {
    assistant.clear_chat();
    if let Err(err) = app.emit(CHAT_CLEARED_EVENT, ()) {
        eprintln!("milo: could not tell the UI the chat was cleared: {err}");
    }
}

/// Sent to the UI after the chat is cleared. Must match `CHAT_CLEARED_EVENT` in `ui/src/tauriApi.ts`.
pub const CHAT_CLEARED_EVENT: &str = "milo://chat-cleared";

/// The UI reports the height its content needs, in logical pixels.
#[tauri::command]
pub fn resize_island(app: AppHandle, height: f64) {
    crate::island::resize(&app, height);
}

/// Whether an API key is saved. An unreadable store counts as no key.
#[tauri::command]
pub fn has_api_key(secrets: State<'_, Secrets>) -> bool {
    has_key(secrets.0.as_ref())
}

/// Save a pasted API key, replacing any earlier one.
#[tauri::command]
pub fn set_api_key(key: String, secrets: State<'_, Secrets>) -> Result<(), String> {
    save_key(secrets.0.as_ref(), &key)
}

/// Delete the saved API key. Deleting when there is none succeeds.
#[tauri::command]
pub fn delete_api_key(secrets: State<'_, Secrets>) -> Result<(), String> {
    secrets.0.delete()
}

fn has_key(store: &dyn SecretStore) -> bool {
    matches!(store.get(), Ok(Some(_)))
}

fn save_key(store: &dyn SecretStore, raw: &str) -> Result<(), String> {
    store.set(&llm::clean_key(raw)?)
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
/// The one exception: turning cloud use off takes effect even if the save fails.
#[tauri::command]
pub fn save_settings(
    settings: UserSettings,
    app: AppHandle,
    assistant: State<'_, Arc<Assistant>>,
    speaker: State<'_, Speaker>,
    path: State<'_, SettingsPath>,
    active: State<'_, ActiveSettings>,
) -> Result<(), String> {
    let cloud_enabled = settings.cloud_enabled;
    switch_cloud(
        cloud_enabled,
        |on| assistant.set_cloud_enabled(on),
        || apply_settings(settings, &app, &assistant, &speaker, &path, &active),
    )
}

/// Turning cloud use off happens first, so it takes effect even when `save` fails; turning it
/// on happens only after `save` succeeds. `save`'s error is returned either way.
fn switch_cloud(
    on: bool,
    set_cloud_enabled: impl Fn(bool),
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if !on {
        set_cloud_enabled(false);
    }
    save()?;
    if on {
        set_cloud_enabled(true);
    }
    Ok(())
}

/// Everything `save_settings` does apart from switching cloud use.
fn apply_settings(
    settings: UserSettings,
    app: &AppHandle,
    assistant: &Assistant,
    speaker: &Speaker,
    path: &SettingsPath,
    active: &ActiveSettings,
) -> Result<(), String> {
    settings::validate(&settings).map_err(|err| err.to_string())?;

    let registered = lock(&app.state::<shortcut::ActiveShortcut>().0).clone();
    let wanted = shortcut::Registered::both(&settings.shortcut, &settings.push_to_talk);
    let shortcut_changed = registered != wanted;
    if shortcut_changed {
        shortcut::register(app, &settings.shortcut, &settings.push_to_talk)?;
    }

    // Autostart goes before the file write, so a failure here has nothing on disk to undo.
    let previous_autostart = match autostart::apply(app, settings.start_with_windows) {
        Ok(previous) => previous,
        Err(mut message) => {
            if shortcut_changed {
                if let Err(restore_error) = shortcut::restore(app, &registered) {
                    message = format!("{message} {restore_error}");
                }
            }
            return Err(message);
        }
    };

    if let Err(err) = settings::save(&path.0, &settings) {
        let mut message = err.to_string();
        if let Err(restore_error) = autostart::apply(app, previous_autostart) {
            message = format!("{message} {restore_error}");
        }
        if shortcut_changed {
            // Undo to what was actually registered before, not to what the settings say.
            if let Err(restore_error) = shortcut::restore(app, &registered) {
                message = format!("{message} {restore_error}");
            }
        }
        return Err(message);
    }

    assistant.set_config(settings::build_config(&settings));
    assistant.set_speak_replies(settings.speak_replies);
    // The file is already saved, so a refused voice is reported rather than undoing the save.
    // (The voice is a closed list, so this is not expected to fail.)
    let warning = speaker.set_voice(settings.voice).err().map(|err| {
        eprintln!("milo: could not change the voice: {err}");
        format!("The voice could not be changed ({err}).")
    });
    *lock(&active.0) = SettingsSnapshot { settings, warning };
    Ok(())
}

/// Which voice engine speaks, and why (for the Settings status line).
#[tauri::command]
pub fn get_voice_status(speaker: State<'_, Speaker>) -> VoiceStatus {
    speaker.status()
}

/// Say a fixed sentence with the saved voice, through the engine in use. Any speech in progress
/// is stopped first. Speaks even when spoken replies are off: the user asked to hear it.
/// Runs on a blocking thread until the sentence ends or is stopped (Esc, Cancel, hide).
#[tauri::command]
pub async fn preview_voice(speaker: State<'_, Speaker>) -> Result<(), String> {
    let speaker = speaker.inner().clone();
    tauri::async_runtime::spawn_blocking(move || speaker.preview().map_err(|err| err.to_string()))
        .await
        .map_err(|err| err.to_string())?
}

/// What the settings window looks like, without Tauri types so it can be tested.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSpec {
    pub label: &'static str,
    pub title: &'static str,
    pub width: f64,
    pub height: f64,
}

/// The settings window: a normal, titled, resizable window, apart from the island.
pub fn settings_window_spec() -> WindowSpec {
    WindowSpec {
        label: "settings",
        title: "Milo Settings",
        width: 480.0,
        height: 680.0,
    }
}

/// Open the settings window, or bring the open one to the front. Closing it destroys it
/// (Tauri's default); the next call creates it again.
///
/// The window is built on a worker thread: on Windows, building a window from a synchronous
/// command or an event handler (the tray menu) deadlocks (wry issue 583).
pub fn open_settings_window(app: &AppHandle) {
    let spec = settings_window_spec();
    if let Some(window) = app.get_webview_window(spec.label) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // A second request may have created it in the meantime.
        if app.get_webview_window(spec.label).is_some() {
            return;
        }
        let built = tauri::WebviewWindowBuilder::new(
            &app,
            spec.label,
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title(spec.title)
        .inner_size(spec.width, spec.height)
        .resizable(true)
        .center()
        .always_on_top(false)
        .skip_taskbar(false)
        .build();
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            Err(err) => eprintln!("milo: could not open the settings window: {err}"),
        }
    });
}

/// Open Settings in its own window (the island's gear button). Async, so it does not run on
/// the main thread (see `open_settings_window`).
#[tauri::command]
pub async fn open_settings(app: AppHandle) {
    open_settings_window(&app);
}

/// The view the visualizer window was last asked to show (it asks once it has loaded).
#[tauri::command]
pub fn get_visualizer_view(
    requested: State<'_, crate::visualizer::Requested>,
) -> contracts::VisualizerView {
    requested.get()
}

/// Hide the window to the tray (used by Escape when nothing is running).
#[tauri::command]
pub fn hide_window(app: tauri::AppHandle) {
    crate::window::hide_main(&app);
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use llm::testing::MemoryStore;
    use llm::SecretStore;

    use std::cell::RefCell;

    use super::{has_key, save_key, settings_window_spec, switch_cloud, WindowSpec};

    #[test]
    fn settings_window_options_are_a_normal_window() {
        let spec = settings_window_spec();

        assert_eq!(
            spec,
            WindowSpec {
                label: "settings",
                title: "Milo Settings",
                width: 480.0,
                height: 680.0,
            }
        );
        assert!(!crate::window::is_island_label(spec.label));
    }

    /// The calls `switch_cloud` makes, with `save` returning `saved`.
    fn switches(on: bool, saved: Result<(), String>) -> (Vec<bool>, Result<(), String>) {
        let calls = RefCell::new(Vec::new());
        let result = switch_cloud(on, |on| calls.borrow_mut().push(on), || saved);
        (calls.into_inner(), result)
    }

    #[test]
    fn turning_cloud_off_takes_effect_even_when_the_save_fails() {
        let error = Err("Could not save.".to_string());
        assert_eq!(switches(false, error.clone()), (vec![false], error));
        assert_eq!(switches(false, Ok(())), (vec![false], Ok(())));
    }

    #[test]
    fn turning_cloud_on_waits_for_a_successful_save() {
        let error = Err("Could not save.".to_string());
        assert_eq!(switches(true, error.clone()), (vec![], error));
        assert_eq!(switches(true, Ok(())), (vec![true], Ok(())));
    }

    #[test]
    fn a_pasted_key_is_trimmed_before_it_is_saved() {
        let store = MemoryStore::default();
        assert!(!has_key(&store));

        assert_eq!(save_key(&store, "  gsk_test_value\r\n"), Ok(()));

        assert!(has_key(&store));
        assert_eq!(store.get(), Ok(Some("gsk_test_value".to_string())));
    }

    #[test]
    fn a_bad_key_is_not_saved_and_not_repeated_in_the_error() {
        let store = MemoryStore::default();
        save_key(&store, "gsk_old").unwrap();

        let error = save_key(&store, "not a key").unwrap_err();

        assert!(!error.contains("not a key"), "{error}");
        assert_eq!(store.get(), Ok(Some("gsk_old".to_string())));
    }
}
