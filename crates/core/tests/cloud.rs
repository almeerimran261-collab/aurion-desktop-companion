//! Asking the cloud model: when it happens, what is sent, and what comes back.
//! Every provider here is a `FakeProvider`; nothing touches a network.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use actions::OsAdapter;
use aurion_core::{Assistant, KnownFolders};
use contracts::{ActionResult, AssistantEvent, AssistantState};
use llm::testing::{reply, FakeProvider};
use llm::{Exchange, LlmError, LlmReply, ReplyKind};
use safety::{AuditLog, SafetyConfig};
use voice::testing::FakeTts;
use voice::{TtsEngine, VoiceError};

const NOT_UNDERSTOOD: &str = "I didn't understand that. Try \"open notepad\", \"open folder D:\\work\" or \"go to github.com\".";
const DROPPED: &str = "Cancelled, so I ignored Groq's reply.";

#[derive(Clone, Default)]
struct MockOs {
    calls: Arc<Mutex<Vec<String>>>,
}

impl MockOs {
    fn record(&self, what: String) -> io::Result<()> {
        self.calls.lock().unwrap().push(what);
        Ok(())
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

type Events = Arc<Mutex<Vec<AssistantEvent>>>;

struct Fixture {
    assistant: Arc<Assistant>,
    provider: FakeProvider,
    os: MockOs,
    tts: Arc<FakeTts>,
    events: Events,
    audit_path: PathBuf,
    _dir: tempfile::TempDir,
}

/// An assistant with `provider` attached and cloud use still off, as a new one is.
fn fixture_off(provider: FakeProvider) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let os = MockOs::default();
    let tts = Arc::new(FakeTts::new());
    let assistant = Arc::new(
        Assistant::new(
            SafetyConfig::default_windows(),
            Box::new(os.clone()),
            AuditLog::new(audit_path.clone()),
            Box::new(move |event| sink.lock().unwrap().push(event)),
        )
        .with_speaker(Box::new(SharedTts(Arc::clone(&tts))))
        .with_cloud(Box::new(provider.clone()), KnownFolders::default()),
    );
    Fixture {
        assistant,
        provider,
        os,
        tts,
        events,
        audit_path,
        _dir: dir,
    }
}

fn fixture_with(provider: FakeProvider) -> Fixture {
    let f = fixture_off(provider);
    f.assistant.set_cloud_enabled(true);
    f
}

fn fixture(results: Vec<Result<LlmReply, LlmError>>) -> Fixture {
    fixture_with(FakeProvider::new(results))
}

fn answer(text: &str) -> Result<LlmReply, LlmError> {
    Ok(reply(ReplyKind::Answer, text))
}

fn answers(texts: &[&str]) -> Vec<Result<LlmReply, LlmError>> {
    texts.iter().map(|text| answer(text)).collect()
}

fn answered(text: &str) -> ActionResult {
    ActionResult::Answer { text: text.into() }
}

fn failed(reason: impl Into<String>) -> ActionResult {
    ActionResult::Failed {
        reason: reason.into(),
    }
}

fn finished(events: &Events) -> Vec<ActionResult> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            AssistantEvent::Finished { result } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

fn audit_lines(path: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// The sentences in the history of the newest request.
fn last_history(provider: &FakeProvider) -> Vec<String> {
    let requests = provider.requests();
    let history = &requests.last().expect("a request").history;
    history.iter().map(|e| e.user.clone()).collect()
}

fn spawn_submit(f: &Fixture, text: &'static str) -> std::thread::JoinHandle<ActionResult> {
    let assistant = Arc::clone(&f.assistant);
    std::thread::spawn(move || assistant.submit(text))
}

#[test]
fn with_cloud_off_nothing_is_asked() {
    let f = fixture_off(FakeProvider::new(Vec::new()));

    let result = f.assistant.submit("what is the weather");

    assert_eq!(result, failed(NOT_UNDERSTOOD));
    assert!(f.provider.requests().is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(audit_lines(&f.audit_path)[0]["source"], "rules");
}

#[test]
fn without_a_key_nothing_is_asked() {
    let f = fixture(Vec::new());
    f.provider.set_ready(false);

    let result = f.assistant.submit("what is the weather");

    assert_eq!(result, failed(NOT_UNDERSTOOD));
    assert!(f.provider.requests().is_empty());
    assert_eq!(audit_lines(&f.audit_path)[0]["source"], "rules");
}

#[test]
fn built_in_commands_are_never_asked() {
    let f = fixture(Vec::new());

    let result = f.assistant.submit("open notepad");

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(f.os.calls.lock().unwrap().len(), 1);
    // Neither are cancel words or refusals of a real path or address.
    for text in [
        "cancel",
        "stop it",
        "go to javascript:alert(1)",
        r"open folder \\server\share",
        r"open file C:\Windows\System32\notepad.exe",
    ] {
        f.assistant.submit(text);
    }
    assert!(f.provider.requests().is_empty());
    assert!(audit_lines(&f.audit_path)
        .iter()
        .all(|line| line["source"] == "rules" && line["decision"].is_null()));
}

#[test]
fn an_unknown_sentence_gets_an_answer() {
    let f = fixture(answers(&["It is sunny."]));

    let result = f.assistant.submit("what is the weather");

    assert_eq!(result, answered("It is sunny."));
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(f.os.calls.lock().unwrap().is_empty());
    assert!(f.tts.spoken().is_empty(), "typed commands are not spoken");
    assert_eq!(finished(&f.events), vec![result]);

    let requests = f.provider.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.sentence, "what is the weather");
    assert!(request.history.is_empty());
    assert!(request.app_names.contains(&"notepad".to_string()));
    assert!(request.site_names.contains(&"github".to_string()));
    assert!(request.app_names.is_sorted());
    assert!(request.site_names.is_sorted());
    for name in request.app_names.iter().chain(&request.site_names) {
        let name = name.to_lowercase();
        assert!(!name.contains(".exe") && !name.contains("http"), "{name}");
    }
}

#[test]
fn the_names_sent_are_those_of_the_current_config() {
    let f = fixture(answers(&["ok"]));
    let mut cfg = SafetyConfig::default();
    cfg.apps.insert("zed".into(), PathBuf::from("zed.exe"));
    cfg.apps.insert("abc".into(), PathBuf::from("abc.exe"));
    cfg.sites
        .insert("mail".into(), "https://mail.example.com".into());
    f.assistant.set_config(cfg);

    f.assistant.submit("tell me something");

    let request = &f.provider.requests()[0];
    assert_eq!(request.app_names, ["abc", "zed"]);
    assert_eq!(request.site_names, ["mail"]);
}

#[test]
fn a_very_long_sentence_is_cut_before_it_leaves() {
    let f = fixture(answers(&["ok", "ok"]));
    let long = "\u{e9} ".repeat(1000);

    f.assistant.submit(&long);
    f.assistant.submit("and again");

    let requests = f.provider.requests();
    assert_eq!(requests[0].sentence.chars().count(), 1000);
    assert_eq!(requests[1].history[0].user.chars().count(), 1000);
}

#[test]
fn the_audit_never_contains_the_answer() {
    let f = fixture(answers(&["SECRET-ANSWER-TEXT"]));

    f.assistant.submit("what is the weather");

    let text = std::fs::read_to_string(&f.audit_path).unwrap();
    assert!(!text.contains("SECRET-ANSWER-TEXT"), "{text}");
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["input"], "what is the weather");
    assert_eq!(lines[0]["source"], "cloud");
    assert_eq!(lines[0]["decision"], "answered");
    assert_eq!(lines[0]["outcome"]["type"], "Ok");
    assert_eq!(lines[0]["outcome"]["message"], "Answered.");
}

#[test]
fn failures_are_reported_honestly() {
    let errors = [
        LlmError::Offline,
        LlmError::BadKey,
        LlmError::RateLimited,
        LlmError::Server(503),
        LlmError::Timeout,
        LlmError::BadReply,
        LlmError::KeyUnreadable,
    ];
    for error in errors {
        let f = fixture(vec![Err(error.clone()), Err(error.clone()), answer("fine")]);

        let unknown = f.assistant.submit("what is the weather");

        assert_eq!(unknown, failed(error.to_string()));
        assert_eq!(f.assistant.state(), AssistantState::Error);
        assert_eq!(finished(&f.events), vec![unknown]);

        let banana = f.assistant.submit("open banana");

        let ActionResult::Failed { reason } = banana else {
            panic!("expected Failed, got {banana:?}");
        };
        let cloud = error.to_string();
        assert!(reason.contains("banana"), "{reason}");
        assert!(reason.ends_with(&format!(" {cloud}")), "{reason}");
        for line in audit_lines(&f.audit_path) {
            assert_eq!(line["source"], "cloud");
            assert_eq!(line["decision"], "failed");
            assert_eq!(line["outcome"]["type"], "Failed");
        }

        f.assistant.submit("hello there");
        assert!(last_history(&f.provider).is_empty(), "{error:?}");
    }
}

#[test]
fn a_suggested_action_is_not_run_yet() {
    let f = fixture(vec![
        Ok(reply(ReplyKind::OpenApp, "notepad")),
        Ok(reply(ReplyKind::OpenSite, "github")),
        Ok(reply(ReplyKind::OpenFolder, "Downloads")),
        Ok(reply(ReplyKind::OpenFile, r"Documents\a.txt")),
    ]);

    for _ in 0..4 {
        let result = f.assistant.submit("could you sort that out");
        assert_eq!(result, failed(LlmError::BadReply.to_string()));
    }

    assert!(f.os.calls.lock().unwrap().is_empty());
}

#[test]
fn history_is_capped_cleared_and_skips_built_ins() {
    let f = fixture(answers(&["a"; 12]));
    for n in 1..=7 {
        f.assistant.submit(&format!("question {n}"));
        if n == 4 {
            f.assistant.submit("open notepad");
        }
    }

    f.assistant.submit("question 8");

    assert_eq!(
        last_history(&f.provider),
        [
            "question 2",
            "question 3",
            "question 4",
            "question 5",
            "question 6",
            "question 7"
        ]
    );
    let requests = f.provider.requests();
    assert_eq!(
        requests.last().unwrap().history[0],
        Exchange {
            user: "question 2".into(),
            reply: reply(ReplyKind::Answer, "a").raw,
            outcome: "shown",
        }
    );

    f.assistant.clear_chat();
    f.assistant.submit("after clearing");
    assert!(last_history(&f.provider).is_empty());

    f.assistant.set_cloud_enabled(true);
    f.assistant.submit("still on");
    assert_eq!(last_history(&f.provider), ["after clearing"]);

    f.assistant.set_cloud_enabled(false);
    f.assistant.set_cloud_enabled(true);
    f.assistant.submit("after off and on");
    assert!(last_history(&f.provider).is_empty());
}

#[test]
fn a_chat_cleared_while_waiting_does_not_keep_that_exchange() {
    for clear in [
        (|a: &Assistant| a.clear_chat()) as fn(&Assistant),
        |a: &Assistant| {
            a.set_cloud_enabled(false);
            a.set_cloud_enabled(true);
        },
    ] {
        let (provider, gate) = FakeProvider::gated(answers(&["one", "two"]));
        let f = fixture_with(provider);
        let first = spawn_submit(&f, "first");
        gate.wait_started();

        clear(&f.assistant);
        gate.release();

        assert_eq!(first.join().unwrap(), answered("one"));
        gate.release();
        f.assistant.submit("second");
        assert!(last_history(&f.provider).is_empty());
    }
}

#[test]
fn a_late_reply_after_cancel_changes_nothing() {
    for late in [answer("LATE-ANSWER"), Err(LlmError::Timeout)] {
        let (provider, gate) = FakeProvider::gated(vec![late, answer("two"), answer("three")]);
        let f = fixture_with(provider);
        f.assistant.start_listening().unwrap();
        let first = {
            let a = Arc::clone(&f.assistant);
            std::thread::spawn(move || a.submit_voice("first"))
        };
        gate.wait_started();

        // The state lock is free while the provider is being asked.
        f.assistant.cancel();
        assert_eq!(f.assistant.state(), AssistantState::Idle);
        let second = spawn_submit(&f, "second");
        gate.wait_started();
        f.events.lock().unwrap().clear();

        gate.release();

        assert_eq!(first.join().unwrap(), failed(DROPPED));
        assert!(
            f.events.lock().unwrap().is_empty(),
            "nothing is announced for a dropped reply: {:?}",
            f.events.lock().unwrap()
        );
        assert!(f.tts.spoken().is_empty());
        assert_eq!(f.assistant.state(), AssistantState::Processing);
        let lines = audit_lines(&f.audit_path);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["input"], "first");
        assert_eq!(lines[0]["source"], "cloud");
        assert_eq!(lines[0]["decision"], "dropped");
        assert_eq!(lines[0]["outcome"]["reason"], DROPPED);

        gate.release();
        assert_eq!(second.join().unwrap(), answered("two"));
        gate.release();
        f.assistant.submit("third");
        assert_eq!(last_history(&f.provider), ["second"]);
    }
}

#[test]
fn a_spoken_question_is_answered_aloud() {
    let f = fixture(answers(&["Paris is the capital of France."]));
    f.assistant.start_listening().unwrap();
    f.events.lock().unwrap().clear();

    let result = f.assistant.submit_voice("what is the capital of france");

    assert_eq!(result, answered("Paris is the capital of France."));
    assert_eq!(
        f.tts.spoken(),
        vec![voice::speakable("Paris is the capital of France.")]
    );
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    let states: Vec<AssistantEvent> = f.events.lock().unwrap().clone();
    assert!(states.contains(&AssistantEvent::StateChanged {
        state: AssistantState::Speaking
    }));
    assert_eq!(finished(&f.events), vec![result]);
}
