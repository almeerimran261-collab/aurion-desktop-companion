//! `VoiceRuntime` driven through fakes: no microphone, no recognizer process, no window.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use actions::OsAdapter;
use contracts::{ActionResult, AssistantEvent, AssistantState, InstalledApp};
use llm::testing::{reply, FakeProvider};
use llm::ReplyKind;
use milo_app_lib::voice_runtime::VoiceRuntime;
use milo_core::{Assistant, KnownFolders};
use safety::{AuditLog, SafetyConfig};
use voice::testing::FakeRecorder;
use voice::{CancelToken, Recorder, Recording, SttEngine, VoiceError, WhisperCli};

const NOT_SET_UP: &str =
    "Speech recognition isn't set up yet. Run tools\\fetch-whisper.ps1 to download it.";
const HEARD_NOTHING: &str = "I didn't hear anything.";
const BUSY: &str = "I'm busy with another command. Try again in a moment.";

// ---------- OS ----------

/// Records every launch. With a gate, `launch` blocks until `open_gate`.
#[derive(Default)]
struct MockOs {
    calls: Mutex<Vec<String>>,
    gated: bool,
    open: Mutex<bool>,
    gate: Condvar,
}

impl MockOs {
    fn gated() -> Self {
        Self {
            gated: true,
            ..Self::default()
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn open_gate(&self) {
        *self.open.lock().unwrap() = true;
        self.gate.notify_all();
    }
    fn record(&self, what: String) -> io::Result<()> {
        self.calls.lock().unwrap().push(what);
        if self.gated {
            let mut open = self.open.lock().unwrap();
            while !*open {
                open = self.gate.wait(open).unwrap();
            }
        }
        Ok(())
    }
}

/// Lets the test keep a handle on the OS the assistant owns.
struct SharedOs(Arc<MockOs>);

impl OsAdapter for SharedOs {
    fn launch(&self, exe: &Path) -> io::Result<()> {
        self.0.record(format!("launch {}", exe.display()))
    }
    fn open_path(&self, path: &Path) -> io::Result<()> {
        self.0.record(format!("open_path {}", path.display()))
    }
    fn open_url(&self, url: &str) -> io::Result<()> {
        self.0.record(format!("open_url {url}"))
    }
    fn launch_installed(&self, id: &str) -> io::Result<()> {
        self.0.record(format!("launch_installed {id}"))
    }
    fn open_this_pc(&self) -> io::Result<()> {
        self.0.record("open_this_pc".to_string())
    }
}

// ---------- recognizer ----------

enum Reply {
    Text(&'static str),
    Fail(&'static str),
    /// Waits until the cancel token is set, then reports `Cancelled`.
    BlockUntilCancelled,
    /// Waits until `open_gate`, ignoring the token, then returns the text.
    Gated(&'static str),
    /// Waits until `open_gate`, then looks at its token (like WhisperCli's next poll):
    /// `Cancelled` if it is set, otherwise the text.
    GatedThenChecksToken(&'static str),
    /// The recognizer panics.
    Panic,
}

struct FakeStt {
    reply: Reply,
    /// (wav path, whether the file existed when the recognizer got it)
    calls: Mutex<Vec<(PathBuf, bool)>>,
    /// For `GatedThenChecksToken`: whether each call found its token cancelled.
    saw_cancelled: Mutex<Vec<bool>>,
    entered: Mutex<Option<Sender<()>>>,
    open: Mutex<bool>,
    gate: Condvar,
}

impl FakeStt {
    fn new(reply: Reply) -> Self {
        Self {
            reply,
            calls: Mutex::new(Vec::new()),
            saw_cancelled: Mutex::new(Vec::new()),
            entered: Mutex::new(None),
            open: Mutex::new(false),
            gate: Condvar::new(),
        }
    }
    /// A receiver that gets one message each time `transcribe` is entered.
    fn entered(&self) -> Receiver<()> {
        let (tx, rx) = mpsc::channel();
        *self.entered.lock().unwrap() = Some(tx);
        rx
    }
    fn open_gate(&self) {
        *self.open.lock().unwrap() = true;
        self.gate.notify_all();
    }
    fn saw_cancelled(&self) -> Vec<bool> {
        self.saw_cancelled.lock().unwrap().clone()
    }
    fn wait_for_gate(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.gate.wait(open).unwrap();
        }
    }
    fn calls(&self) -> Vec<(PathBuf, bool)> {
        self.calls.lock().unwrap().clone()
    }
    fn wav(&self) -> PathBuf {
        self.calls()
            .first()
            .expect("the recognizer was called")
            .0
            .clone()
    }
}

impl SttEngine for FakeStt {
    fn transcribe(&self, wav: &Path, cancel: &CancelToken) -> Result<String, VoiceError> {
        self.calls
            .lock()
            .unwrap()
            .push((wav.to_path_buf(), wav.is_file()));
        if let Some(tx) = self.entered.lock().unwrap().as_ref() {
            let _ = tx.send(());
        }
        match &self.reply {
            Reply::Text(text) => Ok((*text).to_string()),
            Reply::Fail(reason) => Err(VoiceError::Transcription((*reason).to_string())),
            Reply::BlockUntilCancelled => {
                // Same contract as WhisperCli: notice the token promptly.
                while !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(VoiceError::Cancelled)
            }
            Reply::Gated(text) => {
                self.wait_for_gate();
                Ok((*text).to_string())
            }
            Reply::GatedThenChecksToken(text) => {
                self.wait_for_gate();
                let cancelled = cancel.is_cancelled();
                self.saw_cancelled.lock().unwrap().push(cancelled);
                if cancelled {
                    Err(VoiceError::Cancelled)
                } else {
                    Ok((*text).to_string())
                }
            }
            Reply::Panic => panic!("the recognizer crashed"),
        }
    }
}

/// A recorder whose microphone cannot be opened.
#[derive(Default)]
struct BrokenRecorder {
    stops: AtomicUsize,
    cancels: AtomicUsize,
}

impl Recorder for BrokenRecorder {
    fn start(&self) -> Result<(), VoiceError> {
        Err(VoiceError::NoMicrophone)
    }
    fn stop(&self) -> Result<Recording, VoiceError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        Err(VoiceError::Recording("nothing".into()))
    }
    fn cancel(&self) {
        self.cancels.fetch_add(1, Ordering::SeqCst);
    }
    fn is_recording(&self) -> bool {
        false
    }
}

// ---------- fixture ----------

type Events = Arc<Mutex<Vec<AssistantEvent>>>;

struct Fixture {
    runtime: VoiceRuntime,
    assistant: Arc<Assistant>,
    recorder: Arc<FakeRecorder>,
    os: Arc<MockOs>,
    events: Events,
    shows: Arc<AtomicUsize>,
    visible: Arc<AtomicBool>,
    audit_path: PathBuf,
    wav_dir: PathBuf,
    _dir: tempfile::TempDir,
}

fn canned() -> Recording {
    Recording {
        samples: vec![0.1; 1600],
        sample_rate: 16_000,
        channels: 1,
    }
}

fn fixture(stt: Arc<dyn SttEngine>) -> Fixture {
    fixture_with(stt, MockOs::default(), None)
}

fn fixture_with(stt: Arc<dyn SttEngine>, os: MockOs, auto_release: Option<Duration>) -> Fixture {
    fixture_built(stt, os, auto_release, None)
}

/// With cloud use on and a model that suggests opening a system tool, which needs a Yes.
fn fixture_suggesting(stt: Arc<dyn SttEngine>) -> Fixture {
    let provider = FakeProvider::new(vec![Ok(reply(ReplyKind::OpenApp, "powershell"))]);
    fixture_built(stt, MockOs::default(), None, Some(provider))
}

fn fixture_built(
    stt: Arc<dyn SttEngine>,
    os: MockOs,
    auto_release: Option<Duration>,
    provider: Option<FakeProvider>,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let wav_dir = dir.path().join("wav");
    std::fs::create_dir_all(&wav_dir).unwrap();
    let os = Arc::new(os);
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let mut assistant = Assistant::new(
        SafetyConfig::default_windows(),
        Box::new(SharedOs(Arc::clone(&os))),
        AuditLog::new(audit_path.clone()),
        Box::new(move |event| sink.lock().unwrap().push(event)),
    );
    if let Some(provider) = provider {
        assistant = assistant
            .with_cloud(Box::new(provider), KnownFolders::default())
            .with_app_lister(Box::new(|| {
                Ok(vec![InstalledApp {
                    name: "Windows PowerShell".into(),
                    id: "powershell-id".into(),
                    target: None,
                    has_arguments: false,
                }])
            }));
        assistant.set_cloud_enabled(true);
        assistant.refresh_apps();
    }
    let assistant = Arc::new(assistant);
    let recorder = Arc::new(FakeRecorder::new(canned()));
    let shows = Arc::new(AtomicUsize::new(0));
    let shown = Arc::clone(&shows);
    let show = move || {
        shown.fetch_add(1, Ordering::SeqCst);
    };
    let visible = Arc::new(AtomicBool::new(true));
    let is_visible = Arc::clone(&visible);
    let visible_fn = move || is_visible.load(Ordering::SeqCst);
    let recorder_dyn: Arc<dyn Recorder> = recorder.clone();
    let runtime = match auto_release {
        None => VoiceRuntime::new(
            Arc::clone(&assistant),
            recorder_dyn,
            stt,
            CancelToken::new(),
            wav_dir.clone(),
            show,
            visible_fn,
        ),
        Some(after) => VoiceRuntime::with_auto_release(
            Arc::clone(&assistant),
            recorder_dyn,
            stt,
            CancelToken::new(),
            wav_dir.clone(),
            show,
            visible_fn,
            after,
        ),
    };
    Fixture {
        runtime,
        assistant,
        recorder,
        os,
        events,
        shows,
        visible,
        audit_path,
        wav_dir,
        _dir: dir,
    }
}

impl Fixture {
    fn events(&self) -> Vec<AssistantEvent> {
        self.events.lock().unwrap().clone()
    }
    fn finished(&self) -> Vec<ActionResult> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                AssistantEvent::Finished { result } => Some(result),
                _ => None,
            })
            .collect()
    }
    /// The id of the one question that was asked.
    fn question_id(&self) -> u32 {
        let asked: Vec<u32> = self
            .events()
            .into_iter()
            .filter_map(|e| match e {
                AssistantEvent::ConfirmRequested { confirmation } => Some(confirmation.id),
                _ => None,
            })
            .collect();
        assert_eq!(asked.len(), 1, "events: {:?}", self.events());
        asked[0]
    }
    fn wav_files(&self) -> usize {
        std::fs::read_dir(&self.wav_dir).unwrap().count()
    }
    fn audit(&self) -> String {
        std::fs::read_to_string(&self.audit_path).unwrap_or_default()
    }
    /// Press, release and wait for the transcription worker to finish.
    fn say(&self) {
        assert!(self.runtime.on_press().is_none());
        self.runtime
            .on_release()
            .expect("a transcription was started")
            .join()
            .unwrap();
    }
}

fn failed(reason: &str) -> ActionResult {
    ActionResult::Failed {
        reason: reason.into(),
    }
}

/// Poll a condition with a bounded wait; panics if it never becomes true.
fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

const WAIT: Duration = Duration::from_secs(5);

// ---------- tests ----------

#[test]
fn press_then_release_runs_the_transcript_as_a_command() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    assert_eq!(f.shows.load(Ordering::SeqCst), 1, "the window is shown");
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert!(f.recorder.is_recording());

    f.runtime.on_release().unwrap().join().unwrap();

    assert!(!f.recorder.is_recording());
    let calls = f.os.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with("launch ") && calls[0].ends_with("notepad.exe"));
    assert!(matches!(f.finished().as_slice(), [ActionResult::Ok { .. }]));
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    let (wav, existed) = stt.calls()[0].clone();
    assert!(existed, "the recognizer got a real WAV file");
    assert!(!wav.exists(), "temp WAV is gone");
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn a_transcript_with_whispers_full_stop_still_launches_the_app() {
    let stt = Arc::new(FakeStt::new(Reply::Text(" Open Notepad.")));
    let f = fixture(stt);

    f.say();

    let calls = f.os.calls();
    assert_eq!(calls.len(), 1, "calls: {calls:?}");
    assert!(calls[0].starts_with("launch ") && calls[0].ends_with("notepad.exe"));
    assert!(matches!(f.finished().as_slice(), [ActionResult::Ok { .. }]));
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn auto_repeat_presses_start_recording_once() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());

    for _ in 0..5 {
        assert!(f.runtime.on_press().is_none());
    }
    assert_eq!(f.recorder.start_count(), 1);

    f.runtime.on_release().unwrap().join().unwrap();
    assert_eq!(stt.calls().len(), 1);
    assert_eq!(f.os.calls().len(), 1);
}

#[test]
fn release_without_press_does_nothing() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());

    assert!(f.runtime.on_release().is_none());

    assert!(stt.calls().is_empty());
    assert!(f.events().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.audit().is_empty());
}

#[test]
fn release_with_blank_transcript_reports_heard_nothing_and_runs_nothing() {
    let stt = Arc::new(FakeStt::new(Reply::Text("  [BLANK_AUDIO]  ")));
    let f = fixture(stt);

    f.say();

    assert!(f.os.calls().is_empty());
    assert_eq!(f.finished(), vec![failed(HEARD_NOTHING)]);
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn recognizer_error_becomes_a_failed_result_and_error_state() {
    let stt = Arc::new(FakeStt::new(Reply::Fail("Speech recognition failed.")));
    let f = fixture(stt);

    f.say();

    assert!(f.os.calls().is_empty());
    assert_eq!(f.finished(), vec![failed("Speech recognition failed.")]);
    assert_eq!(f.assistant.state(), AssistantState::Error);
}

#[test]
fn temp_wav_is_deleted_when_transcription_fails() {
    let stt = Arc::new(FakeStt::new(Reply::Fail("Speech recognition failed.")));
    let f = fixture(stt.clone());

    f.say();

    let (wav, existed) = stt.calls()[0].clone();
    assert!(existed);
    assert!(!wav.exists());
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn temp_wav_is_deleted_when_cancelled() {
    let stt = Arc::new(FakeStt::new(Reply::BlockUntilCancelled));
    let entered = stt.entered();
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    let worker = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();
    assert!(stt.wav().is_file());

    f.runtime.on_cancel();
    worker.join().unwrap();

    assert!(!stt.wav().exists());
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn shutdown_waits_for_the_recognizer_to_stop_and_the_wav_to_go() {
    let stt = Arc::new(FakeStt::new(Reply::BlockUntilCancelled));
    let entered = stt.entered();
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    let _worker = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();
    assert!(stt.wav().is_file());

    // No join: shutdown itself must not return before the worker is done.
    assert!(f.runtime.shutdown(WAIT));

    assert!(!stt.wav().exists());
    assert_eq!(f.wav_files(), 0);
    assert!(!f.recorder.is_recording());
}

#[test]
fn shutdown_gives_up_after_its_deadline_when_the_recognizer_will_not_stop() {
    let stt = Arc::new(FakeStt::new(Reply::Gated("open notepad")));
    let entered = stt.entered();
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    let worker = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();

    let start = Instant::now();
    assert!(!f.runtime.shutdown(Duration::from_millis(150)));
    assert!(start.elapsed() < Duration::from_secs(3));

    stt.open_gate();
    worker.join().unwrap();
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn cancel_while_recording_discards_audio_and_stops_the_recorder() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    f.runtime.on_cancel();

    assert!(!f.recorder.is_recording());
    assert_eq!(f.recorder.cancel_count(), 1);
    // The release that follows the cancel finds nothing to transcribe.
    assert!(f.runtime.on_release().is_none());
    assert!(stt.calls().is_empty());
    assert!(f.os.calls().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn hiding_the_window_while_recording_turns_the_microphone_off() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    assert!(f.runtime.on_window_hidden(), "it cancelled the recording");

    assert!(!f.recorder.is_recording());
    assert_eq!(f.recorder.cancel_count(), 1);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.runtime.on_release().is_none());
    assert!(stt.calls().is_empty());
    assert!(f.os.calls().is_empty());
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn a_press_while_the_window_is_not_visible_never_leaves_the_microphone_on() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());
    // The window was hidden in the gap between showing it and opening the microphone.
    f.visible.store(false, Ordering::SeqCst);

    assert!(f.runtime.on_press().is_none());

    assert!(!f.recorder.is_recording());
    assert_eq!(f.recorder.start_count(), 1, "it did start");
    assert_eq!(f.recorder.cancel_count(), 1, "and was cancelled");
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.runtime.on_release().is_none());
    assert!(stt.calls().is_empty());
    assert!(f.os.calls().is_empty());
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn hiding_the_window_when_not_recording_does_nothing() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt);

    assert!(!f.runtime.on_window_hidden());

    assert_eq!(f.recorder.cancel_count(), 0);
    assert!(f.events().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn hiding_the_window_during_recognition_does_not_cancel_it() {
    let stt = Arc::new(FakeStt::new(Reply::Gated("open notepad")));
    let entered = stt.entered();
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    let worker = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();

    // The microphone is already off, so hiding has nothing to stop.
    assert!(!f.runtime.on_window_hidden());
    stt.open_gate();
    worker.join().unwrap();

    assert_eq!(f.os.calls().len(), 1, "the command still ran");
    assert_eq!(f.recorder.cancel_count(), 0);
}

#[test]
fn cancel_while_transcribing_stops_the_recognizer_and_runs_nothing() {
    let stt = Arc::new(FakeStt::new(Reply::BlockUntilCancelled));
    let entered = stt.entered();
    let f = fixture(stt);

    assert!(f.runtime.on_press().is_none());
    let worker = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();

    f.runtime.on_cancel();
    // Joining proves the recognizer returned once the token was set.
    worker.join().unwrap();

    assert!(f.os.calls().is_empty());
    assert!(
        f.finished().is_empty(),
        "a cancelled listen reports nothing"
    );
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.audit().is_empty());
}

#[test]
fn cancelled_transcription_that_returns_later_is_dropped_after_a_new_press() {
    let stt = Arc::new(FakeStt::new(Reply::Gated("open notepad")));
    let entered = stt.entered();
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    let old = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();

    f.runtime.on_cancel();
    assert!(f.runtime.on_press().is_none());
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    let events_before = f.events().len();

    // The old recognizer ignores the token and comes back with text anyway.
    stt.open_gate();
    old.join().unwrap();

    assert!(f.os.calls().is_empty(), "nothing from the old listen runs");
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert!(f.recorder.is_recording(), "the new listen is untouched");
    assert_eq!(f.events().len(), events_before);
    assert!(f.audit().is_empty());
    assert!(!stt.wav().exists());
}

#[test]
fn press_while_busy_does_not_record() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture_with(stt, MockOs::gated(), None);

    let assistant = Arc::clone(&f.assistant);
    let typed = std::thread::spawn(move || assistant.submit("open notepad"));
    wait_until("the typed command is running", || {
        f.assistant.state() == AssistantState::Processing
    });

    assert_eq!(f.runtime.on_press(), Some(failed(BUSY)));
    assert_eq!(f.recorder.start_count(), 0);
    assert!(!f.recorder.is_recording());
    assert!(f.runtime.on_release().is_none());

    f.os.open_gate();
    assert!(matches!(typed.join().unwrap(), ActionResult::Ok { .. }));
}

#[test]
fn microphone_that_cannot_open_fails_the_listen() {
    let stt: Arc<dyn SttEngine> = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let dir = tempfile::tempdir().unwrap();
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let assistant = Arc::new(Assistant::new(
        SafetyConfig::default_windows(),
        Box::new(SharedOs(Arc::new(MockOs::default()))),
        AuditLog::new(dir.path().join("audit.jsonl")),
        Box::new(move |event| sink.lock().unwrap().push(event)),
    ));
    let recorder = Arc::new(BrokenRecorder::default());
    let runtime = VoiceRuntime::new(
        Arc::clone(&assistant),
        recorder.clone(),
        stt,
        CancelToken::new(),
        dir.path().to_path_buf(),
        || {},
        || true,
    );

    let result = runtime.on_press();

    // Core already announced the failure; the caller must not announce it a second time.
    assert_eq!(result, None);
    assert_eq!(assistant.state(), AssistantState::Error);
    let finished: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, AssistantEvent::Finished { .. }))
        .cloned()
        .collect();
    assert_eq!(
        finished,
        vec![AssistantEvent::Finished {
            result: failed("I can't find a microphone.")
        }]
    );
    // The half-open session is cleared so the next start begins clean.
    assert_eq!(recorder.cancels.load(Ordering::SeqCst), 1);
    assert!(runtime.on_release().is_none());
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 0);
}

#[test]
fn watchdog_releases_after_the_recording_cap() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture_with(stt, MockOs::default(), Some(Duration::from_millis(50)));

    assert!(f.runtime.on_press().is_none());
    // No release from the key: the watchdog must end the recording.
    wait_until("the watchdog released the key", || {
        !f.recorder.is_recording() && f.assistant.state() == AssistantState::Idle
    });

    let calls = f.os.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].ends_with("notepad.exe"));
    assert_eq!(f.wav_files(), 0);
    // A late real release finds nothing to do.
    assert!(f.runtime.on_release().is_none());
}

#[test]
fn missing_whisper_files_give_the_set_up_message() {
    let dir = tempfile::tempdir().unwrap();
    let whisper = WhisperCli::new(
        dir.path().join("voice").join("whisper-cli.exe"),
        dir.path().join("voice").join("ggml-base.en.bin"),
        Duration::from_secs(30),
    );
    let f = fixture(Arc::new(whisper));

    f.say();

    assert_eq!(f.finished(), vec![failed(NOT_SET_UP)]);
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert!(f.os.calls().is_empty());
    assert_eq!(f.wav_files(), 0);
}

#[test]
fn transcript_is_the_only_text_in_the_audit_log() {
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt.clone());

    f.say();

    let audit = f.audit();
    assert!(audit.contains("open notepad"), "audit: {audit}");
    let wav = stt.wav();
    let name = wav.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!audit.contains(&name), "audit mentions the WAV: {audit}");
    assert!(!audit.contains(".wav"), "audit mentions a WAV: {audit}");
    assert_eq!(audit.lines().count(), 1);
}

#[test]
fn cancel_alone_returns_the_assistant_to_idle() {
    // The cancel command calls only `on_cancel`: the runtime and the assistant are cancelled
    // in one step, so a queued press cannot reopen the microphone in between.
    let stt = Arc::new(FakeStt::new(Reply::Text("open notepad")));
    let f = fixture(stt);

    assert!(f.runtime.on_press().is_none());
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    f.runtime.on_cancel();

    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(!f.recorder.is_recording());
}

#[test]
fn a_cancelled_recognizer_stays_cancelled_after_a_quick_new_release() {
    // Cancel, press and release all land before the old recognizer's next look at its token.
    let stt = Arc::new(FakeStt::new(Reply::GatedThenChecksToken("open notepad")));
    let entered = stt.entered();
    let f = fixture(stt.clone());

    assert!(f.runtime.on_press().is_none());
    let old = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();
    f.runtime.on_cancel();
    assert!(f.runtime.on_press().is_none());
    let new = f.runtime.on_release().unwrap();
    entered.recv_timeout(WAIT).unwrap();

    stt.open_gate();
    old.join().unwrap();
    new.join().unwrap();

    let calls = stt.calls();
    assert_eq!(calls.len(), 2);
    let mut seen = stt.saw_cancelled();
    seen.sort();
    // One recognizer (the old one) was told to stop; the new one was not.
    assert_eq!(seen, vec![false, true]);
    assert!(!calls[0].0.exists() && !calls[1].0.exists());
    assert_eq!(f.os.calls().len(), 1, "only the new transcript runs");
}

#[test]
fn recognizer_panic_becomes_a_plain_failure_and_deletes_the_wav() {
    let stt = Arc::new(FakeStt::new(Reply::Panic));
    let f = fixture(stt.clone());

    f.say();

    assert_eq!(
        f.finished(),
        vec![failed("Speech recognition stopped unexpectedly.")]
    );
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert!(!stt.wav().exists());
    assert_eq!(f.wav_files(), 0);
}

const SUGGESTING: &str = "show me where the code lives";

#[test]
fn a_voice_command_that_suggests_something_asks_by_event() {
    let f = fixture_suggesting(Arc::new(FakeStt::new(Reply::Text(SUGGESTING))));

    f.say();

    let id = f.question_id();
    assert_eq!(f.assistant.state(), AssistantState::Confirming);
    assert!(f.finished().is_empty(), "the command is not finished yet");
    assert!(f.os.calls().is_empty(), "nothing runs before the answer");

    assert!(matches!(f.assistant.confirm(id), ActionResult::Ok { .. }));
    assert_eq!(f.os.calls().len(), 1);
    assert_eq!(f.os.calls()[0], "launch_installed powershell-id");
}

#[test]
fn push_to_talk_while_a_question_is_open_drops_it_and_listens() {
    let f = fixture_suggesting(Arc::new(FakeStt::new(Reply::Text(SUGGESTING))));
    f.say();
    let id = f.question_id();
    assert_eq!(f.assistant.state(), AssistantState::Confirming);

    assert!(f.runtime.on_press().is_none());

    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert!(f.recorder.is_recording());
    assert!(matches!(
        f.assistant.confirm(id),
        ActionResult::Failed { .. }
    ));
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert!(f.os.calls().is_empty());
}
