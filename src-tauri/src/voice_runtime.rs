//! Push-to-talk glue: the key press opens the microphone, the release turns the recording
//! into text and hands it to the assistant as a voice command.
//!
//! The microphone is only on while the key is held. A watchdog releases the key by itself
//! shortly after the recording cap, so a release lost while the window hid can never leave
//! the microphone on. Audio is never kept: the temporary WAV is deleted on every path.
//!
//! `Assistant::submit_voice` and `fail_listening` act on whatever listen is current, so every
//! press and every cancel starts a new session here. A transcription that belongs to an
//! older session is dropped without calling the assistant at all.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aurion_core::Assistant;
use contracts::ActionResult;
use voice::{
    clean_transcript, to_whisper_samples, write_wav, CancelToken, Recorder, Recording, SttEngine,
    VoiceError, MAX_RECORDING_SECONDS,
};

const HEARD_NOTHING: &str = "I didn't hear anything.";
const RECOGNIZER_CRASHED: &str = "Speech recognition stopped unexpectedly.";

type ShowWindow = Box<dyn Fn() + Send + Sync>;

/// Turns push-to-talk key events into voice commands. Cheap to share: all methods take `&self`.
pub struct VoiceRuntime {
    shared: Arc<Shared>,
}

struct Shared {
    assistant: Arc<Assistant>,
    recorder: Arc<dyn Recorder>,
    stt: Arc<dyn SttEngine>,
    cancel: CancelToken,
    temp_dir: PathBuf,
    show: ShowWindow,
    auto_release_after: Duration,
    session: Mutex<Session>,
    /// Wakes a waiting watchdog when its session ends early.
    changed: Condvar,
    wav_counter: AtomicU64,
}

#[derive(Default)]
struct Session {
    /// Bumped on every new press and every cancel. Work started under an older value is
    /// stale and must not reach the assistant.
    generation: u64,
    /// True between a press that opened the microphone and its release (or cancel).
    recording: bool,
    /// The WAV of the transcription in flight, so a cancel can delete it.
    wav: Option<PathBuf>,
}

impl VoiceRuntime {
    /// A runtime whose watchdog releases the key one second after the recording cap.
    pub fn new(
        assistant: Arc<Assistant>,
        recorder: Arc<dyn Recorder>,
        stt: Arc<dyn SttEngine>,
        cancel: CancelToken,
        temp_dir: PathBuf,
        show: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::with_auto_release(
            assistant,
            recorder,
            stt,
            cancel,
            temp_dir,
            show,
            Duration::from_secs(u64::from(MAX_RECORDING_SECONDS) + 1),
        )
    }

    /// Same as `new`, with the watchdog delay given explicitly (tests use a short one).
    pub fn with_auto_release(
        assistant: Arc<Assistant>,
        recorder: Arc<dyn Recorder>,
        stt: Arc<dyn SttEngine>,
        cancel: CancelToken,
        temp_dir: PathBuf,
        show: impl Fn() + Send + Sync + 'static,
        auto_release_after: Duration,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                assistant,
                recorder,
                stt,
                cancel,
                temp_dir,
                show: Box::new(show),
                auto_release_after,
                session: Mutex::new(Session::default()),
                changed: Condvar::new(),
                wav_counter: AtomicU64::new(0),
            }),
        }
    }

    /// The push-to-talk key went down. Shows the window and opens the microphone.
    ///
    /// Returns `Some(Failed)` when listening could not start (busy, no microphone); the
    /// caller shows it. A repeated press while recording (key auto-repeat) does nothing.
    pub fn on_press(&self) -> Option<ActionResult> {
        Shared::on_press(&self.shared)
    }

    /// The push-to-talk key came up. Closes the microphone and starts transcribing on a
    /// worker thread, whose handle is returned. `None` when nothing was being recorded.
    pub fn on_release(&self) -> Option<JoinHandle<()>> {
        Shared::on_release(&self.shared)
    }

    /// Stop listening: close the microphone, throw the audio away, stop the recognizer and
    /// delete any temporary WAV. Whatever was in flight is dropped. Does not change the
    /// assistant's state; the caller also calls `Assistant::cancel`.
    pub fn on_cancel(&self) {
        let shared = &self.shared;
        let mut session = shared.lock();
        session.generation += 1;
        session.recording = false;
        shared.recorder.cancel();
        shared.cancel.cancel();
        if let Some(wav) = session.wav.take() {
            remove_wav(&wav);
        }
        shared.changed.notify_all();
    }
}

impl Shared {
    fn on_press(this: &Arc<Self>) -> Option<ActionResult> {
        (this.show)();
        // The session lock is held across start_listening and recorder.start so a cancel
        // can't slip in between and leave the microphone open.
        let mut session = this.lock();
        if session.recording {
            return None;
        }
        if let Err(reason) = this.assistant.start_listening() {
            return Some(ActionResult::Failed { reason });
        }
        session.generation += 1;
        let generation = session.generation;
        // A newer press supersedes any transcription still running.
        this.cancel.cancel();
        if let Some(wav) = session.wav.take() {
            remove_wav(&wav);
        }
        this.changed.notify_all();

        if let Err(err) = this.recorder.start() {
            // Clear any half-open session so the next start begins clean.
            this.recorder.cancel();
            return Some(this.assistant.fail_listening(&err.to_string()));
        }
        session.recording = true;
        drop(session);

        let watchdog = Arc::clone(this);
        std::thread::spawn(move || watchdog.auto_release(generation));
        None
    }

    /// Release the key by itself if the session is still recording after the delay.
    fn auto_release(self: Arc<Self>, generation: u64) {
        let deadline = Instant::now() + self.auto_release_after;
        let mut session = self.lock();
        loop {
            if session.generation != generation || !session.recording {
                return;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            session = self
                .changed
                .wait_timeout(session, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        drop(session);
        if let Some(worker) = Shared::on_release(&self) {
            let _ = worker.join();
        }
    }

    fn on_release(this: &Arc<Self>) -> Option<JoinHandle<()>> {
        let mut session = this.lock();
        if !session.recording {
            return None;
        }
        session.recording = false;
        this.changed.notify_all();
        let recording = match this.recorder.stop() {
            Ok(recording) => recording,
            Err(err) => {
                // Still under the session lock, so this can only fail the current listen.
                this.assistant.fail_listening(&err.to_string());
                return None;
            }
        };
        let generation = session.generation;
        let wav = this.next_wav_path();
        session.wav = Some(wav.clone());
        this.cancel.reset();
        drop(session);

        let worker = Arc::clone(this);
        Some(std::thread::spawn(move || {
            worker.transcribe(generation, wav, recording)
        }))
    }

    fn transcribe(&self, generation: u64, wav: PathBuf, recording: Recording) {
        let outcome = {
            // Deleted when this block ends, whatever happens inside it (panics included).
            let _temp = TempWav(&wav);
            let samples = to_whisper_samples(&recording);
            if samples.is_empty() {
                Err(VoiceError::Transcription(HEARD_NOTHING.into()))
            } else if let Err(err) = write_wav(&wav, &samples) {
                Err(err)
            } else if !self.is_current(generation) {
                return;
            } else {
                catch_unwind(AssertUnwindSafe(|| self.stt.transcribe(&wav, &self.cancel)))
                    .unwrap_or_else(|_| Err(VoiceError::Transcription(RECOGNIZER_CRASHED.into())))
            }
        };
        self.forget_wav(generation);

        match outcome {
            Err(VoiceError::Cancelled) => {}
            Err(err) => self.fail_if_current(generation, &err.to_string()),
            Ok(raw) => match clean_transcript(&raw) {
                None => self.fail_if_current(generation, HEARD_NOTHING),
                Some(text) => {
                    if self.is_current(generation) {
                        self.assistant.submit_voice(&text);
                    }
                }
            },
        }
    }

    fn fail_if_current(&self, generation: u64, reason: &str) {
        // Held across the call: fail_listening is quick and this keeps a new press out.
        let session = self.lock();
        if session.generation == generation {
            self.assistant.fail_listening(reason);
        }
    }

    fn is_current(&self, generation: u64) -> bool {
        self.lock().generation == generation
    }

    fn forget_wav(&self, generation: u64) {
        let mut session = self.lock();
        if session.generation == generation {
            session.wav = None;
        }
    }

    /// A fresh name in the temp folder; never derived from anything the user said.
    fn next_wav_path(&self) -> PathBuf {
        let n = self.wav_counter.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        self.temp_dir.join(format!(
            "aurion-voice-{}-{nanos}-{n}.wav",
            std::process::id()
        ))
    }

    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Deletes the temporary WAV when dropped.
struct TempWav<'a>(&'a Path);

impl Drop for TempWav<'_> {
    fn drop(&mut self) {
        remove_wav(self.0);
    }
}

fn remove_wav(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => eprintln!("aurion: could not delete a temporary recording: {err}"),
    }
}
