use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use actions::OsAdapter;
use contracts::{ActionResult, AssistantEvent, AssistantState, VisualizerView};
use milo_core::Assistant;
use safety::{AuditLog, SafetyConfig};

#[derive(Clone, Default)]
struct MockOs {
    calls: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl MockOs {
    fn record(&self, what: String) -> io::Result<()> {
        self.calls.lock().unwrap().push(what);
        if self.fail {
            Err(io::Error::from(io::ErrorKind::NotFound))
        } else {
            Ok(())
        }
    }
}

impl OsAdapter for MockOs {
    fn launch(&self, exe: &Path) -> io::Result<()> {
        self.record(format!("launch {}", exe.display()))
    }
    fn open_path(&self, path: &Path) -> io::Result<()> {
        self.record(format!("open_path {}", path.display()))
    }
    fn open_url(&self, url: &str) -> io::Result<()> {
        self.record(format!("open_url {url}"))
    }
    fn launch_installed(&self, id: &str) -> io::Result<()> {
        self.record(format!("launch_installed {id}"))
    }
    fn open_this_pc(&self) -> io::Result<()> {
        self.record("open_this_pc".to_string())
    }
    fn show_visualizer(&self, view: VisualizerView) -> io::Result<()> {
        self.record(format!("show_visualizer {view:?}"))
    }
}

type Events = Arc<Mutex<Vec<AssistantEvent>>>;

struct Fixture {
    assistant: Arc<Assistant>,
    events: Events,
    audit_path: PathBuf,
    _dir: tempfile::TempDir,
}

fn fixture_with_audit(
    os: impl OsAdapter + Send + Sync + 'static,
    audit_path: Option<PathBuf>,
) -> Fixture {
    fixture_built(os, audit_path, |a| a)
}

fn fixture_built(
    os: impl OsAdapter + Send + Sync + 'static,
    audit_path: Option<PathBuf>,
    extra: impl FnOnce(Assistant) -> Assistant,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = audit_path.unwrap_or_else(|| dir.path().join("audit.jsonl"));
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let assistant = Arc::new(extra(Assistant::new(
        SafetyConfig::default_windows(),
        Box::new(os),
        AuditLog::new(audit_path.clone()),
        Box::new(move |event| sink.lock().unwrap().push(event)),
    )));
    Fixture {
        assistant,
        events,
        audit_path,
        _dir: dir,
    }
}

fn fixture(os: impl OsAdapter + Send + Sync + 'static) -> Fixture {
    fixture_with_audit(os, None)
}

fn state(type_: AssistantState) -> AssistantEvent {
    AssistantEvent::StateChanged { state: type_ }
}

#[test]
fn submit_open_notepad_launches_and_returns_ok_and_ends_idle() {
    let os = MockOs::default();
    let f = fixture(os.clone());

    let result = f.assistant.submit("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(os.calls.lock().unwrap().len(), 1);
    assert!(os.calls.lock().unwrap()[0]
        .to_lowercase()
        .contains("notepad.exe"));
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn open_github_opens_the_github_url() {
    let os = MockOs::default();
    let f = fixture(os.clone());

    let result = f.assistant.submit("open github");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(
        *os.calls.lock().unwrap(),
        vec!["open_url https://github.com"]
    );
}

#[test]
fn submit_unknown_text_returns_failed_and_ends_in_error() {
    let os = MockOs::default();
    let f = fixture(os.clone());

    let result = f.assistant.submit("what is the weather");

    match result {
        ActionResult::Failed { reason } => assert!(reason.contains("understand"), "{reason}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Error);
}

#[test]
fn next_submit_after_an_error_recovers() {
    let f = fixture(MockOs::default());
    f.assistant.submit("gibberish");
    assert_eq!(f.assistant.state(), AssistantState::Error);

    let result = f.assistant.submit("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn os_failure_returns_failed_and_state_error() {
    let os = MockOs {
        fail: true,
        ..MockOs::default()
    };
    let f = fixture(os);

    let result = f.assistant.submit("open notepad");

    match result {
        ActionResult::Failed { reason } => assert!(reason.contains("not found"), "{reason}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(f.assistant.state(), AssistantState::Error);
}

#[test]
fn unsafe_input_never_reaches_the_os() {
    let os = MockOs::default();
    let f = fixture(os.clone());
    for input in [
        "open file C:\\Windows\\System32\\notepad.exe",
        "go to javascript:alert(1)",
        "open folder \\\\server\\share",
        "open definitely-not-an-app",
        "open file C:\\Windows\\win.ini:evil.exe",
    ] {
        let result = f.assistant.submit(input);
        assert!(
            matches!(result, ActionResult::Failed { .. }),
            "{input} -> {result:?}"
        );
    }
    assert!(os.calls.lock().unwrap().is_empty());
}

#[test]
fn typing_cancel_returns_ok_and_idle_without_touching_the_os() {
    let os = MockOs::default();
    let f = fixture(os.clone());

    let result = f.assistant.submit("cancel");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn cancel_while_idle_is_noop() {
    let f = fixture(MockOs::default());

    f.assistant.cancel();

    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn cancel_recovers_from_error() {
    let f = fixture(MockOs::default());
    f.assistant.submit("gibberish");

    f.assistant.cancel();

    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

/// An OS adapter that submits another command while the first is still running.
struct ReentrantOs {
    assistant: Arc<OnceLock<Arc<Assistant>>>,
    inner_result: Arc<Mutex<Option<ActionResult>>>,
}

impl OsAdapter for ReentrantOs {
    fn launch(&self, _exe: &Path) -> io::Result<()> {
        if let Some(assistant) = self.assistant.get() {
            *self.inner_result.lock().unwrap() = Some(assistant.submit("open notepad"));
        }
        Ok(())
    }
    fn open_path(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
    fn open_url(&self, _url: &str) -> io::Result<()> {
        Ok(())
    }
    fn launch_installed(&self, _id: &str) -> io::Result<()> {
        Ok(())
    }
    fn open_this_pc(&self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn submit_while_processing_is_rejected() {
    let cell: Arc<OnceLock<Arc<Assistant>>> = Arc::default();
    let inner_result: Arc<Mutex<Option<ActionResult>>> = Arc::default();
    let f = fixture(ReentrantOs {
        assistant: Arc::clone(&cell),
        inner_result: Arc::clone(&inner_result),
    });
    cell.set(Arc::clone(&f.assistant)).ok().unwrap();

    let outer = f.assistant.submit("open notepad");

    assert!(matches!(outer, ActionResult::Ok { .. }), "{outer:?}");
    match inner_result.lock().unwrap().clone() {
        Some(ActionResult::Failed { reason }) => assert!(reason.contains("busy"), "{reason}"),
        other => panic!("expected the inner submit to be rejected, got {other:?}"),
    }
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn events_are_emitted_in_order() {
    let f = fixture(MockOs::default());

    let result = f.assistant.submit("open notepad");

    let events = f.events.lock().unwrap().clone();
    assert_eq!(
        events,
        vec![
            AssistantEvent::CommandReceived {
                text: "open notepad".into()
            },
            state(AssistantState::Processing),
            state(AssistantState::Idle),
            AssistantEvent::Finished { result },
        ]
    );
}

#[test]
fn every_command_is_audited() {
    let f = fixture(MockOs::default());
    f.assistant.submit("open notepad");
    f.assistant.submit("gibberish");

    let text = std::fs::read_to_string(&f.audit_path).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["outcome"]["type"], "Ok");
    assert_eq!(lines[1]["outcome"]["type"], "Failed");
}

#[test]
fn a_visualizer_request_shows_its_view_at_once_and_is_audited() {
    let os = MockOs::default();
    let f = fixture(os.clone());

    let result = f.assistant.submit("Show me selection sort.");

    assert_eq!(
        result,
        ActionResult::Ok {
            message: "Showing selection sort".into()
        }
    );
    assert_eq!(*os.calls.lock().unwrap(), vec!["show_visualizer Selection"]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(!f
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|event| matches!(event, AssistantEvent::ConfirmRequested { .. })));
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["intent"]["type"], "ShowVisualizer");
    assert_eq!(lines[0]["intent"]["view"], "selection");
    assert_eq!(lines[0]["outcome"]["type"], "Ok");
    assert_eq!(lines[0]["outcome"]["message"], "Showing selection sort");
}

#[test]
fn a_visualizer_that_cannot_open_is_a_failure() {
    let os = MockOs {
        fail: true,
        ..MockOs::default()
    };
    let f = fixture(os.clone());

    let result = f.assistant.submit("open the visualizer");

    assert_eq!(
        result,
        ActionResult::Failed {
            reason: "Couldn't show bubble sort: not found".into()
        }
    );
    assert_eq!(*os.calls.lock().unwrap(), vec!["show_visualizer Bubble"]);
    assert_eq!(f.assistant.state(), AssistantState::Error);
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["intent"]["type"], "ShowVisualizer");
    assert_eq!(lines[0]["outcome"]["type"], "Failed");
}

#[test]
fn audit_write_failure_does_not_hide_action_result() {
    let dir = tempfile::tempdir().unwrap();
    // A directory cannot be opened as a log file, so every audit write fails.
    let f = fixture_with_audit(MockOs::default(), Some(dir.path().to_path_buf()));

    let result = f.assistant.submit("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

/// An OS adapter whose Nth `launch` blocks until released; `open_url` always fails.
struct GatedOs {
    started: std::sync::mpsc::Sender<usize>,
    gates: Vec<Mutex<std::sync::mpsc::Receiver<()>>>,
    next: std::sync::atomic::AtomicUsize,
}

impl OsAdapter for GatedOs {
    fn launch(&self, _exe: &Path) -> io::Result<()> {
        let index = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.started.send(index).unwrap();
        self.gates[index].lock().unwrap().recv().unwrap();
        Ok(())
    }
    fn open_path(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
    fn open_url(&self, _url: &str) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::NotFound))
    }
    fn launch_installed(&self, _id: &str) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::NotFound))
    }
    fn open_this_pc(&self) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::NotFound))
    }
}

struct Gates {
    started: std::sync::mpsc::Receiver<usize>,
    release: Vec<std::sync::mpsc::Sender<()>>,
}

fn gated(count: usize) -> (GatedOs, Gates) {
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (mut release, mut gates) = (Vec::new(), Vec::new());
    for _ in 0..count {
        let (tx, rx) = std::sync::mpsc::channel();
        release.push(tx);
        gates.push(Mutex::new(rx));
    }
    let os = GatedOs {
        started: started_tx,
        gates,
        next: std::sync::atomic::AtomicUsize::new(0),
    };
    (
        os,
        Gates {
            started: started_rx,
            release,
        },
    )
}

fn finished_count(events: &Events) -> usize {
    events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, AssistantEvent::Finished { .. }))
        .count()
}

#[test]
fn cancelled_command_finishing_late_does_not_overwrite_a_later_failure() {
    let (os, gates) = gated(1);
    let f = fixture(os);
    let first = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit("open notepad"))
    };
    gates.started.recv().unwrap();

    f.assistant.cancel();
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    let second = f.assistant.submit("open github");
    assert!(matches!(second, ActionResult::Failed { .. }), "{second:?}");
    assert_eq!(f.assistant.state(), AssistantState::Error);

    gates.release[0].send(()).unwrap();
    first.join().unwrap();

    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(
        finished_count(&f.events),
        1,
        "only the second command finishes"
    );
}

#[test]
fn cancelled_command_finishing_late_does_not_end_a_running_one() {
    let (os, gates) = gated(2);
    let f = fixture(os);
    let first = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit("open notepad"))
    };
    gates.started.recv().unwrap();

    f.assistant.cancel();
    let second = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit("open notepad"))
    };
    gates.started.recv().unwrap();
    assert_eq!(f.assistant.state(), AssistantState::Processing);

    gates.release[0].send(()).unwrap();
    first.join().unwrap();
    assert_eq!(
        f.assistant.state(),
        AssistantState::Processing,
        "the cancelled command must not end the new one"
    );

    gates.release[1].send(()).unwrap();
    second.join().unwrap();
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(finished_count(&f.events), 1);
}

fn config_with_app(name: &str, exe: &str) -> SafetyConfig {
    let mut cfg = SafetyConfig::default_windows();
    cfg.apps.insert(name.into(), PathBuf::from(exe));
    cfg
}

#[test]
fn set_config_makes_a_new_app_openable_on_the_next_command() {
    let os = MockOs::default();
    let f = fixture(os.clone());
    assert!(matches!(
        f.assistant.submit("open foo"),
        ActionResult::Failed { .. }
    ));
    f.assistant.set_config(config_with_app("foo", "foo.exe"));
    assert!(matches!(
        f.assistant.submit("open foo"),
        ActionResult::Ok { .. }
    ));
    assert!(os
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|c| c.contains("foo.exe")));
}

#[test]
fn set_config_during_a_running_command_does_not_change_it_and_does_not_deadlock() {
    let (os, gates) = gated(2);
    let f = fixture(os);
    let first = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit("open notepad"))
    };
    gates.started.recv().unwrap(); // first command is parked inside the OS call
    f.assistant.set_config(config_with_app("foo", "foo.exe"));
    gates.release[0].send(()).unwrap();
    assert!(matches!(first.join().unwrap(), ActionResult::Ok { .. }));
    gates.release[1].send(()).unwrap(); // the next launch must not block
    assert!(matches!(
        f.assistant.submit("open foo"),
        ActionResult::Ok { .. }
    ));
}

#[test]
fn busy_rejection_is_written_to_the_audit_log() {
    let (os, gates) = gated(1);
    let f = fixture(os);
    let first = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit("open notepad"))
    };
    gates.started.recv().unwrap();
    let rejected = f.assistant.submit("open calculator");
    assert!(matches!(rejected, ActionResult::Failed { .. }));
    gates.release[0].send(()).unwrap();
    first.join().unwrap();
    let log = std::fs::read_to_string(&f.audit_path).unwrap();
    let busy_line = log
        .lines()
        .find(|l| l.contains("open calculator"))
        .expect("busy rejection should be audited");
    assert!(busy_line.contains("Failed"), "{busy_line}");
}

// ---------------------------------------------------------------------------
// Voice: listening and speaking
// ---------------------------------------------------------------------------

use voice::testing::FakeTts;
use voice::{TtsEngine, VoiceError};

/// Lets a test keep a handle on the `FakeTts` it gives to the assistant.
struct SharedTts(Arc<FakeTts>);

impl TtsEngine for SharedTts {
    fn speak(&self, text: &str) -> Result<(), VoiceError> {
        self.0.speak(text)
    }
    fn stop(&self) {
        self.0.stop()
    }
}

/// A speaker whose every utterance fails.
struct FailingTts;

impl TtsEngine for FailingTts {
    fn speak(&self, _text: &str) -> Result<(), VoiceError> {
        Err(VoiceError::Speech("the voice broke".into()))
    }
    fn stop(&self) {}
}

/// A fixture whose assistant has `speaker`. `on_event` runs after each event is recorded,
/// with no lock held, so it may call back into the assistant.
fn voice_fixture_with(
    os: impl OsAdapter + Send + Sync + 'static,
    speaker: Box<dyn TtsEngine>,
    on_event: impl Fn(&AssistantEvent, &Arc<Assistant>) + Send + Sync + 'static,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let cell: Arc<OnceLock<Arc<Assistant>>> = Arc::default();
    let sink_cell = Arc::clone(&cell);
    let assistant = Arc::new(
        Assistant::new(
            SafetyConfig::default_windows(),
            Box::new(os),
            AuditLog::new(audit_path.clone()),
            Box::new(move |event| {
                sink.lock().unwrap().push(event.clone());
                if let Some(assistant) = sink_cell.get() {
                    on_event(&event, assistant);
                }
            }),
        )
        .with_speaker(speaker),
    );
    cell.set(Arc::clone(&assistant)).ok().unwrap();
    Fixture {
        assistant,
        events,
        audit_path,
        _dir: dir,
    }
}

fn voice_fixture(os: impl OsAdapter + Send + Sync + 'static, tts: &Arc<FakeTts>) -> Fixture {
    voice_fixture_with(os, Box::new(SharedTts(Arc::clone(tts))), |_, _| {})
}

fn clear(events: &Events) {
    events.lock().unwrap().clear();
}

fn audit_lines(path: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Polls `condition` for up to five seconds.
fn wait_until(what: &str, condition: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !condition() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn start_listening_from_idle_enters_listening_and_emits() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);

    assert_eq!(f.assistant.start_listening(), Ok(()));

    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert_eq!(
        *f.events.lock().unwrap(),
        vec![state(AssistantState::Listening)]
    );
}

#[test]
fn start_listening_from_error_resets_then_listens() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.submit("gibberish");
    assert_eq!(f.assistant.state(), AssistantState::Error);
    clear(&f.events);

    assert_eq!(f.assistant.start_listening(), Ok(()));

    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert_eq!(
        *f.events.lock().unwrap(),
        vec![
            state(AssistantState::Idle),
            state(AssistantState::Listening)
        ]
    );
}

#[test]
fn start_listening_twice_emits_only_one_change() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);

    assert_eq!(f.assistant.start_listening(), Ok(()));
    assert_eq!(f.assistant.start_listening(), Ok(()));
    assert_eq!(f.assistant.start_listening(), Ok(()));

    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert_eq!(
        *f.events.lock().unwrap(),
        vec![state(AssistantState::Listening)]
    );
}

#[test]
fn start_listening_while_processing_is_rejected() {
    let (os, gates) = gated(1);
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os, &tts);
    let running = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit("open notepad"))
    };
    gates.started.recv().unwrap();

    let refused = f.assistant.start_listening();

    assert_eq!(
        refused,
        Err("I'm busy with another command. Try again in a moment.".to_string())
    );
    assert_eq!(f.assistant.state(), AssistantState::Processing);
    gates.release[0].send(()).unwrap();
    assert!(matches!(running.join().unwrap(), ActionResult::Ok { .. }));
    assert_eq!(f.assistant.state(), AssistantState::Idle);
}

#[test]
fn start_listening_while_speaking_stops_speech_and_listens() {
    let tts = Arc::new(FakeTts::gated());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.start_listening().unwrap();
    let speaking = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit_voice("open notepad"))
    };
    wait_until("speech to start", || tts.spoken().len() == 1);
    assert_eq!(f.assistant.state(), AssistantState::Speaking);

    assert_eq!(f.assistant.start_listening(), Ok(()));

    assert_eq!(tts.stop_count(), 1, "the new press must stop speech");
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    let result = speaking.join().unwrap();
    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(
        f.assistant.state(),
        AssistantState::Listening,
        "the interrupted command must not end the new listen"
    );
    assert_eq!(finished_count(&f.events), 0);
}

#[test]
fn start_listening_while_speaking_a_failure_keeps_the_new_listen() {
    // The interrupted command failed. Listening -> Error is a legal transition, so only the
    // generation bump on the press stops it from ending the new listen with a stray failure.
    let tts = Arc::new(FakeTts::gated());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.start_listening().unwrap();
    let speaking = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit_voice("open definitely-not-an-app"))
    };
    wait_until("speech to start", || tts.spoken().len() == 1);
    assert_eq!(f.assistant.state(), AssistantState::Speaking);

    assert_eq!(f.assistant.start_listening(), Ok(()));

    let result = speaking.join().unwrap();
    assert!(matches!(result, ActionResult::Failed { .. }), "{result:?}");
    assert_eq!(
        f.assistant.state(),
        AssistantState::Listening,
        "the interrupted failing command must not end the new listen"
    );
    assert_eq!(finished_count(&f.events), 0);
}

#[test]
fn submit_voice_runs_the_command_and_speaks_the_reply() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os.clone(), &tts);
    f.assistant.start_listening().unwrap();
    clear(&f.events);

    let result = f.assistant.submit_voice("open notepad");

    let message = match &result {
        ActionResult::Ok { message } => message.clone(),
        other => panic!("expected Ok, got {other:?}"),
    };
    assert_eq!(os.calls.lock().unwrap().len(), 1);
    assert_eq!(tts.spoken(), vec![voice::speakable(&message)]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(
        *f.events.lock().unwrap(),
        vec![
            AssistantEvent::CommandReceived {
                text: "open notepad".into()
            },
            state(AssistantState::Processing),
            state(AssistantState::Speaking),
            state(AssistantState::Idle),
            AssistantEvent::Finished {
                result: result.clone()
            },
        ]
    );
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["input"], "open notepad");
    assert_eq!(lines[0]["outcome"]["type"], "Ok");
}

#[test]
fn submit_voice_does_not_speak_when_replies_are_off() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.set_speak_replies(false);
    f.assistant.start_listening().unwrap();
    clear(&f.events);

    let result = f.assistant.submit_voice("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert!(tts.spoken().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(!f
        .events
        .lock()
        .unwrap()
        .contains(&state(AssistantState::Speaking)));
    assert_eq!(finished_count(&f.events), 1);
}

#[test]
fn submit_voice_speaks_failures() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os.clone(), &tts);
    f.assistant.start_listening().unwrap();

    let result = f.assistant.submit_voice("open definitely-not-an-app");

    let reason = match &result {
        ActionResult::Failed { reason } => reason.clone(),
        other => panic!("expected Failed, got {other:?}"),
    };
    assert_eq!(tts.spoken(), vec![voice::speakable(&reason)]);
    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(finished_count(&f.events), 1);
}

#[test]
fn submit_voice_speech_failure_does_not_change_the_result() {
    let os = MockOs::default();
    let f = voice_fixture_with(os.clone(), Box::new(FailingTts), |_, _| {});
    f.assistant.start_listening().unwrap();

    let result = f.assistant.submit_voice("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(os.calls.lock().unwrap().len(), 1);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    let events = f.events.lock().unwrap().clone();
    assert_eq!(
        events.last(),
        Some(&AssistantEvent::Finished {
            result: result.clone()
        })
    );
}

#[test]
fn typed_submit_is_never_spoken() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);

    let ok = f.assistant.submit("open notepad");
    let failed = f.assistant.submit("gibberish");

    assert!(matches!(ok, ActionResult::Ok { .. }));
    assert!(matches!(failed, ActionResult::Failed { .. }));
    assert!(tts.spoken().is_empty());
    assert!(!f
        .events
        .lock()
        .unwrap()
        .contains(&state(AssistantState::Speaking)));
}

#[test]
fn cancel_during_speaking_stops_speech_and_goes_idle() {
    let tts = Arc::new(FakeTts::gated());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.start_listening().unwrap();
    let speaking = {
        let a = Arc::clone(&f.assistant);
        std::thread::spawn(move || a.submit_voice("open notepad"))
    };
    wait_until("speech to start", || tts.spoken().len() == 1);
    assert_eq!(f.assistant.state(), AssistantState::Speaking);

    f.assistant.cancel();

    assert_eq!(tts.stop_count(), 1);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    let result = speaking.join().unwrap();
    assert!(
        matches!(result, ActionResult::Ok { .. }),
        "the caller still gets the true result: {result:?}"
    );
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(finished_count(&f.events), 0);
}

#[test]
fn cancel_between_reply_ready_and_speak_says_nothing() {
    // The event sink cancels as soon as the assistant announces `Speaking`, which happens
    // after the reply is ready and before `speak` is called. A stop issued before `speak`
    // is entered is not remembered by the real speaker, so the assistant itself must
    // notice it no longer owns the state and stay silent.
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture_with(
        MockOs::default(),
        Box::new(SharedTts(Arc::clone(&tts))),
        |event, assistant| {
            if *event == state(AssistantState::Speaking) {
                assistant.cancel();
            }
        },
    );
    f.assistant.start_listening().unwrap();

    let result = f.assistant.submit_voice("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert!(tts.spoken().is_empty(), "spoke {:?}", tts.spoken());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(finished_count(&f.events), 0);
}

#[test]
fn cancel_during_listening_goes_idle() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.start_listening().unwrap();

    f.assistant.cancel();

    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(
        f.events.lock().unwrap().last(),
        Some(&state(AssistantState::Idle))
    );
}

#[test]
fn submit_voice_after_cancel_runs_nothing() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os.clone(), &tts);
    f.assistant.start_listening().unwrap();
    f.assistant.cancel();
    clear(&f.events);

    let result = f.assistant.submit_voice("open notepad");

    assert_eq!(
        result,
        ActionResult::Failed {
            reason: "I'm not listening. Hold the talk key and try again.".into()
        }
    );
    assert!(os.calls.lock().unwrap().is_empty());
    assert!(tts.spoken().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.events.lock().unwrap().is_empty());
}

#[test]
fn fail_listening_sets_error_emits_finished_and_audits() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.start_listening().unwrap();
    clear(&f.events);

    let result = f.assistant.fail_listening("I didn't hear anything.");

    let expected = ActionResult::Failed {
        reason: "I didn't hear anything.".into(),
    };
    assert_eq!(result, expected);
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(
        *f.events.lock().unwrap(),
        vec![
            state(AssistantState::Error),
            AssistantEvent::Finished { result: expected }
        ]
    );
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["intent"]["type"], "Unknown");
    assert_eq!(lines[0]["intent"]["raw"], "");
    assert_eq!(lines[0]["outcome"]["type"], "Failed");
}

#[test]
fn fail_listening_after_cancel_is_a_noop_on_state() {
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(MockOs::default(), &tts);
    f.assistant.start_listening().unwrap();
    f.assistant.cancel();
    clear(&f.events);

    let result = f.assistant.fail_listening("I didn't hear anything.");

    assert!(matches!(result, ActionResult::Failed { .. }), "{result:?}");
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.events.lock().unwrap().is_empty());
}

#[test]
fn voice_transcript_with_unsafe_request_is_still_refused() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os.clone(), &tts);
    f.assistant.start_listening().unwrap();

    let result = f
        .assistant
        .submit_voice("open file C:\\Windows\\system32\\evil.vbe");

    assert!(matches!(result, ActionResult::Failed { .. }), "{result:?}");
    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Error);
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0]["input"],
        "open file C:\\Windows\\system32\\evil.vbe"
    );
}

#[test]
fn whisper_style_phrases_run_after_the_transcript_is_cleaned() {
    for (heard, call) in [
        (" Open Notepad.", "launch"),
        (" Open GitHub.", "open_url https://github.com"),
        (" Go to YouTube.", "open_url https://www.youtube.com"),
    ] {
        let os = MockOs::default();
        let tts = Arc::new(FakeTts::new());
        let f = voice_fixture(os.clone(), &tts);
        f.assistant.start_listening().unwrap();

        let text = voice::clean_transcript(heard).expect("has content");
        let result = f.assistant.submit_voice(&text);

        assert!(
            matches!(result, ActionResult::Ok { .. }),
            "{heard}: {result:?}"
        );
        let calls = os.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 1, "{heard}");
        assert!(calls[0].starts_with(call), "{heard}: {calls:?}");
    }
}

#[test]
fn typed_submit_while_listening_is_rejected_and_state_stays_listening() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os.clone(), &tts);
    f.assistant.start_listening().unwrap();
    clear(&f.events);

    let result = f.assistant.submit("open notepad");

    assert!(
        matches!(&result, ActionResult::Failed { reason } if reason.contains("busy")),
        "{result:?}"
    );
    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Listening);
    assert!(
        f.events.lock().unwrap().is_empty(),
        "no state change announced"
    );
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["input"], "open notepad");
    assert_eq!(lines[0]["outcome"]["type"], "Failed");

    // The voice command that owns the listen still runs.
    let spoken = f.assistant.submit_voice("open notepad");
    assert!(matches!(spoken, ActionResult::Ok { .. }), "{spoken:?}");
}

// ---------------------------------------------------------------------------
// Running at once, and the installed-app list
// ---------------------------------------------------------------------------

use contracts::InstalledApp;
use std::sync::atomic::{AtomicUsize, Ordering};

fn installed(name: &str, id: &str) -> InstalledApp {
    InstalledApp {
        name: name.into(),
        id: id.into(),
        target: None,
        has_arguments: false,
    }
}

/// A fixture whose installed-app list comes from `lister`. Nothing is read until asked.
fn fixture_listing(
    os: MockOs,
    lister: impl Fn() -> io::Result<Vec<InstalledApp>> + Send + Sync + 'static,
) -> Fixture {
    fixture_built(os, None, |a| a.with_app_lister(Box::new(lister)))
}

fn decisions(path: &Path) -> Vec<String> {
    audit_lines(path)
        .iter()
        .map(|line| line["decision"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn typed_and_spoken_actions_are_audited_as_run_at_once() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let f = voice_fixture(os.clone(), &tts);

    f.assistant.submit("open notepad");
    f.assistant.start_listening().unwrap();
    f.assistant.submit_voice("open github");
    f.assistant.submit("open definitely-not-an-app");

    assert_eq!(os.calls.lock().unwrap().len(), 2);
    assert_eq!(decisions(&f.audit_path), ["auto", "auto", ""]);
    assert!(audit_lines(&f.audit_path)
        .iter()
        .all(|line| line["source"] == "rules"));
}

#[test]
fn an_installed_app_opens_at_once() {
    let os = MockOs::default();
    let f = fixture_listing(os.clone(), || Ok(vec![installed("Foo Paint", "foo-id")]));
    f.assistant.refresh_apps();

    let result = f.assistant.submit("open paint");

    assert_eq!(
        result,
        ActionResult::Ok {
            message: "Launched Foo Paint".into()
        }
    );
    assert_eq!(*os.calls.lock().unwrap(), ["launch_installed foo-id"]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f.audit_path), ["auto"]);
}

#[test]
fn an_unknown_name_rereads_the_list_once() {
    let os = MockOs::default();
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    // The app shows up from the second reading on.
    let f = fixture_listing(os.clone(), move || {
        let read = counter.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(if read >= 2 {
            vec![installed("Foo Paint", "foo-id")]
        } else {
            Vec::new()
        })
    });
    f.assistant.refresh_apps();
    assert_eq!(reads.load(Ordering::SeqCst), 1);

    let found = f.assistant.submit("open foo paint");

    assert!(matches!(found, ActionResult::Ok { .. }), "{found:?}");
    assert_eq!(*os.calls.lock().unwrap(), ["launch_installed foo-id"]);
    assert_eq!(reads.load(Ordering::SeqCst), 2);

    let missing = f.assistant.submit("open bar");

    assert_eq!(
        missing,
        ActionResult::Failed {
            reason: "I don't know an app called \"bar\".".into()
        }
    );
    assert_eq!(
        reads.load(Ordering::SeqCst),
        3,
        "read once more, not in a loop"
    );

    f.assistant.submit("open notepad");
    f.assistant.submit("open foo paint");
    assert_eq!(
        reads.load(Ordering::SeqCst),
        3,
        "known names are not reread"
    );
}

#[test]
fn a_failed_list_does_not_claim_the_app_is_missing() {
    let os = MockOs::default();
    let f = fixture_listing(os.clone(), || Err(io::Error::other("no list today")));
    f.assistant.refresh_apps();

    let builtin = f.assistant.submit("open notepad");
    let unknown = f.assistant.submit("open x");

    assert!(matches!(builtin, ActionResult::Ok { .. }), "{builtin:?}");
    assert_eq!(
        unknown,
        ActionResult::Failed {
            reason: "I couldn't read your installed apps, so I can't open \"x\".".into()
        }
    );
    assert_eq!(os.calls.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_reread_keeps_the_list_it_had() {
    let os = MockOs::default();
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    let f = fixture_listing(os.clone(), move || {
        if counter.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(vec![installed("Foo Paint", "foo-id")])
        } else {
            Err(io::Error::other("no list today"))
        }
    });
    f.assistant.refresh_apps();

    let unknown = f.assistant.submit("open x");
    let known = f.assistant.submit("open foo paint");

    assert_eq!(
        unknown,
        ActionResult::Failed {
            reason: "I couldn't read your installed apps, so I can't open \"x\".".into()
        }
    );
    assert!(matches!(known, ActionResult::Ok { .. }), "{known:?}");
}

#[test]
fn changing_settings_keeps_the_installed_apps() {
    let os = MockOs::default();
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    let f = fixture_listing(os.clone(), move || {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(vec![installed("Foo Paint", "foo-id")])
    });
    f.assistant.refresh_apps();

    f.assistant.set_config(config_with_app("foo", "foo.exe"));
    let result = f.assistant.submit("open foo paint");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(*os.calls.lock().unwrap(), ["launch_installed foo-id"]);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn refresh_apps_holds_no_lock_while_listing() {
    let os = MockOs::default();
    let cell: Arc<OnceLock<std::sync::Weak<Assistant>>> = Arc::default();
    let seen = Arc::clone(&cell);
    let inner: Arc<Mutex<Option<ActionResult>>> = Arc::default();
    let inner_result = Arc::clone(&inner);
    let f = fixture_listing(os.clone(), move || {
        if let Some(assistant) = seen.get().and_then(std::sync::Weak::upgrade) {
            *inner_result.lock().unwrap() = Some(assistant.submit("open notepad"));
        }
        Ok(Vec::new())
    });
    cell.set(Arc::downgrade(&f.assistant)).ok().unwrap();

    f.assistant.refresh_apps();

    let result = inner.lock().unwrap().clone();
    assert!(
        matches!(result, Some(ActionResult::Ok { .. })),
        "{result:?}"
    );
}

#[test]
fn without_a_lister_an_unknown_name_is_reported_as_before() {
    let f = fixture(MockOs::default());
    f.assistant.refresh_apps();
    assert_eq!(
        f.assistant.submit("open x"),
        ActionResult::Failed {
            reason: "I don't know an app called \"x\".".into()
        }
    );
}

const STUDIO_WORDS: [&str; 6] = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot"];

/// Six installed apps that all match "studio".
fn studios() -> Vec<InstalledApp> {
    STUDIO_WORDS
        .iter()
        .map(|word| installed(&format!("Studio {word}"), &format!("id-{word}")))
        .collect()
}

#[test]
fn an_ambiguous_name_is_shown_but_its_matches_are_not_audited() {
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let assistant = Assistant::new(
        SafetyConfig::default_windows(),
        Box::new(os.clone()),
        AuditLog::new(audit_path.clone()),
        Box::new(|_| {}),
    )
    .with_speaker(Box::new(SharedTts(Arc::clone(&tts))))
    .with_app_lister(Box::new(|| Ok(studios())));
    assistant.refresh_apps();
    let shown = "Several apps match: Studio Alpha, Studio Bravo, Studio Charlie, Studio Delta, \
                 Studio Echo. Say the full name.";

    let typed = assistant.submit("open studio");
    assistant.start_listening().unwrap();
    let spoken = assistant.submit_voice("open studio");

    for result in [&typed, &spoken] {
        assert_eq!(
            *result,
            ActionResult::Failed {
                reason: shown.into()
            }
        );
    }
    assert_eq!(tts.spoken(), [voice::speakable(shown)]);
    assert!(os.calls.lock().unwrap().is_empty());
    let lines = audit_lines(&audit_path);
    assert_eq!(lines.len(), 2);
    for line in &lines {
        assert_eq!(
            line["outcome"]["reason"],
            "Several apps matched (6); nothing opened."
        );
    }
    let text = std::fs::read_to_string(&audit_path).unwrap();
    for word in STUDIO_WORDS {
        assert!(!text.contains(word), "{word} in {text}");
    }
    assert!(!text.contains("id-"), "{text}");
}

/// A lister that says when it is entered, then blocks until the test lets it go, and then
/// lists `app`. The test lets it go only after it has called `cancel`.
fn blocking_lister(
    app: InstalledApp,
) -> (
    impl Fn() -> io::Result<Vec<InstalledApp>> + Send + Sync + 'static,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    let entered_tx = Mutex::new(entered_tx);
    let go_rx = Mutex::new(go_rx);
    let lister = move || {
        entered_tx.lock().unwrap().send(()).unwrap();
        go_rx.lock().unwrap().recv().unwrap();
        Ok(vec![app.clone()])
    };
    (lister, entered_rx, go_tx)
}

#[test]
fn a_command_cancelled_before_it_launches_opens_nothing() {
    let os = MockOs::default();
    let (lister, entered, go) = blocking_lister(installed("Foo Paint", "foo-id"));
    let f = fixture_listing(os.clone(), lister);
    let assistant = Arc::clone(&f.assistant);
    let running = std::thread::spawn(move || assistant.submit("open foo paint"));

    // The unknown name makes the command read the list; cancel while it does.
    entered.recv().unwrap();
    f.assistant.cancel();
    go.send(()).unwrap();
    let result = running.join().unwrap();

    assert_eq!(
        result,
        ActionResult::Failed {
            reason: "Cancelled, so nothing was opened.".into()
        }
    );
    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f.audit_path), ["dropped"]);
    assert_eq!(finished_count(&f.events), 0);
}
