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
type IsVisible = Box<dyn Fn() -> bool + Send + Sync>;

/// Turns push-to-talk key events into voice commands. Cheap to share: all methods take `&self`.
pub struct VoiceRuntime {
    shared: Arc<Shared>,
}

struct Shared {
    assistant: Arc<Assistant>,
    recorder: Arc<dyn Recorder>,
    stt: Arc<dyn SttEngine>,
    temp_dir: PathBuf,
    show: ShowWindow,
    /// True while the window can be seen (shown and not minimized).
    visible: IsVisible,
    auto_release_after: Duration,
    session: Mutex<Session>,
    /// Wakes a waiting watchdog when its session ends early.
    changed: Condvar,
    wav_counter: AtomicU64,
}

struct Session {
    /// Bumped on every new press and every cancel. Work started under an older value is
    /// stale and must not reach the assistant.
    generation: u64,
    /// True between a press that opened the microphone and its release (or cancel).
    recording: bool,
    /// The WAV of the transcription in flight, so a cancel can delete it.
    wav: Option<PathBuf>,
    /// The cancel token of the transcription in flight. Each transcription gets a fresh one,
    /// so a token a recognizer was told to stop with is never un-cancelled.
    token: CancelToken,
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
        visible: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self::with_auto_release(
            assistant,
            recorder,
            stt,
            cancel,
            temp_dir,
            show,
            visible,
            Duration::from_secs(u64::from(MAX_RECORDING_SECONDS) + 1),
        )
    }

    /// Same as `new`, with the watchdog delay given explicitly (tests use a short one).
    #[allow(clippy::too_many_arguments)]
    pub fn with_auto_release(
        assistant: Arc<Assistant>,
        recorder: Arc<dyn Recorder>,
        stt: Arc<dyn SttEngine>,
        cancel: CancelToken,
        temp_dir: PathBuf,
        show: impl Fn() + Send + Sync + 'static,
        visible: impl Fn() -> bool + Send + Sync + 'static,
        auto_release_after: Duration,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                assistant,
                recorder,
                stt,
                temp_dir,
                show: Box::new(show),
                visible: Box::new(visible),
                auto_release_after,
                session: Mutex::new(Session {
                    generation: 0,
                    recording: false,
                    wav: None,
                    token: cancel,
                }),
                changed: Condvar::new(),
                wav_counter: AtomicU64::new(0),
            }),
        }
    }

    /// The push-to-talk key went down. Shows the window and opens the microphone.
    ///
    /// Returns `Some(Failed)` when the assistant refused to listen (busy): nothing was
    /// announced, so the caller shows it. A microphone that cannot open is announced by the
    /// assistant itself and gives `None`. A repeated press while recording (key auto-repeat)
    /// does nothing.
    pub fn on_press(&self) -> Option<ActionResult> {
        Shared::on_press(&self.shared)
    }

    /// The push-to-talk key came up. Closes the microphone and starts transcribing on a
    /// worker thread, whose handle is returned. `None` when nothing was being recorded.
    pub fn on_release(&self) -> Option<JoinHandle<()>> {
        Shared::release(&self.shared, None)
    }

    /// Cancel everything: close the microphone, throw the audio away, stop the recognizer,
    /// delete any temporary WAV and call `Assistant::cancel` (which also stops speech).
    /// Whatever was in flight is dropped. All of it happens under the session lock, so a
    /// press can never land between the microphone closing and the assistant going Idle.
    pub fn on_cancel(&self) {
        let shared = &self.shared;
        let session = shared.lock();
        shared.cancel_locked(session);
    }

    /// The main window is being hidden or minimized (every path goes through
    /// `window::hide_main` or the minimize handler). The microphone must never stay on
    /// behind a window nobody can see, so a recording in progress is cancelled exactly like
    /// `on_cancel`. Recognition and speech do not use the microphone and carry on.
    /// Returns true when it cancelled a recording.
    pub fn on_window_hidden(&self) -> bool {
        let shared = &self.shared;
        let session = shared.lock();
        if !session.recording {
            return false;
        }
        shared.cancel_locked(session);
        true
    }
}

impl Shared {
    fn cancel_locked(&self, mut session: MutexGuard<'_, Session>) {
        let shared = self;
        session.generation += 1;
        session.recording = false;
        shared.recorder.cancel();
        session.token.cancel();
        if let Some(wav) = session.wav.take() {
            remove_wav(&wav);
        }
        shared.changed.notify_all();
        // Does not wait for speech to end: it only signals the speaker to stop.
        shared.assistant.cancel();
    }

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
        session.token.cancel();
        if let Some(wav) = session.wav.take() {
            remove_wav(&wav);
        }
        this.changed.notify_all();

        if let Err(err) = this.recorder.start() {
            // Clear any half-open session so the next start begins clean.
            this.recorder.cancel();
            // fail_listening announces the failure itself.
            this.assistant.fail_listening(&err.to_string());
            return None;
        }
        session.recording = true;
        drop(session);

        let watchdog = Arc::clone(this);
        std::thread::spawn(move || watchdog.auto_release(generation));

        // The window could have been hidden between `show` and the microphone opening, when
        // `on_window_hidden` saw nothing recording. Checked with the lock released (asking
        // the window may wait on the main thread). A hide after this check finds
        // `recording` already true and cancels it itself.
        if !(this.visible)() {
            let session = this.lock();
            if session.recording && session.generation == generation {
                this.cancel_locked(session);
            }
        }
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
        // Only releases if this is still the same session: a cancel and a new press may have
        // happened since the lock was dropped.
        if let Some(worker) = Shared::release(&self, Some(generation)) {
            let _ = worker.join();
        }
    }

    /// End the recording and start transcribing. With `Some(generation)`, only if that is
    /// still the current session (the watchdog); the key release passes `None`.
    fn release(this: &Arc<Self>, expected: Option<u64>) -> Option<JoinHandle<()>> {
        let mut session = this.lock();
        if !session.recording || expected.is_some_and(|g| g != session.generation) {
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
        let token = CancelToken::new();
        session.token = token.clone();
        drop(session);

        let worker = Arc::clone(this);
        Some(std::thread::spawn(move || {
            worker.transcribe(generation, wav, recording, token)
        }))
    }

    fn transcribe(&self, generation: u64, wav: PathBuf, recording: Recording, token: CancelToken) {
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
                catch_unwind(AssertUnwindSafe(|| self.stt.transcribe(&wav, &token)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use safety::{AuditLog, SafetyConfig};
    use voice::testing::FakeRecorder;

    struct NoOs;
    impl actions::OsAdapter for NoOs {
        fn launch(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn open_path(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn open_url(&self, _: &str) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct SilentStt;
    impl SttEngine for SilentStt {
        fn transcribe(&self, _: &Path, _: &CancelToken) -> Result<String, VoiceError> {
            Ok(String::new())
        }
    }

    #[test]
    fn an_old_watchdog_leaves_a_later_recording_alone() {
        let dir = tempfile::tempdir().unwrap();
        let assistant = Arc::new(Assistant::new(
            SafetyConfig::default_windows(),
            Box::new(NoOs),
            AuditLog::new(dir.path().join("audit.jsonl")),
            Box::new(|_| {}),
        ));
        let recorder = Arc::new(FakeRecorder::new(Recording {
            samples: vec![0.1; 160],
            sample_rate: 16_000,
            channels: 1,
        }));
        // A long delay, so the real watchdogs never fire during the test.
        let runtime = VoiceRuntime::with_auto_release(
            assistant,
            recorder.clone(),
            Arc::new(SilentStt),
            CancelToken::new(),
            dir.path().to_path_buf(),
            || {},
            || true,
            Duration::from_secs(600),
        );

        assert!(runtime.on_press().is_none());
        let first = runtime.shared.lock().generation;
        runtime.on_cancel();
        assert!(runtime.on_press().is_none());

        // What the first session's watchdog does if it wakes after the new press.
        assert!(Shared::release(&runtime.shared, Some(first)).is_none());
        assert!(recorder.is_recording(), "the later recording keeps going");

        let current = runtime.shared.lock().generation;
        let worker = Shared::release(&runtime.shared, Some(current)).expect("own session");
        worker.join().unwrap();
        assert!(!recorder.is_recording());
    }
}
