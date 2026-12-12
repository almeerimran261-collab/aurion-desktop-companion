//! Which engine reads replies aloud: the offline natural voice when its files are installed and
//! load, otherwise the Windows voice. The natural voice loads in the background, so start-up
//! never waits for it; until it is ready (or when it fails) the Windows voice speaks.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use contracts::{NaturalVoice, VoiceEngine, VoiceStatus};
use voice::{KokoroTts, TtsEngine, VoiceError};

/// What the Preview button says.
pub const PREVIEW_LINE: &str = "Hi, I'm Milo. This is how I sound.";

/// Shown while the natural voice is still loading. Starts with "Loading": the UI checks that
/// prefix to keep asking until loading is over.
pub const LOADING_DETAIL: &str =
    "Loading the natural voice. The Windows voice speaks until it is ready.";

/// Shown while the natural voice is still loading and the Windows voice could not start.
pub const LOADING_SILENT_DETAIL: &str =
    "Loading the natural voice. Replies are silent until it is ready, because the Windows voice couldn't start.";

/// Run `load` and install what it returns. A panic anywhere in loading or installing still
/// ends with a status that is not "Loading", and the Windows voice keeps speaking.
pub fn load_natural(
    speaker: &Speaker,
    load: impl FnOnce() -> (Option<Arc<dyn NaturalEngine>>, VoiceStatus),
) {
    let loaded = catch_unwind(AssertUnwindSafe(|| {
        let (engine, status) = load();
        speaker.install(engine, status);
    }));
    if loaded.is_err() {
        eprintln!("milo: loading the natural voice failed unexpectedly");
        speaker.install(
            None,
            VoiceStatus {
                engine: VoiceEngine::System,
                detail: "The natural voice couldn't be loaded (unexpected error). Using the Windows voice."
                    .into(),
            },
        );
    }
}

/// The file written in the voice folder (next to `kokoro\`) while the natural voice loads.
/// `tools\fetch-voice.ps1` deletes it after a successful install; keep the names in step.
pub const LOAD_MARKER: &str = "kokoro-loading.marker";

/// Guards against a voice install that kills Milo while loading. The native engine may abort
/// the whole process on a damaged or unusual model, which no panic handler can catch, and Milo
/// would then die at every start. So a marker file is written just before the native load and
/// deleted when the load returns (with the voice or with an ordinary error, or by a panic). A
/// marker found at start means the last load never returned: the natural voice is skipped.
pub struct LoadMarker {
    path: PathBuf,
    /// True while the marker on disk is the one this run wrote (only that one may be removed).
    ours: AtomicBool,
}

impl LoadMarker {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            ours: AtomicBool::new(false),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Removes the marker if this run wrote it. Called when the load returns, and when Milo
    /// quits (a quit during the load is not a crash, so it must not turn the voice off). A
    /// marker left by an earlier run stays.
    pub fn clear(&self) {
        if self.ours.swap(false, Ordering::SeqCst) {
            if let Err(err) = std::fs::remove_file(&self.path) {
                if err.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("milo: could not remove {}: {err}", self.path.display());
                }
            }
        }
    }

    fn write(&self) -> std::io::Result<()> {
        std::fs::write(
            &self.path,
            "Milo is loading the natural voice. If this file is still here when Milo starts, the last load did not finish, so Milo uses the Windows voice. Run tools\\fetch-voice.ps1 again, or delete this file, to try the natural voice again.\r\n",
        )?;
        self.ours.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// Clears the marker when dropped, so a panic in the load clears it too.
struct ClearOnDrop<'a>(&'a LoadMarker);

impl Drop for ClearOnDrop<'_> {
    fn drop(&mut self) {
        self.0.clear();
    }
}

/// What Settings shows when the last load never finished.
fn unfinished_detail(marker: &Path) -> String {
    format!(
        "The natural voice didn't finish loading last time (Milo was closed or stopped while it loaded), so Milo is using the Windows voice. To try again, run tools\\fetch-voice.ps1 again, or delete {} and restart Milo.",
        marker.display()
    )
}

/// Decide which engine to use. `files` is the result of checking the voice folder (its error
/// names what is missing); `load` is only called when the files are all there and `marker`
/// shows no unfinished earlier load.
pub fn pick_engine<T>(
    files: Result<(), String>,
    marker: &LoadMarker,
    load: impl FnOnce() -> Result<T, VoiceError>,
) -> (Option<T>, VoiceStatus) {
    let system = |detail: String| VoiceStatus {
        engine: VoiceEngine::System,
        detail,
    };
    if let Err(missing) = files {
        return (None, system(format!("{missing} Using the Windows voice.")));
    }
    if marker.path().exists() {
        return (None, system(unfinished_detail(marker.path())));
    }
    // Without a marker the load still goes ahead: the files passed every check, and a voice
    // folder that can't be written to is no reason to lose the natural voice.
    if let Err(err) = marker.write() {
        eprintln!("milo: could not write {}: {err}", marker.path().display());
    }
    let loaded = {
        let _clear = ClearOnDrop(marker);
        load()
    };
    match loaded {
        Ok(engine) => (
            Some(engine),
            VoiceStatus {
                engine: VoiceEngine::Natural,
                detail: "Using the natural voice.".into(),
            },
        ),
        Err(err) => (
            None,
            system(format!(
                "The natural voice couldn't be loaded ({err}). Using the Windows voice."
            )),
        ),
    }
}

/// A natural voice engine: speaks, and can change speaker.
pub trait NaturalEngine: TtsEngine {
    fn set_voice(&self, speaker: i32) -> Result<(), VoiceError>;
}

impl NaturalEngine for KokoroTts {
    fn set_voice(&self, speaker: i32) -> Result<(), VoiceError> {
        KokoroTts::set_voice(self, speaker)
    }
}

struct State {
    natural: Option<Arc<dyn NaturalEngine>>,
    /// The saved voice; applied to the natural engine when it arrives.
    voice: NaturalVoice,
    status: VoiceStatus,
    /// Bumped by every `stop`; a `speak` that sees it change before reaching an engine stays
    /// silent, so a stop issued after `speak` was entered always wins.
    generation: u64,
}

struct Inner {
    system: Option<Box<dyn TtsEngine>>,
    state: Mutex<State>,
}

/// The speaker handed to the assistant. Speaks with the natural engine once it is installed,
/// otherwise with the Windows voice. Cheap to clone; clones share the same engines.
#[derive(Clone)]
pub struct Speaker(Arc<Inner>);

impl Speaker {
    /// Starts with the Windows voice (if it could be opened) while the natural one loads.
    pub fn new(system: Option<Box<dyn TtsEngine>>, voice: NaturalVoice) -> Self {
        let loading = if system.is_some() {
            LOADING_DETAIL
        } else {
            LOADING_SILENT_DETAIL
        };
        Self(Arc::new(Inner {
            system,
            state: Mutex::new(State {
                natural: None,
                voice,
                status: VoiceStatus {
                    engine: VoiceEngine::System,
                    detail: loading.into(),
                },
                generation: 0,
            }),
        }))
    }

    /// The Preview button: stop whatever is being said, then say only `PREVIEW_LINE` with the
    /// engine and voice in use. Blocks until it ends or is stopped.
    pub fn preview(&self) -> Result<(), VoiceError> {
        self.stop();
        self.speak(PREVIEW_LINE)
    }

    /// The saved voice; the loader uses it so a change made while loading is not lost.
    pub fn voice(&self) -> NaturalVoice {
        self.state().voice
    }

    /// Puts the outcome of loading in place: the natural engine (set to the saved voice) or
    /// none, and the status Settings shows.
    pub fn install(&self, natural: Option<Arc<dyn NaturalEngine>>, mut status: VoiceStatus) {
        let mut state = self.state();
        let natural = natural.and_then(|engine| match engine.set_voice(state.voice.speaker_id()) {
            Ok(()) => Some(engine),
            Err(err) => {
                status = VoiceStatus {
                    engine: VoiceEngine::System,
                    detail: format!(
                        "The natural voice couldn't use the chosen voice ({err}). Using the Windows voice."
                    ),
                };
                None
            }
        });
        if natural.is_none() && self.0.system.is_none() {
            status.detail = format!("{} The Windows voice is unavailable too.", status.detail);
        }
        state.natural = natural;
        state.status = status;
    }

    /// Use `voice` from now on. Kept even when the natural engine is not loaded yet.
    pub fn set_voice(&self, voice: NaturalVoice) -> Result<(), String> {
        let mut state = self.state();
        state.voice = voice;
        match &state.natural {
            Some(engine) => engine
                .set_voice(voice.speaker_id())
                .map_err(|err| err.to_string()),
            None => Ok(()),
        }
    }

    /// Which engine is in use, and why.
    pub fn status(&self) -> VoiceStatus {
        self.state().status.clone()
    }

    /// `speak`, with `between` run after the engine was chosen and before it is reached (tests
    /// use it to land a `stop` in that gap).
    fn speak_with_hook(&self, text: &str, between: impl FnOnce()) -> Result<(), VoiceError> {
        let (generation, natural) = {
            let state = self.state();
            (state.generation, state.natural.clone())
        };
        between();
        // Only one voice at a time: speech still going on the other engine (from before the
        // natural voice took over) is stopped.
        if natural.is_some() {
            if let Some(system) = &self.0.system {
                system.stop();
            }
        }
        // A stop since this `speak` was entered: the engine would not remember it, so stay
        // silent. No lock is held while speaking, so `stop` and a swap never wait for speech.
        if self.state().generation != generation {
            return Ok(());
        }
        if let Some(natural) = natural {
            return natural.speak(text);
        }
        match &self.0.system {
            Some(system) => system.speak(text),
            None => Err(VoiceError::Speech(
                "Spoken replies are unavailable: no voice could be opened.".into(),
            )),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl TtsEngine for Speaker {
    fn speak(&self, text: &str) -> Result<(), VoiceError> {
        self.speak_with_hook(text, || {})
    }

    /// Stops both engines, so speech that began on the Windows voice just before the natural
    /// one took over is stopped too.
    fn stop(&self) {
        let natural = {
            let mut state = self.state();
            state.generation = state.generation.wrapping_add(1);
            state.natural.clone()
        };
        if let Some(natural) = natural {
            natural.stop();
        }
        if let Some(system) = &self.0.system {
            system.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use contracts::{NaturalVoice, VoiceEngine, VoiceStatus};
    use voice::{TtsEngine, VoiceError};

    use super::{
        load_natural, pick_engine, LoadMarker, NaturalEngine, Speaker, LOADING_DETAIL,
        LOADING_SILENT_DETAIL, LOAD_MARKER, PREVIEW_LINE,
    };

    /// A marker in a fresh temporary folder (no file there yet).
    fn marker() -> (tempfile::TempDir, LoadMarker) {
        let dir = tempfile::tempdir().unwrap();
        let marker = LoadMarker::new(dir.path().join(LOAD_MARKER));
        (dir, marker)
    }

    #[derive(Default)]
    struct Fake {
        spoken: Mutex<Vec<String>>,
        stops: AtomicUsize,
        voices: Mutex<Vec<i32>>,
        refuse_voice: bool,
    }

    impl TtsEngine for Fake {
        fn speak(&self, text: &str) -> Result<(), VoiceError> {
            self.spoken.lock().unwrap().push(text.to_owned());
            Ok(())
        }
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl NaturalEngine for Fake {
        fn set_voice(&self, speaker: i32) -> Result<(), VoiceError> {
            if self.refuse_voice {
                return Err(VoiceError::Speech("no such voice".into()));
            }
            self.voices.lock().unwrap().push(speaker);
            Ok(())
        }
    }

    /// A `TtsEngine` box that shares its `Fake` with the test.
    struct Shared(Arc<Fake>);

    impl TtsEngine for Shared {
        fn speak(&self, text: &str) -> Result<(), VoiceError> {
            self.0.speak(text)
        }
        fn stop(&self) {
            self.0.stop()
        }
    }

    fn natural_ok() -> VoiceStatus {
        VoiceStatus {
            engine: VoiceEngine::Natural,
            detail: "Using the natural voice.".into(),
        }
    }

    fn spoken(fake: &Fake) -> Vec<String> {
        fake.spoken.lock().unwrap().clone()
    }

    #[test]
    fn missing_files_pick_the_windows_voice_and_name_the_files_without_loading() {
        let missing =
            "The natural voice files are missing from D:\\voice\\kokoro: voices.bin, tokens.txt.";

        let (_dir, marker) = marker();
        let (engine, status) = pick_engine::<()>(Err(missing.into()), &marker, || {
            panic!("nothing is loaded when files are missing")
        });

        assert!(!marker.path().exists(), "no marker without a load");
        assert!(engine.is_none());
        assert_eq!(status.engine, VoiceEngine::System);
        assert!(
            status.detail.contains("voices.bin, tokens.txt"),
            "{}",
            status.detail
        );
        assert!(status.detail.contains("Windows voice"), "{}", status.detail);
    }

    #[test]
    fn a_load_error_picks_the_windows_voice_and_says_why() {
        let (_dir, marker) = marker();
        let (engine, status) = pick_engine::<()>(Ok(()), &marker, || {
            assert!(
                marker.path().exists(),
                "the marker is written before the load"
            );
            Err(VoiceError::Speech("the model could not be loaded".into()))
        });

        assert!(
            !marker.path().exists(),
            "an ordinary error removes the marker"
        );
        assert!(engine.is_none());
        assert_eq!(status.engine, VoiceEngine::System);
        assert!(
            status.detail.contains("the model could not be loaded"),
            "{}",
            status.detail
        );
        assert!(status.detail.contains("Windows voice"), "{}", status.detail);
    }

    #[test]
    fn files_that_load_pick_the_natural_voice() {
        let (_dir, marker) = marker();
        let (engine, status) = pick_engine(Ok(()), &marker, || {
            assert!(
                marker.path().exists(),
                "the marker is written before the load"
            );
            Ok(7)
        });

        assert_eq!(engine, Some(7));
        assert_eq!(status, natural_ok());
        assert!(
            !marker.path().exists(),
            "a finished load removes the marker"
        );
    }

    #[test]
    fn a_marker_left_by_an_unfinished_load_keeps_the_windows_voice_and_says_how_to_retry() {
        let (_dir, marker) = marker();
        std::fs::write(marker.path(), "left over").unwrap();

        let (engine, status) = pick_engine::<()>(Ok(()), &marker, || {
            panic!("a load that never finished is not tried again")
        });

        assert!(engine.is_none());
        assert_eq!(status.engine, VoiceEngine::System);
        let detail = &status.detail;
        assert!(!detail.starts_with("Loading"), "{detail}");
        assert!(detail.contains("didn't finish loading"), "{detail}");
        assert!(detail.contains("Windows voice"), "{detail}");
        assert!(detail.contains("tools\\fetch-voice.ps1"), "{detail}");
        assert!(
            detail.contains(&marker.path().display().to_string()),
            "{detail}"
        );
        assert!(
            marker.path().exists(),
            "the marker stays until the user acts"
        );
    }

    #[test]
    fn deleting_the_marker_lets_the_next_start_try_again() {
        let (_dir, left_over) = marker();
        std::fs::write(left_over.path(), "left over").unwrap();
        let (skipped, _) = pick_engine::<i32>(Ok(()), &left_over, || panic!("skipped"));
        assert!(skipped.is_none());

        std::fs::remove_file(left_over.path()).unwrap();
        let next_start = LoadMarker::new(left_over.path().to_path_buf());
        let (engine, status) = pick_engine(Ok(()), &next_start, || Ok(7));

        assert_eq!(engine, Some(7));
        assert_eq!(status, natural_ok());
    }

    #[test]
    fn a_panic_in_the_load_removes_the_marker() {
        let (_dir, marker) = marker();

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pick_engine::<()>(Ok(()), &marker, || panic!("boom in the loader"))
        }));

        assert!(result.is_err());
        assert!(!marker.path().exists(), "a panic is an ordinary failure");
    }

    #[test]
    fn quitting_during_the_load_removes_the_marker_so_the_voice_is_not_disabled() {
        let (_dir, marker) = marker();

        // `clear` is what quitting Milo calls; here it lands while the load is still running.
        let (engine, _) = pick_engine(Ok(()), &marker, || {
            marker.clear();
            Ok(7)
        });

        assert_eq!(engine, Some(7));
        assert!(!marker.path().exists());
    }

    #[test]
    fn quitting_never_removes_a_marker_left_by_an_earlier_run() {
        let (_dir, marker) = marker();
        std::fs::write(marker.path(), "left over").unwrap();
        let _ = pick_engine::<()>(Ok(()), &marker, || panic!("skipped"));

        marker.clear();

        assert!(
            marker.path().exists(),
            "an earlier crash must not be forgotten"
        );
    }

    #[test]
    fn the_windows_voice_speaks_until_the_natural_one_is_installed() {
        let system = Arc::new(Fake::default());
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);
        assert_eq!(speaker.status().engine, VoiceEngine::System);
        assert_eq!(speaker.status().detail, LOADING_DETAIL);

        speaker.speak("one").unwrap();
        speaker.install(Some(natural.clone()), natural_ok());
        speaker.speak("two").unwrap();

        assert_eq!(spoken(&system), ["one"]);
        assert_eq!(spoken(&natural), ["two"]);
        assert_eq!(speaker.status(), natural_ok());
    }

    #[test]
    fn a_failed_load_keeps_the_windows_voice_and_its_reason() {
        let system = Arc::new(Fake::default());
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);
        let (_dir, marker) = marker();
        let (_, status) = pick_engine::<Arc<dyn NaturalEngine>>(
            Err("Files missing.".into()),
            &marker,
            || unreachable!(),
        );

        speaker.install(None, status.clone());
        speaker.speak("hello").unwrap();

        assert_eq!(spoken(&system), ["hello"]);
        assert_eq!(speaker.status(), status);
    }

    #[test]
    fn a_voice_chosen_while_loading_is_applied_when_the_engine_arrives() {
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(None, NaturalVoice::Heart);

        speaker.set_voice(NaturalVoice::Emma).unwrap();
        speaker.install(Some(natural.clone()), natural_ok());

        assert_eq!(speaker.voice(), NaturalVoice::Emma);
        assert_eq!(*natural.voices.lock().unwrap(), [21]);
    }

    #[test]
    fn a_voice_change_reaches_the_loaded_engine_at_once() {
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(None, NaturalVoice::Heart);
        speaker.install(Some(natural.clone()), natural_ok());

        speaker.set_voice(NaturalVoice::Adam).unwrap();

        assert_eq!(*natural.voices.lock().unwrap(), [3, 11]);
    }

    #[test]
    fn a_refused_voice_change_is_reported() {
        let natural = Arc::new(Fake {
            refuse_voice: true,
            ..Fake::default()
        });
        let speaker = Speaker::new(None, NaturalVoice::Heart);
        speaker.0.state.lock().unwrap().natural = Some(natural);

        let error = speaker.set_voice(NaturalVoice::Adam).unwrap_err();

        assert!(error.contains("no such voice"), "{error}");
    }

    #[test]
    fn an_engine_that_refuses_the_saved_voice_is_not_used() {
        let system = Arc::new(Fake::default());
        let natural = Arc::new(Fake {
            refuse_voice: true,
            ..Fake::default()
        });
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);

        speaker.install(Some(natural.clone()), natural_ok());
        speaker.speak("hi").unwrap();

        assert_eq!(speaker.status().engine, VoiceEngine::System);
        assert!(speaker.status().detail.contains("no such voice"));
        assert_eq!(spoken(&system), ["hi"]);
        assert!(spoken(&natural).is_empty());
    }

    #[test]
    fn stop_reaches_both_engines() {
        let system = Arc::new(Fake::default());
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);
        speaker.stop();
        assert_eq!(system.stops.load(Ordering::SeqCst), 1);

        speaker.install(Some(natural.clone()), natural_ok());
        speaker.stop();

        assert_eq!(system.stops.load(Ordering::SeqCst), 2);
        assert_eq!(natural.stops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn with_no_voice_at_all_speaking_fails_and_the_status_says_so() {
        let speaker = Speaker::new(None, NaturalVoice::Heart);
        assert!(speaker.speak("hi").is_err());
        speaker.stop();

        speaker.install(
            None,
            VoiceStatus {
                engine: VoiceEngine::System,
                detail: "Files missing.".into(),
            },
        );

        assert!(speaker
            .status()
            .detail
            .contains("Windows voice is unavailable"));
    }

    #[test]
    fn a_stop_after_speak_was_entered_wins_even_before_the_engine_is_reached() {
        let system = Arc::new(Fake::default());
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);

        speaker.speak_with_hook("early", || speaker.stop()).unwrap();
        speaker.install(Some(natural.clone()), natural_ok());
        speaker.speak_with_hook("late", || speaker.stop()).unwrap();

        assert!(spoken(&system).is_empty());
        assert!(spoken(&natural).is_empty());
        // A stop before speak was entered is not remembered.
        speaker.speak("next").unwrap();
        assert_eq!(spoken(&natural), ["next"]);
    }

    #[test]
    fn speaking_stops_the_other_engine_so_two_voices_never_overlap() {
        let system = Arc::new(Fake::default());
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);
        speaker.install(Some(natural.clone()), natural_ok());

        speaker.speak("hello").unwrap();

        assert_eq!(system.stops.load(Ordering::SeqCst), 1);
        assert_eq!(natural.stops.load(Ordering::SeqCst), 0);
        assert_eq!(spoken(&natural), ["hello"]);
    }

    #[test]
    fn the_loading_status_is_truthful_about_the_windows_voice() {
        let with_windows = Speaker::new(Some(Box::new(Fake::default())), NaturalVoice::Heart);
        let without = Speaker::new(None, NaturalVoice::Heart);

        assert_eq!(with_windows.status().detail, LOADING_DETAIL);
        assert_eq!(without.status().detail, LOADING_SILENT_DETAIL);
        assert!(LOADING_DETAIL.starts_with("Loading"));
        assert!(LOADING_SILENT_DETAIL.starts_with("Loading"));
        assert!(!LOADING_SILENT_DETAIL.contains("Windows voice speaks"));
        assert!(LOADING_SILENT_DETAIL.contains("silent"));
    }

    #[test]
    fn a_panic_while_loading_falls_back_to_the_windows_voice_and_says_so() {
        let system = Arc::new(Fake::default());
        let speaker = Speaker::new(Some(Box::new(Shared(system.clone()))), NaturalVoice::Heart);

        load_natural(&speaker, || panic!("boom inside the loader"));

        let status = speaker.status();
        assert_eq!(status.engine, VoiceEngine::System);
        assert!(!status.detail.starts_with("Loading"), "{}", status.detail);
        assert!(
            status.detail.contains("unexpected error"),
            "{}",
            status.detail
        );
        speaker.speak("still talks").unwrap();
        assert_eq!(spoken(&system), ["still talks"]);
    }

    #[test]
    fn the_loader_installs_what_it_loaded() {
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(None, NaturalVoice::Adam);
        let engine: Arc<dyn NaturalEngine> = natural.clone();

        load_natural(&speaker, move || (Some(engine), natural_ok()));

        assert_eq!(speaker.status(), natural_ok());
        assert_eq!(*natural.voices.lock().unwrap(), [11]);
    }

    #[test]
    fn preview_stops_current_speech_then_says_only_the_fixed_line() {
        let natural = Arc::new(Fake::default());
        let speaker = Speaker::new(None, NaturalVoice::Heart);
        speaker.install(Some(natural.clone()), natural_ok());

        speaker.preview().unwrap();

        assert_eq!(natural.stops.load(Ordering::SeqCst), 1);
        assert_eq!(spoken(&natural), [PREVIEW_LINE]);
        assert_eq!(PREVIEW_LINE, "Hi, I'm Milo. This is how I sound.");
    }
}
