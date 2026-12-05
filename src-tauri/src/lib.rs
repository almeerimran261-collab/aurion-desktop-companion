pub mod autostart;
pub mod commands;
pub mod shortcut;
mod tray;
pub mod voice_runtime;
pub mod window;

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use actions::WindowsAdapter;
use aurion_core::Assistant;
use contracts::{AssistantEvent, SettingsSnapshot};
use safety::AuditLog;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use voice::{CancelToken, CpalRecorder, SystemTts, WhisperCli};

use crate::shortcut::{VoiceKey, VoiceKeys};
use crate::voice_runtime::VoiceRuntime;

/// How long whisper may take on one recording before it is stopped.
const RECOGNIZER_TIMEOUT: Duration = Duration::from_secs(30);

/// A temporary recording older than this at start-up is a leftover; younger ones may belong
/// to another running instance.
const STALE_RECORDING_AGE: Duration = Duration::from_secs(120);

/// How long Quit waits for the recognizer to stop and its recording to be deleted.
const QUIT_WAIT: Duration = Duration::from_secs(2);

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![autostart::HIDDEN_FLAG]),
        ))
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

            // Started by Windows: stay in the tray. The summon key, tray click and
            // push-to-talk all show the window as usual.
            let args: Vec<String> = std::env::args().collect();
            if autostart::started_hidden(&args) {
                if let Some(window) = app.get_webview_window("main") {
                    // Not window::hide_main: the voice runtime does not exist yet and
                    // nothing is recording.
                    let _ = window.hide();
                }
            }

            let data_dir = app.path().app_data_dir()?;
            let audit_path = data_dir.join("audit.jsonl");
            let settings_path = data_dir.join("settings.json");
            let voice_dir = data_dir.join("voice");
            // A crash or forced quit during recognition can leave a recording behind.
            let swept = voice_runtime::sweep_stale_recordings(
                &std::env::temp_dir(),
                std::time::SystemTime::now(),
                STALE_RECORDING_AGE,
            );
            if swept > 0 {
                eprintln!("aurion: deleted {swept} leftover temporary recording(s)");
            }
            let mut snapshot = settings::load(&settings_path);

            let handle = app.handle().clone();
            let mut assistant = Assistant::new(
                settings::build_config(&snapshot.settings),
                Box::new(WindowsAdapter),
                AuditLog::new(audit_path),
                Box::new(move |event| send_event(&handle, &event)),
            );
            match SystemTts::new() {
                Ok(tts) => assistant = assistant.with_speaker(Box::new(tts)),
                Err(err) => add_warning(
                    &mut snapshot,
                    format!("Spoken replies are unavailable ({err})."),
                ),
            }
            assistant.set_speak_replies(snapshot.settings.speak_replies);
            let assistant = Arc::new(assistant);

            let show_handle = app.handle().clone();
            let seen_handle = app.handle().clone();
            let runtime = Arc::new(VoiceRuntime::new(
                Arc::clone(&assistant),
                Arc::new(CpalRecorder::new()),
                Arc::new(WhisperCli::new(
                    voice_dir.join("whisper-cli.exe"),
                    voice_dir.join("ggml-base.en.bin"),
                    RECOGNIZER_TIMEOUT,
                )),
                CancelToken::new(),
                std::env::temp_dir(),
                move || show_window(&show_handle),
                move || window::is_seen(&seen_handle),
            ));
            let (keys, key_events) = mpsc::channel();
            spawn_voice_thread(app.handle().clone(), Arc::clone(&runtime), key_events)?;

            app.manage(assistant);
            app.manage(runtime);
            app.manage(VoiceKeys(keys));

            // Registered last: the push-to-talk handler needs the voice runtime in place.
            if let Err(message) = shortcut::register_at_startup(
                app.handle(),
                &snapshot.settings.shortcut,
                &snapshot.settings.push_to_talk,
            ) {
                eprintln!("aurion: {message}");
                add_warning(&mut snapshot, message);
            }
            app.manage(commands::SettingsPath(settings_path));
            app.manage(commands::ActiveSettings(std::sync::Mutex::new(snapshot)));
            Ok(())
        })
        // Closing the window hides it to the tray; "Quit" in the tray menu exits.
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    window::hide_main(window.app_handle());
                }
                // Minimizing (the button, Win+D) hides the window just as well.
                WindowEvent::Resized(_) if window.is_minimized().unwrap_or(false) => {
                    window::stop_mic(window.app_handle());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building AURION");

    app.run(|app, event| {
        // Quitting (tray Quit included) never leaves the microphone or the recognizer running.
        if let RunEvent::Exit = event {
            if let Some(runtime) = app.try_state::<Arc<VoiceRuntime>>() {
                // Also waits (briefly) for the recognizer to be killed and the WAV removed.
                runtime.shutdown(QUIT_WAIT);
            }
        }
    });
}

/// Push-to-talk events are handled one at a time, in order, off the UI thread: opening the
/// microphone can take a moment and must not block the window.
fn spawn_voice_thread(
    app: AppHandle,
    runtime: Arc<VoiceRuntime>,
    keys: Receiver<VoiceKey>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("aurion-voice".into())
        .spawn(move || {
            for key in keys {
                match key {
                    VoiceKey::Press => {
                        if let Some(result) = runtime.on_press() {
                            send_event(&app, &AssistantEvent::Finished { result });
                        }
                    }
                    VoiceKey::Release => {
                        // The transcription runs on its own thread; it reports through the
                        // assistant's events.
                        let _ = runtime.on_release();
                    }
                }
            }
        })
        .map(|_| ())
}

/// Bring the window up while listening, so the microphone is never on unseen.
fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        // Best effort: Windows may refuse to hand over the foreground. Without focus, Esc
        // would go to the previous app.
        let _ = window.set_focus();
    }
}

fn send_event(app: &AppHandle, event: &AssistantEvent) {
    if let Err(err) = app.emit(commands::EVENT_NAME, event) {
        eprintln!("aurion: could not send event to the UI: {err}");
    }
}

fn add_warning(snapshot: &mut SettingsSnapshot, message: String) {
    snapshot.warning = Some(match snapshot.warning.take() {
        Some(existing) => format!("{existing} {message}"),
        None => message,
    });
}
