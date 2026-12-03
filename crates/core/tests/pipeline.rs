use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use actions::OsAdapter;
use aurion_core::Assistant;
use contracts::{ActionResult, AssistantEvent, AssistantState};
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
    let dir = tempfile::tempdir().unwrap();
    let audit_path = audit_path.unwrap_or_else(|| dir.path().join("audit.jsonl"));
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let assistant = Arc::new(Assistant::new(
        SafetyConfig::default_windows(),
        Box::new(os),
        AuditLog::new(audit_path.clone()),
        Box::new(move |event| sink.lock().unwrap().push(event)),
    ));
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
