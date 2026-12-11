//! Which engine reads replies aloud: the offline natural voice when its files are installed and
//! load, otherwise the Windows voice. The natural voice loads in the background, so start-up
//! never waits for it; until it is ready (or when it fails) the Windows voice speaks.

use std::sync::{Arc, Mutex, MutexGuard};

use contracts::{NaturalVoice, VoiceEngine, VoiceStatus};
use voice::{KokoroTts, TtsEngine, VoiceError};

/// What the Preview button says.
pub const PREVIEW_LINE: &str = "Hi, I'm Milo. This is how I sound.";

/// Shown while the natural voice is still loading.
pub const LOADING_DETAIL: &str =
    "Loading the natural voice. The Windows voice speaks until it is ready.";

/// Decide which engine to use. `files` is the result of checking the voice folder (its error
/// names what is missing); `load` is only called when the files are all there.
pub fn pick_engine<T>(
    files: Result<(), String>,
    load: impl FnOnce() -> Result<T, VoiceError>,
) -> (Option<T>, VoiceStatus) {
    let system = |detail: String| VoiceStatus {
        engine: VoiceEngine::System,
        detail,
    };
    if let Err(missing) = files {
        return (None, system(format!("{missing} Using the Windows voice.")));
    }
    match load() {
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
        Self(Arc::new(Inner {
            system,
            state: Mutex::new(State {
                natural: None,
                voice,
                status: VoiceStatus {
                    engine: VoiceEngine::System,
                    detail: LOADING_DETAIL.into(),
                },
            }),
        }))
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

    fn natural(&self) -> Option<Arc<dyn NaturalEngine>> {
        self.state().natural.clone()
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
        // No lock is held while speaking, so `stop` and a swap never wait for speech.
        if let Some(natural) = self.natural() {
            return natural.speak(text);
        }
        match &self.0.system {
            Some(system) => system.speak(text),
            None => Err(VoiceError::Speech(
                "Spoken replies are unavailable: no voice could be opened.".into(),
            )),
        }
    }

    /// Stops both engines, so speech that began on the Windows voice just before the natural
    /// one took over is stopped too.
    fn stop(&self) {
        if let Some(natural) = self.natural() {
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

    use super::{pick_engine, NaturalEngine, Speaker, LOADING_DETAIL};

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

        let (engine, status) = pick_engine::<()>(Err(missing.into()), || {
            panic!("nothing is loaded when files are missing")
        });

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
        let (engine, status) = pick_engine::<()>(Ok(()), || {
            Err(VoiceError::Speech("the model could not be loaded".into()))
        });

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
        let (engine, status) = pick_engine(Ok(()), || Ok(7));

        assert_eq!(engine, Some(7));
        assert_eq!(status, natural_ok());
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
        let (_, status) =
            pick_engine::<Arc<dyn NaturalEngine>>(Err("Files missing.".into()), || unreachable!());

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
}
