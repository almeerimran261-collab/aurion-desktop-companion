pub mod autostart;
pub mod commands;
pub mod island;
mod migrate;
pub mod natural_voice;
pub mod shortcut;
mod tray;
pub mod visualizer;
pub mod voice_runtime;
pub mod window;

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use actions::WindowsAdapter;
use contracts::{AssistantEvent, SettingsSnapshot};
use llm::{CredentialStore, Groq};
use milo_core::{Assistant, KnownFolders, CONFIRM_TIMEOUT};
use safety::AuditLog;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use voice::{kokoro_files, CancelToken, CpalRecorder, KokoroTts, SystemTts, TtsEngine, WhisperCli};

use crate::natural_voice::{LoadMarker, NaturalEngine, Speaker};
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
        .manage(visualizer::Requested::default())
        // Keep in step with the command list in build.rs: each window may call only the
        // commands its capability file allows.
        .invoke_handler(tauri::generate_handler![
            commands::submit_command,
            commands::cancel,
            commands::get_settings,
            commands::save_settings,
            commands::hide_window,
            commands::answer_confirmation,
            commands::clear_chat,
            commands::resize_island,
            commands::open_settings,
            commands::has_api_key,
            commands::set_api_key,
            commands::delete_api_key,
            commands::get_voice_status,
            commands::preview_voice,
            commands::get_visualizer_view
        ])
        .setup(|app| {
            // Setup runs on the main thread; the visualizer must never wait on it.
            visualizer::remember_main_thread();
            tray::setup(app)?;

            // Started by Windows: stay in the tray. The summon key, tray click and
            // push-to-talk all show the window as usual.
            let args: Vec<String> = std::env::args().collect();
            if autostart::started_hidden(&args) {
                if let Some(window) = app.get_webview_window("main") {
                    // Not window::hide_main: neither the voice runtime nor the assistant
                    // exists yet, so nothing is recording and nothing has been asked.
                    let _ = window.hide();
                }
            }

            let data_dir = app.path().app_data_dir()?;
            // Before anything reads the data folder: bring over what AURION saved.
            let copied = migrate::copy_old_data(
                &data_dir.with_file_name(migrate::OLD_IDENTIFIER),
                &data_dir,
            );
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
                eprintln!("milo: deleted {swept} leftover temporary recording(s)");
            }
            let mut snapshot = settings::load(&settings_path);
            for problem in [copied, CredentialStore::move_old_key()]
                .into_iter()
                .filter_map(Result::err)
            {
                eprintln!("milo: {problem}");
                add_warning(&mut snapshot, problem);
            }

            let handle = app.handle().clone();
            // One store, so the provider reads what the key commands save.
            let secrets = Arc::new(CredentialStore);
            let window_handle = app.handle().clone();
            let visualizer_handle = app.handle().clone();
            let mut assistant = Assistant::new(
                settings::build_config(&snapshot.settings),
                // Actions run on worker threads (submit and answers on blocking threads,
                // voice on its transcription thread, with no lock held), so `show` may wait
                // there for the window; on the main thread it would not wait.
                Box::new(visualizer::AppAdapter::new(WindowsAdapter, move |view| {
                    visualizer::show(&visualizer_handle, view)
                })),
                AuditLog::new(audit_path),
                Box::new(move |event| {
                    expire_question_later(&handle, &event);
                    send_event(&handle, &event);
                }),
            )
            .with_cloud(Box::new(Groq::new(secrets.clone())), KnownFolders::system())
            .with_window_visible(Box::new(move || window::is_seen(&window_handle)))
            .with_app_lister(Box::new(actions::installed_apps));
            // The Windows voice speaks at once; the natural voice takes over once it has
            // loaded (a few seconds, off this thread). Start-up never waits for it.
            let system = match SystemTts::new() {
                Ok(tts) => Some(Box::new(tts) as Box<dyn TtsEngine>),
                Err(err) => {
                    add_warning(
                        &mut snapshot,
                        format!("The Windows voice is unavailable ({err})."),
                    );
                    None
                }
            };
            let speaker = Speaker::new(system, snapshot.settings.voice);
            let load_marker = Arc::new(LoadMarker::new(voice_dir.join(natural_voice::LOAD_MARKER)));
            load_natural_voice_in_background(
                speaker.clone(),
                voice_dir.join("kokoro"),
                Arc::clone(&load_marker),
            );
            app.manage(load_marker);
            assistant = assistant.with_speaker(Box::new(speaker.clone()));
            assistant.set_speak_replies(snapshot.settings.speak_replies);
            assistant.set_cloud_enabled(snapshot.settings.cloud_enabled);
            let assistant = Arc::new(assistant);
            load_apps_in_background(Arc::clone(&assistant));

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
            app.manage(commands::Secrets(secrets));
            app.manage(speaker);
            app.manage(runtime);
            app.manage(VoiceKeys(keys));

            // Registered last: the push-to-talk handler needs the voice runtime in place.
            if let Err(message) = shortcut::register_at_startup(
                app.handle(),
                &snapshot.settings.shortcut,
                &snapshot.settings.push_to_talk,
            ) {
                eprintln!("milo: {message}");
                add_warning(&mut snapshot, message);
            }
            app.manage(commands::SettingsPath(settings_path));
            app.manage(commands::ActiveSettings(std::sync::Mutex::new(snapshot)));

            // Launching Milo by hand counts as summoning it; an autostart launch stays hidden.
            if !autostart::started_hidden(&args) {
                island::show(app.handle());
            }
            Ok(())
        })
        // Closing the window hides it to the tray; "Quit" in the tray menu exits.
        .on_window_event(|window, event| {
            if !window::is_island_label(window.label()) {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    window::hide_main(window.app_handle());
                }
                // Minimizing (the button, Win+D) hides the window just as well.
                WindowEvent::Resized(_) if window.is_minimized().unwrap_or(false) => {
                    window::minimized(window.app_handle());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Milo");

    app.run(|app, event| {
        // Quitting (tray Quit included) never leaves the microphone or the recognizer running.
        if let RunEvent::Exit = event {
            if let Some(runtime) = app.try_state::<Arc<VoiceRuntime>>() {
                // Also waits (briefly) for the recognizer to be killed and the WAV removed.
                runtime.shutdown(QUIT_WAIT);
            }
            // Quitting while the natural voice loads is not a crash: don't let the marker turn
            // the voice off at the next start.
            if let Some(marker) = app.try_state::<Arc<LoadMarker>>() {
                marker.clear();
            }
        }
    });
}

/// Read the installed-app list ahead of the first command, off the UI thread (the listing
/// sets up COM for its own thread). If no thread can be started, the list is still read when
/// a command first names an app that is not known.
fn load_apps_in_background(assistant: Arc<Assistant>) {
    if let Err(err) = std::thread::Builder::new()
        .name("milo-apps".into())
        .spawn(move || assistant.refresh_apps())
    {
        eprintln!("milo: could not start reading the installed apps: {err}");
    }
}

/// Load the natural voice from `dir` on its own thread and hand it to `speaker`. Until then,
/// and if it is missing or fails to load, the Windows voice speaks and Settings says why.
/// `marker` turns the natural voice off when an earlier load never finished.
fn load_natural_voice_in_background(
    speaker: Speaker,
    dir: std::path::PathBuf,
    marker: Arc<LoadMarker>,
) {
    let loader = speaker.clone();
    let started = std::thread::Builder::new()
        .name("milo-natural-voice".into())
        .spawn(move || {
            // A panic in here still ends with a status that is not "Loading".
            natural_voice::load_natural(&loader, || {
                let files = kokoro_files(&dir).map(|_| ());
                let (engine, status) = natural_voice::pick_engine(files, &marker, || {
                    KokoroTts::new(&dir, loader.voice().speaker_id())
                });
                if let Some(problem) = engine.is_none().then_some(&status.detail) {
                    eprintln!("milo: {problem}");
                }
                (
                    engine.map(|engine| Arc::new(engine) as Arc<dyn NaturalEngine>),
                    status,
                )
            });
        });
    if let Err(err) = started {
        speaker.install(
            None,
            contracts::VoiceStatus {
                engine: contracts::VoiceEngine::System,
                detail: format!(
                    "The natural voice couldn't start loading ({err}). Using the Windows voice."
                ),
            },
        );
    }
}

/// Push-to-talk events are handled one at a time, in order, off the UI thread: opening the
/// microphone can take a moment and must not block the window.
fn spawn_voice_thread(
    app: AppHandle,
    runtime: Arc<VoiceRuntime>,
    keys: Receiver<VoiceKey>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("milo-voice".into())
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
    island::show(app);
}

/// A question does not stay open for ever: after `CONFIRM_TIMEOUT` it is dropped, unless it
/// was already settled.
fn expire_question_later(app: &AppHandle, event: &AssistantEvent) {
    let app = app.clone();
    expire_later(event, CONFIRM_TIMEOUT, move |id| {
        if let Some(assistant) = app.try_state::<Arc<Assistant>>() {
            assistant.expire(id);
        }
    });
}

/// If `event` asks a question, call `expire` with its id after `after`, on a new thread.
/// If no thread can be started, a late Yes is still refused by the assistant.
fn expire_later(
    event: &AssistantEvent,
    after: Duration,
    expire: impl FnOnce(u32) + Send + 'static,
) -> Option<JoinHandle<()>> {
    let AssistantEvent::ConfirmRequested { confirmation } = event else {
        return None;
    };
    let id = confirmation.id;
    std::thread::Builder::new()
        .name("milo-confirm-timeout".into())
        .spawn(move || {
            std::thread::sleep(after);
            expire(id);
        })
        .map_err(|err| eprintln!("milo: could not time the question: {err}"))
        .ok()
}

fn send_event(app: &AppHandle, event: &AssistantEvent) {
    if let Err(err) = app.emit(commands::EVENT_NAME, event) {
        eprintln!("milo: could not send event to the UI: {err}");
    }
}

fn add_warning(snapshot: &mut SettingsSnapshot, message: String) {
    snapshot.warning = Some(match snapshot.warning.take() {
        Some(existing) => format!("{existing} {message}"),
        None => message,
    });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use contracts::{AssistantEvent, AssistantState, Confirmation};

    use super::expire_later;

    /// The island's capability (`main`).
    const ISLAND_CAPABILITY: &str = include_str!("../capabilities/default.json");
    /// The settings window's capability.
    const SETTINGS_CAPABILITY: &str = include_str!("../capabilities/settings.json");
    /// The visualizer window's capability.
    const VISUALIZER_CAPABILITY: &str = include_str!("../capabilities/visualizer.json");
    /// This file, to read the commands registered in `generate_handler!`.
    const LIB_SOURCE: &str = include_str!("lib.rs");
    /// The build script, to read the commands listed in the app manifest.
    const BUILD_SOURCE: &str = include_str!("../build.rs");

    fn json(capability: &str) -> serde_json::Value {
        serde_json::from_str(capability).expect("a capability file is valid JSON")
    }

    fn strings(value: &serde_json::Value, key: &str) -> BTreeSet<String> {
        value[key]
            .as_array()
            .unwrap_or_else(|| panic!("`{key}` is a list"))
            .iter()
            .map(|item| item.as_str().expect("a string").to_owned())
            .collect()
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// The text between the first `open` and the next `]` after it.
    fn list_after<'a>(source: &'a str, open: &str) -> &'a str {
        let start = source.find(open).expect("the list is in the source") + open.len();
        let end = source[start..].find(']').expect("the list is closed") + start;
        &source[start..end]
    }

    /// Every `commands::name` in the `generate_handler!` list.
    fn registered_commands(lib_source: &str) -> BTreeSet<String> {
        list_after(lib_source, "generate_handler![")
            .split("commands::")
            .skip(1)
            .map(|rest| {
                rest.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect()
            })
            .collect()
    }

    /// Every string literal in the app manifest's command list.
    fn manifest_commands(build_source: &str) -> BTreeSet<String> {
        list_after(build_source, ".commands(&[")
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn manifest_lists_every_registered_command() {
        let registered = registered_commands(LIB_SOURCE);
        assert!(!registered.is_empty(), "found no registered commands");
        for command in ["get_voice_status", "preview_voice", "get_visualizer_view"] {
            assert!(registered.contains(command), "{command} is not registered");
        }
        // A command missing from the manifest list needs no permission, so every window could
        // call it. A name only in the manifest is dead. Both sides must match exactly.
        assert_eq!(
            registered,
            manifest_commands(BUILD_SOURCE),
            "generate_handler! in lib.rs and the command list in build.rs differ"
        );
    }

    #[test]
    fn the_island_gets_exactly_its_permissions() {
        let island = json(ISLAND_CAPABILITY);
        assert_eq!(strings(&island, "windows"), set(&["main"]));
        assert_eq!(
            strings(&island, "permissions"),
            set(&[
                "core:default",
                "allow-submit-command",
                "allow-cancel",
                "allow-answer-confirmation",
                "allow-clear-chat",
                "allow-get-settings",
                "allow-hide-window",
                "allow-resize-island",
                "allow-open-settings",
            ])
        );
    }

    #[test]
    fn the_settings_window_gets_exactly_its_permissions() {
        let settings = json(SETTINGS_CAPABILITY);
        assert_eq!(strings(&settings, "windows"), set(&["settings"]));
        assert_eq!(
            strings(&settings, "permissions"),
            set(&[
                "core:default",
                // The Back buttons close the window; core:default does not allow that.
                "core:window:allow-close",
                "allow-get-settings",
                "allow-save-settings",
                "allow-has-api-key",
                "allow-set-api-key",
                "allow-delete-api-key",
                "allow-clear-chat",
                // The voice status line and the Preview button: Settings only, never the island.
                "allow-get-voice-status",
                "allow-preview-voice",
            ])
        );
    }

    #[test]
    fn the_visualizer_window_gets_exactly_its_permissions() {
        let visualizer = json(VISUALIZER_CAPABILITY);
        assert_eq!(strings(&visualizer, "windows"), set(&["visualizer"]));
        assert_eq!(
            strings(&visualizer, "permissions"),
            set(&[
                // It learns its view by listening for one event. Not core:default or
                // core:event:default: it has no reason to emit events to other windows.
                "core:event:allow-listen",
                "core:event:allow-unlisten",
                "allow-get-visualizer-view",
            ])
        );
    }

    #[test]
    fn only_the_visualizer_window_may_read_its_view() {
        for capability in [ISLAND_CAPABILITY, SETTINGS_CAPABILITY] {
            let permissions = strings(&json(capability), "permissions");
            assert!(!permissions.contains("allow-get-visualizer-view"));
        }
    }

    #[test]
    fn a_question_is_expired_by_its_id_after_the_delay() {
        let (tx, rx) = mpsc::channel();
        let asked = AssistantEvent::ConfirmRequested {
            confirmation: Confirmation {
                id: 7,
                question: "Open this website?".into(),
                detail: "https://github.com/".into(),
            },
        };
        let delay = Duration::from_millis(50);
        let started = Instant::now();

        let timer = expire_later(&asked, delay, move |id| tx.send(id).unwrap());

        assert!(timer.is_some());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(7));
        assert!(started.elapsed() >= delay);
    }

    #[test]
    fn other_events_start_no_timer() {
        let event = AssistantEvent::StateChanged {
            state: AssistantState::Confirming,
        };

        let timer = expire_later(&event, Duration::ZERO, |_| panic!("nothing to expire"));

        assert!(timer.is_none());
    }
}
