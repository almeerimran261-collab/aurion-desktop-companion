//! Asking the cloud model: when it happens, what is sent, and what comes back.
//! Every provider here is a `FakeProvider`; nothing touches a network.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use actions::OsAdapter;
use contracts::{
    ActionResult, AssistantEvent, AssistantState, Confirmation, InstalledApp, VisualizerView,
};
use llm::testing::{reply, FakeProvider};
use llm::{Exchange, KeyStatus, LlmError, LlmReply, ReplyKind};
use milo_core::{Assistant, KnownFolders};
use safety::{AuditLog, SafetyConfig};
use voice::testing::FakeTts;
use voice::{TtsEngine, VoiceError};

const NOT_UNDERSTOOD: &str = "I didn't understand that. Try \"open notepad\", \"open folder D:\\work\" or \"go to github.com\".";
const DROPPED: &str = "Cancelled, so I ignored Groq's reply.";
const CLOUD_OFF: &str = "Cloud use was turned off, so I ignored Groq's reply.";
const NO_KEY: &str = "Cloud use is on, but no Groq API key is saved. Add it in Settings.";
const KEY_UNREADABLE: &str = "I couldn't read your API key. Save it again in Settings.";
const USE_BUTTONS: &str =
    "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons.";

#[derive(Clone, Default)]
struct MockOs {
    calls: Arc<Mutex<Vec<String>>>,
    fail: bool,
    /// The assistant, once built: each call records the state it sees, which it could not
    /// read if the state lock were held during the call.
    probe: Arc<OnceLock<Weak<Assistant>>>,
    states: Arc<Mutex<Vec<AssistantState>>>,
}

impl MockOs {
    fn record(&self, what: String) -> io::Result<()> {
        if let Some(assistant) = self.probe.get().and_then(Weak::upgrade) {
            self.states.lock().unwrap().push(assistant.state());
        }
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
    fixture_built(provider, MockOs::default(), KnownFolders::default(), |a| a)
}

/// An assistant with cloud use off, built with `os`, `folders` and whatever `extra` adds.
fn fixture_built(
    provider: FakeProvider,
    os: MockOs,
    folders: KnownFolders,
    extra: impl FnOnce(Assistant) -> Assistant,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let tts = Arc::new(FakeTts::new());
    let assistant = Arc::new(extra(
        Assistant::new(
            SafetyConfig::default_windows(),
            Box::new(os.clone()),
            AuditLog::new(audit_path.clone()),
            Box::new(move |event| sink.lock().unwrap().push(event)),
        )
        .with_speaker(Box::new(SharedTts(Arc::clone(&tts))))
        .with_cloud(Box::new(provider.clone()), folders)
        .with_app_lister(Box::new(|| Ok(tools()))),
    ));
    assistant.refresh_apps();
    os.probe.set(Arc::downgrade(&assistant)).ok().unwrap();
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

const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
const TOOL_QUESTION: &str = "Open this system tool?";
const TOOL_CALL: &str = "launch_installed powershell-id";

fn installed(name: &str, id: &str, target: Option<&str>) -> InstalledApp {
    InstalledApp {
        name: name.into(),
        id: id.into(),
        target: target.map(PathBuf::from),
        has_arguments: false,
    }
}

/// The installed-app list every fixture reads: three system tools and an ordinary app.
fn tools() -> Vec<InstalledApp> {
    vec![
        installed("Windows PowerShell", "powershell-id", Some(POWERSHELL)),
        installed(
            "Command Prompt",
            "cmd-id",
            Some(r"C:\Windows\System32\cmd.exe"),
        ),
        installed("Git Bash", "gitbash-id", None),
        installed("Spotify", "SpotifyAB.Spotify", None),
    ]
}

fn tool_detail() -> String {
    format!("Windows PowerShell: {POWERSHELL}")
}

fn launch_states(f: &Fixture) -> Vec<AssistantState> {
    f.os.states.lock().unwrap().clone()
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
fn without_a_usable_key_nothing_is_sent_and_the_reason_says_why() {
    for (status, why) in [
        (KeyStatus::Missing, NO_KEY),
        (KeyStatus::Unreadable, KEY_UNREADABLE),
    ] {
        let f = fixture(Vec::new());
        f.provider.set_key_status(status);

        let unknown = f.assistant.submit("what is the weather");
        let banana = f.assistant.submit("open banana");

        assert_eq!(
            unknown,
            failed(format!("{NOT_UNDERSTOOD} {why}")),
            "{status:?}"
        );
        assert_eq!(
            banana,
            failed(format!("I don't know an app called \"banana\". {why}")),
            "{status:?}"
        );
        assert_eq!(finished(&f.events), [unknown, banana], "{status:?}");
        assert_eq!(f.assistant.state(), AssistantState::Error);
        assert!(f.provider.requests().is_empty(), "{status:?}");
        assert!(audit_lines(&f.audit_path)
            .iter()
            .all(|line| line["source"] == "rules" && line["decision"].is_null()));
    }
}

#[test]
fn with_cloud_off_a_missing_key_changes_nothing() {
    let f = fixture_off(FakeProvider::new(Vec::new()));
    f.provider.set_key_status(KeyStatus::Missing);

    assert_eq!(
        f.assistant.submit("what is the weather"),
        failed(NOT_UNDERSTOOD)
    );
}

#[test]
fn built_in_commands_are_never_asked() {
    let f = fixture(Vec::new());
    let key_reads = Arc::new(AtomicUsize::new(0));
    let reads = Arc::clone(&key_reads);
    f.provider.on_key_status(move || {
        reads.fetch_add(1, Ordering::SeqCst);
    });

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
    assert_eq!(
        key_reads.load(Ordering::SeqCst),
        0,
        "the key is not even read"
    );
    assert!(audit_lines(&f.audit_path)
        .iter()
        .all(|line| line["source"] == "rules"));
    // Only the command that ran is marked as run at once.
    assert_eq!(decisions(&f), ["auto", "", "", "", "", ""]);
}

#[test]
fn a_visualizer_request_is_never_asked_but_a_sentence_only_containing_its_words_is() {
    let f = fixture(answers(&["I can't open files by description."]));
    let key_reads = Arc::new(AtomicUsize::new(0));
    let reads = Arc::clone(&key_reads);
    f.provider.on_key_status(move || {
        reads.fetch_add(1, Ordering::SeqCst);
    });

    for text in ["open the visualizer", "show me a linked list"] {
        let result = f.assistant.submit(text);
        assert!(
            matches!(result, ActionResult::Ok { .. }),
            "{text}: {result:?}"
        );
    }
    assert!(f.provider.requests().is_empty());
    assert_eq!(key_reads.load(Ordering::SeqCst), 0);
    assert_eq!(
        os_calls(&f),
        ["show_visualizer Bubble", "show_visualizer LinkedList"]
    );

    // Not a visualizer request: it goes to the model as before.
    let result = f.assistant.submit("show me the linked list file");
    assert_eq!(result, answered("I can't open files by description."));
    let requests = f.provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].sentence, "show me the linked list file");
    let sources: Vec<_> = audit_lines(&f.audit_path)
        .iter()
        .map(|line| line["source"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(sources, ["rules", "rules", "cloud"]);
}

#[test]
fn a_lone_yes_or_no_is_never_sent() {
    let f = fixture(Vec::new());
    for text in ["yes", "No", "OK", "okay.", " Yes! ", "\"ok\""] {
        f.assistant.start_listening().unwrap();
        assert_eq!(
            f.assistant.submit_voice(text),
            failed(NOT_UNDERSTOOD),
            "{text}"
        );
        assert_eq!(f.assistant.submit(text), failed(NOT_UNDERSTOOD), "{text}");
    }
    assert!(f.provider.requests().is_empty());
}

#[test]
fn a_typed_yes_drops_the_question_and_runs_nothing() {
    for text in ["yes", "No.", "Okay", "ok!"] {
        let f = fixture(vec![suggestion(ReplyKind::OpenApp, "powershell")]);
        let question = ask(&f);

        let result = f.assistant.submit(text);

        assert_eq!(result, failed(USE_BUTTONS), "{text}");
        assert_eq!(finished(&f.events), [result], "{text}");
        assert_eq!(f.provider.requests().len(), 1, "{text}");
        assert_eq!(f.assistant.confirm(question.id), failed(NO_LONGER_OPEN));
        assert!(os_calls(&f).is_empty(), "{text}");
        assert_eq!(decisions(&f), ["dropped", ""], "{text}");
    }
}

#[test]
fn the_reply_kept_in_the_history_is_cut() {
    let long = "\u{e9}".repeat(2000);
    let f = fixture(answers(&[&long, "ok"]));

    assert_eq!(f.assistant.submit("tell me a lot"), answered(&long));
    f.assistant.submit("and again");

    let requests = f.provider.requests();
    let kept: serde_json::Value = serde_json::from_str(&requests[1].history[0].reply).unwrap();
    assert_eq!(kept["kind"], "answer");
    assert_eq!(kept["value"].as_str().unwrap(), "\u{e9}".repeat(1000));
}

#[test]
fn cloud_turned_off_before_sending_sends_nothing() {
    let f = fixture(Vec::new());
    let assistant = Arc::downgrade(&f.assistant);
    // Turned off after the checks that chose the model, before anything is sent.
    f.provider.on_key_status(move || {
        if let Some(assistant) = assistant.upgrade() {
            assistant.set_cloud_enabled(false);
        }
    });

    let result = f.assistant.submit("what is the weather");

    assert_eq!(result, failed(CLOUD_OFF));
    assert!(f.provider.requests().is_empty());
    assert_eq!(finished(&f.events), [failed(CLOUD_OFF)]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f), ["dropped"]);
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
        LlmError::TooLarge,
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

const NO_LONGER_OPEN: &str = "That question is no longer open.";
const CHANGED: &str = "That changed since I asked, so I didn't run it.";
const HIDDEN: &str = "I dropped a suggestion because the window was hidden.";
const STOPPED_WAITING: &str = "I stopped waiting, so nothing was opened.";
const DECLINED: &str = "Okay, I didn't open it.";
const NOT_LISTENING: &str = "I'm not listening. Hold the talk key and try again.";
const VAGUE: &str = "could you sort that out";

fn suggestion(kind: ReplyKind, value: &str) -> Result<LlmReply, LlmError> {
    Ok(reply(kind, value))
}

fn questions(events: &Events) -> Vec<Confirmation> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            AssistantEvent::ConfirmRequested { confirmation } => Some(confirmation.clone()),
            _ => None,
        })
        .collect()
}

fn os_calls(f: &Fixture) -> Vec<String> {
    f.os.calls.lock().unwrap().clone()
}

fn notepad_exe() -> PathBuf {
    SafetyConfig::default_windows().apps["notepad"].clone()
}

/// The path as `safety` reports it: canonical, without the `\\?\` prefix.
fn canonical(path: &Path) -> String {
    let full = std::fs::canonicalize(path).unwrap();
    let text = full.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

/// Submit a vague sentence the model answers with a suggestion; return the question asked.
fn ask(f: &Fixture) -> Confirmation {
    let result = f.assistant.submit(VAGUE);
    assert_eq!(result, ActionResult::NeedsConfirmation);
    questions(&f.events).last().cloned().expect("a question")
}

fn decisions(f: &Fixture) -> Vec<String> {
    audit_lines(&f.audit_path)
        .iter()
        .map(|line| line["decision"].as_str().unwrap_or("").to_string())
        .collect()
}

/// The outcome words of the history in the newest request.
fn history_outcomes(provider: &FakeProvider) -> Vec<&'static str> {
    let requests = provider.requests();
    let history = &requests.last().expect("a request").history;
    history.iter().map(|e| e.outcome).collect()
}

/// A fixture whose Documents folder is a fresh temporary folder.
fn fixture_with_documents(
    results: Vec<Result<LlmReply, LlmError>>,
    os: MockOs,
) -> (Fixture, tempfile::TempDir) {
    let docs = tempfile::tempdir().unwrap();
    let folders = KnownFolders::new(vec![("documents", docs.path().to_path_buf())]);
    let f = fixture_built(FakeProvider::new(results), os, folders, |a| a);
    f.assistant.set_cloud_enabled(true);
    (f, docs)
}

#[test]
fn a_cloud_suggestion_runs_at_once() {
    let downloads = tempfile::tempdir().unwrap();
    let folders = KnownFolders::new(vec![("downloads", downloads.path().to_path_buf())]);
    let f = fixture_built(
        FakeProvider::new(vec![
            suggestion(ReplyKind::OpenFolder, "Downloads"),
            answer("ok"),
        ]),
        MockOs::default(),
        folders,
        |a| a,
    );
    f.assistant.set_cloud_enabled(true);

    let result = f.assistant.submit(VAGUE);

    let ActionResult::Ok { message } = &result else {
        panic!("expected Ok, got {result:?}");
    };
    assert!(message.ends_with("(suggested by Groq)"), "{message}");
    assert_eq!(
        os_calls(&f),
        [format!("open_path {}", canonical(downloads.path()))]
    );
    assert_eq!(launch_states(&f), [AssistantState::Processing]);
    assert!(questions(&f.events).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(finished(&f.events), [result]);
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["input"], VAGUE);
    assert_eq!(lines[0]["source"], "cloud");
    assert_eq!(lines[0]["decision"], "auto");
    assert_eq!(lines[0]["intent"]["type"], "OpenFolder");
    assert_eq!(lines[0]["outcome"]["type"], "Ok");

    f.assistant.submit("and then");
    assert_eq!(history_outcomes(&f.provider), ["opened"]);
}

#[test]
fn a_spoken_suggestion_runs_at_once_and_says_so() {
    let f = fixture(vec![suggestion(ReplyKind::OpenApp, "notepad")]);
    f.assistant.start_listening().unwrap();

    let result = f.assistant.submit_voice(VAGUE);

    let ActionResult::Ok { message } = &result else {
        panic!("expected Ok, got {result:?}");
    };
    assert!(message.ends_with("(suggested by Groq)"), "{message}");
    assert_eq!(
        os_calls(&f),
        [format!("launch {}", notepad_exe().display())]
    );
    assert_eq!(f.tts.spoken(), [voice::speakable(message)]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f), ["auto"]);
}

#[test]
fn a_system_tool_suggestion_waits_for_yes() {
    let f = fixture(vec![
        suggestion(ReplyKind::OpenApp, "powershell"),
        answer("ok"),
    ]);

    let question = ask(&f);

    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Confirming);
    assert_eq!(question.question, TOOL_QUESTION);
    assert_eq!(question.detail, tool_detail());
    assert!(finished(&f.events).is_empty(), "nothing has finished yet");
    assert!(audit_lines(&f.audit_path).is_empty());

    let result = f.assistant.confirm(question.id);

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert_eq!(os_calls(&f), [TOOL_CALL]);
    assert_eq!(launch_states(&f), [AssistantState::Processing]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(finished(&f.events), vec![result]);
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["input"], VAGUE);
    assert_eq!(lines[0]["source"], "cloud");
    assert_eq!(lines[0]["decision"], "confirmed");
    assert_eq!(lines[0]["intent"]["type"], "OpenApp");

    f.assistant.submit("and then");
    assert_eq!(history_outcomes(&f.provider), ["confirmed"]);
}

#[test]
fn a_system_tool_asks_however_it_arrives() {
    let f = fixture(vec![suggestion(ReplyKind::OpenApp, "powershell")]);

    // Typed.
    assert_eq!(
        f.assistant.submit("open powershell"),
        ActionResult::NeedsConfirmation
    );
    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Confirming);
    let typed = questions(&f.events).pop().unwrap();
    assert_eq!(typed.question, TOOL_QUESTION);
    assert_eq!(typed.detail, tool_detail());
    assert!(matches!(
        f.assistant.confirm(typed.id),
        ActionResult::Ok { .. }
    ));
    assert_eq!(os_calls(&f), [TOOL_CALL]);

    // Spoken.
    f.assistant.start_listening().unwrap();
    assert_eq!(
        f.assistant.submit_voice("open powershell"),
        ActionResult::NeedsConfirmation
    );
    assert_eq!(os_calls(&f).len(), 1);
    assert_eq!(
        f.tts.spoken().last(),
        Some(&voice::speakable(
            "Open Windows PowerShell? Check the window."
        ))
    );
    let spoken = questions(&f.events).pop().unwrap();
    assert!(spoken.id > typed.id);
    assert!(matches!(
        f.assistant.confirm(spoken.id),
        ActionResult::Ok { .. }
    ));
    assert_eq!(os_calls(&f), [TOOL_CALL; 2]);

    // Suggested by the model.
    let suggested = ask(&f);
    assert_eq!(os_calls(&f).len(), 2);
    assert_eq!(suggested.detail, tool_detail());
    assert!(matches!(
        f.assistant.confirm(suggested.id),
        ActionResult::Ok { .. }
    ));
    assert_eq!(os_calls(&f), [TOOL_CALL; 3]);

    assert_eq!(f.provider.requests().len(), 1, "only the vague one is sent");
    let lines = audit_lines(&f.audit_path);
    let sources: Vec<&str> = lines
        .iter()
        .map(|l| l["source"].as_str().unwrap())
        .collect();
    assert_eq!(sources, ["rules", "rules", "cloud"]);
    assert_eq!(decisions(&f), ["confirmed"; 3]);
}

#[test]
fn a_typed_tool_question_is_dropped_like_any_other() {
    let f = fixture(Vec::new());
    assert_eq!(
        f.assistant.submit("open powershell"),
        ActionResult::NeedsConfirmation
    );
    let question = questions(&f.events).pop().unwrap();

    let declined = f.assistant.decline(question.id);

    assert_eq!(
        declined,
        ActionResult::Ok {
            message: DECLINED.into()
        }
    );
    assert!(os_calls(&f).is_empty());
    assert_eq!(
        f.assistant.submit("open powershell"),
        ActionResult::NeedsConfirmation
    );
    let second = questions(&f.events).pop().unwrap();
    f.assistant.drop_pending();
    assert_eq!(f.assistant.confirm(second.id), failed(NO_LONGER_OPEN));
    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f), ["declined", "dropped"]);
    assert!(audit_lines(&f.audit_path)
        .iter()
        .all(|line| line["source"] == "rules"));
}

#[test]
fn turning_cloud_off_leaves_a_typed_question_open() {
    let f = fixture(Vec::new());
    assert_eq!(
        f.assistant.submit("open powershell"),
        ActionResult::NeedsConfirmation
    );
    let question = questions(&f.events).pop().unwrap();

    f.assistant.set_cloud_enabled(false);

    assert_eq!(f.assistant.state(), AssistantState::Confirming);
    assert!(matches!(
        f.assistant.confirm(question.id),
        ActionResult::Ok { .. }
    ));
    assert_eq!(os_calls(&f), [TOOL_CALL]);
}

#[test]
fn suggestions_open_exactly_what_was_validated() {
    let f = fixture(vec![
        suggestion(ReplyKind::OpenApp, "Notepad"),
        suggestion(ReplyKind::OpenSite, "https://Example.com/a?b=c"),
        suggestion(ReplyKind::OpenApp, "github"),
        suggestion(ReplyKind::OpenApp, "spotify"),
        suggestion(ReplyKind::OpenApp, "Command Prompt"),
        suggestion(ReplyKind::OpenApp, "git bash"),
    ]);

    for _ in 0..4 {
        let result = f.assistant.submit(VAGUE);
        assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    }
    let cmd = ask(&f);
    f.assistant.cancel();
    let bash = ask(&f);

    assert_eq!(
        os_calls(&f),
        [
            format!("launch {}", notepad_exe().display()),
            "open_url https://example.com/a?b=c".to_string(),
            "open_url https://github.com".to_string(),
            "launch_installed SpotifyAB.Spotify".to_string(),
        ]
    );
    assert_eq!(cmd.question, TOOL_QUESTION);
    assert_eq!(cmd.detail, r"Command Prompt: C:\Windows\System32\cmd.exe");
    // No target is known: the listed name is all there is to show.
    assert_eq!(bash.question, TOOL_QUESTION);
    assert_eq!(bash.detail, "Git Bash");
}

#[test]
fn a_late_suggestion_is_not_run() {
    type Interrupt = fn(&Fixture);
    let while_waiting: [(&str, Interrupt, &str); 2] = [
        ("cancel", |f| f.assistant.cancel(), DROPPED),
        (
            "cloud off",
            |f| f.assistant.set_cloud_enabled(false),
            CLOUD_OFF,
        ),
    ];
    for (name, interrupt, reason) in while_waiting {
        let (provider, gate) = FakeProvider::gated(vec![suggestion(ReplyKind::OpenApp, "notepad")]);
        let f = fixture_with(provider);
        let first = spawn_submit(&f, VAGUE);
        gate.wait_started();

        interrupt(&f);
        gate.release();

        assert_eq!(first.join().unwrap(), failed(reason), "{name}");
        assert!(os_calls(&f).is_empty(), "{name}");
        assert_eq!(f.assistant.state(), AssistantState::Idle, "{name}");
        assert_eq!(decisions(&f), ["dropped"], "{name}");
    }

    // Hidden or minimized when the reply came back.
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "notepad")]),
        MockOs::default(),
        KnownFolders::default(),
        |a| a.with_window_visible(Box::new(|| false)),
    );
    f.assistant.set_cloud_enabled(true);
    assert_eq!(f.assistant.submit(VAGUE), failed(HIDDEN));
    assert!(os_calls(&f).is_empty());
    assert_eq!(finished(&f.events), [failed(HIDDEN)]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f), ["dropped"]);

    // Cancelled, or cloud turned off, at the very last check: the window check runs first
    // and calls back here, then ownership and cloud use are checked again.
    type LastCheck = fn(&Assistant);
    let at_the_last_check: [(&str, LastCheck, &str); 2] = [
        ("cancel", |a| a.cancel(), DROPPED),
        ("cloud off", |a| a.set_cloud_enabled(false), CLOUD_OFF),
    ];
    for (name, interrupt, reason) in at_the_last_check {
        let cell: Arc<OnceLock<Weak<Assistant>>> = Arc::default();
        let seen = Arc::clone(&cell);
        let f = fixture_built(
            FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "notepad")]),
            MockOs::default(),
            KnownFolders::default(),
            |a| {
                a.with_window_visible(Box::new(move || {
                    if let Some(assistant) = seen.get().and_then(Weak::upgrade) {
                        interrupt(&assistant);
                    }
                    true
                }))
            },
        );
        cell.set(Arc::downgrade(&f.assistant)).ok().unwrap();
        f.assistant.set_cloud_enabled(true);

        assert_eq!(f.assistant.submit(VAGUE), failed(reason), "{name}");
        assert!(os_calls(&f).is_empty(), "{name}");
        assert_eq!(f.assistant.state(), AssistantState::Idle, "{name}");
        assert_eq!(decisions(&f), ["dropped"], "{name}");
    }
}

#[test]
fn an_ambiguous_name_is_not_sent_to_the_cloud() {
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    let f = fixture_built(
        FakeProvider::new(Vec::new()),
        MockOs::default(),
        KnownFolders::default(),
        |a| {
            a.with_app_lister(Box::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(vec![
                    installed("Studio One", "one", None),
                    installed("Studio Two", "two", None),
                ])
            }))
        },
    );
    f.assistant.set_cloud_enabled(true);

    let result = f.assistant.submit("open studio");

    assert_eq!(
        result,
        failed("Several apps match: Studio One, Studio Two. Say the full name.")
    );
    assert!(f.provider.requests().is_empty());
    assert!(os_calls(&f).is_empty());
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "the list is not read again"
    );
}

#[test]
fn an_ambiguous_suggestion_is_shown_but_its_matches_are_not_audited() {
    let words = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot"];
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "studio")]),
        MockOs::default(),
        KnownFolders::default(),
        move |a| {
            a.with_app_lister(Box::new(move || {
                Ok(words
                    .iter()
                    .map(|w| installed(&format!("Studio {w}"), &format!("id-{w}"), None))
                    .collect())
            }))
        },
    );
    f.assistant.set_cloud_enabled(true);

    let result = f.assistant.submit(VAGUE);

    assert_eq!(
        result,
        failed(
            "Several apps match: Studio Alpha, Studio Bravo, Studio Charlie, Studio Delta, \
             Studio Echo. Say the full name."
        )
    );
    assert!(os_calls(&f).is_empty());
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["decision"], "refused");
    assert_eq!(
        lines[0]["outcome"]["reason"],
        "Several apps matched (6); nothing opened."
    );
    let text = std::fs::read_to_string(&f.audit_path).unwrap();
    for word in words {
        assert!(!text.contains(word), "{word} in {text}");
    }
    assert!(!text.contains("id-"), "{text}");
}

#[test]
fn an_unknown_suggested_app_with_an_unreadable_list_says_so() {
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "banana")]),
        MockOs::default(),
        KnownFolders::default(),
        |a| a.with_app_lister(Box::new(|| Err(io::Error::other("no list today")))),
    );
    f.assistant.set_cloud_enabled(true);

    let result = f.assistant.submit(VAGUE);

    assert_eq!(
        result,
        failed("I couldn't read your installed apps, so I can't open \"banana\".")
    );
    assert!(os_calls(&f).is_empty());
    assert_eq!(decisions(&f), ["refused"]);
}

#[test]
fn installed_names_are_not_sent() {
    let f = fixture(answers(&["ok", "ok"]));

    f.assistant.submit("what is the weather");
    // Not on this PC either: the list is read again, then the model is asked.
    f.assistant.submit("open banana");

    let requests = f.provider.requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request.app_names, ["calculator", "notepad"]);
        assert_eq!(request.site_names, ["github", "google", "youtube"]);
        let body = llm::request_body(request).to_string();
        for app in tools() {
            assert!(!body.contains(&app.name), "{}", app.name);
            assert!(!body.contains(&app.id), "{}", app.id);
        }
    }
}

#[test]
fn yes_twice_or_an_old_id_runs_once() {
    let f = fixture(vec![
        suggestion(ReplyKind::OpenApp, "powershell"),
        suggestion(ReplyKind::OpenApp, "powershell"),
        suggestion(ReplyKind::OpenApp, "powershell"),
    ]);

    let first = ask(&f);
    let second = ask(&f);

    assert!(second.id > first.id);
    assert_eq!(f.assistant.confirm(first.id), failed(NO_LONGER_OPEN));
    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Confirming);

    assert!(matches!(
        f.assistant.confirm(second.id),
        ActionResult::Ok { .. }
    ));
    assert_eq!(f.assistant.confirm(second.id), failed(NO_LONGER_OPEN));
    assert_eq!(os_calls(&f).len(), 1);

    // Two Yes clicks at once still run it once.
    let third = ask(&f);
    assert!(third.id > second.id);
    let clicks: Vec<_> = (0..2)
        .map(|_| {
            let a = Arc::clone(&f.assistant);
            std::thread::spawn(move || a.confirm(third.id))
        })
        .collect();
    let results: Vec<ActionResult> = clicks.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(os_calls(&f).len(), 2);
    assert_eq!(
        results
            .iter()
            .filter(|r| **r == failed(NO_LONGER_OPEN))
            .count(),
        1,
        "{results:?}"
    );
}

#[test]
fn no_runs_nothing() {
    let f = fixture(vec![
        suggestion(ReplyKind::OpenApp, "powershell"),
        answer("ok"),
    ]);
    let question = ask(&f);

    let result = f.assistant.decline(question.id);

    assert_eq!(
        result,
        ActionResult::Ok {
            message: DECLINED.into()
        }
    );
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(finished(&f.events), vec![result]);
    assert_eq!(f.assistant.confirm(question.id), failed(NO_LONGER_OPEN));
    assert_eq!(f.assistant.decline(question.id), failed(NO_LONGER_OPEN));
    assert!(os_calls(&f).is_empty());
    assert_eq!(decisions(&f), ["declined"]);

    f.assistant.submit("and then");
    assert_eq!(history_outcomes(&f.provider), ["declined"]);
}

#[test]
fn safety_refusals_are_never_asked() {
    let (f, _docs) = fixture_with_documents(
        vec![
            suggestion(ReplyKind::OpenSite, "javascript:alert(1)"),
            suggestion(ReplyKind::OpenApp, "banana"),
            suggestion(ReplyKind::OpenFolder, r"Documents\..\x"),
            suggestion(ReplyKind::OpenFile, &notepad_exe().display().to_string()),
            answer("ok"),
        ],
        MockOs::default(),
    );

    let results: Vec<ActionResult> = (0..4).map(|_| f.assistant.submit(VAGUE)).collect();

    assert_eq!(
        results,
        [
            failed("Only http and https addresses are allowed."),
            failed("I don't know an app called \"banana\"."),
            failed("That isn't a safe path inside Documents."),
            failed("For safety I only open documents, pictures, audio and video, not .exe files."),
        ]
    );
    assert!(questions(&f.events).is_empty());
    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(decisions(&f), ["refused"; 4]);

    f.assistant.submit("and then");
    assert_eq!(history_outcomes(&f.provider), ["refused"; 4]);
}

#[test]
fn cancel_new_command_push_to_talk_hide_expiry_and_cloud_off_drop_the_question() {
    type Drop = fn(&Fixture, u32);
    let cases: [(&str, Drop, AssistantState); 6] = [
        ("cancel", |f, _| f.assistant.cancel(), AssistantState::Idle),
        (
            "new command",
            |f, _| {
                assert_eq!(f.assistant.submit("what is the weather"), answered("fine"));
            },
            AssistantState::Idle,
        ),
        (
            "push to talk",
            |f, _| f.assistant.start_listening().unwrap(),
            AssistantState::Listening,
        ),
        (
            "expiry",
            |f, id| {
                f.assistant.expire(id + 1);
                assert_eq!(f.assistant.state(), AssistantState::Confirming);
                f.assistant.expire(id);
                assert_eq!(finished(&f.events), [failed(STOPPED_WAITING)]);
            },
            AssistantState::Idle,
        ),
        (
            "hidden window",
            |f, _| {
                f.assistant.drop_pending();
                assert_eq!(finished(&f.events), [failed(HIDDEN)]);
            },
            AssistantState::Idle,
        ),
        (
            "cloud off",
            |f, _| f.assistant.set_cloud_enabled(false),
            AssistantState::Idle,
        ),
    ];
    for (name, drop, state) in cases {
        let f = fixture(vec![
            suggestion(ReplyKind::OpenApp, "powershell"),
            answer("fine"),
        ]);
        let question = ask(&f);

        drop(&f, question.id);

        assert_eq!(f.assistant.state(), state, "{name}");
        assert_eq!(
            f.assistant.confirm(question.id),
            failed(NO_LONGER_OPEN),
            "{name}"
        );
        assert!(os_calls(&f).is_empty(), "{name}");
        assert_eq!(decisions(&f)[0], "dropped", "{name}");
        assert!(f.tts.stop_count() >= 1, "{name}: the spoken question stops");
    }
}

#[test]
fn an_expired_question_cannot_be_confirmed() {
    assert_eq!(milo_core::CONFIRM_TIMEOUT, Duration::from_secs(60));
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "powershell")]),
        MockOs::default(),
        KnownFolders::default(),
        |a| a.with_confirm_timeout(Duration::ZERO),
    );
    f.assistant.set_cloud_enabled(true);
    let question = ask(&f);

    assert_eq!(f.assistant.confirm(question.id), failed(NO_LONGER_OPEN));

    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f), ["dropped"]);
    assert_eq!(f.assistant.confirm(question.id), failed(NO_LONGER_OPEN));
}

#[test]
fn a_changed_target_is_not_run() {
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&reads);
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "powershell")]),
        MockOs::default(),
        KnownFolders::default(),
        // The second reading finds PowerShell somewhere else.
        |a| {
            a.with_app_lister(Box::new(move || {
                let mut apps = tools();
                if counter.fetch_add(1, Ordering::SeqCst) > 0 {
                    apps[0].target = Some(PathBuf::from(r"C:\Elsewhere\powershell.exe"));
                }
                Ok(apps)
            }))
        },
    );
    f.assistant.set_cloud_enabled(true);
    let question = ask(&f);
    f.assistant.refresh_apps();

    let result = f.assistant.confirm(question.id);

    assert_eq!(result, failed(CHANGED));
    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(finished(&f.events), vec![result]);
    assert_eq!(decisions(&f), ["refused"]);
    assert_eq!(f.assistant.confirm(question.id), failed(NO_LONGER_OPEN));
}

#[test]
fn a_hidden_window_gets_no_question() {
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "powershell")]),
        MockOs::default(),
        KnownFolders::default(),
        |a| a.with_window_visible(Box::new(|| false)),
    );
    f.assistant.set_cloud_enabled(true);

    let result = f.assistant.submit(VAGUE);

    assert_eq!(result, failed(HIDDEN));
    assert!(questions(&f.events).is_empty());
    assert_eq!(finished(&f.events), vec![result]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert!(os_calls(&f).is_empty());
    assert_eq!(decisions(&f), ["dropped"]);
}

#[test]
fn a_window_hidden_while_asking_drops_the_question() {
    let checks = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&checks);
    let f = fixture_built(
        FakeProvider::new(vec![suggestion(ReplyKind::OpenApp, "powershell")]),
        MockOs::default(),
        KnownFolders::default(),
        // Visible for the first check only.
        |a| {
            a.with_window_visible(Box::new(move || {
                counter.fetch_add(1, Ordering::SeqCst) == 0
            }))
        },
    );
    f.assistant.set_cloud_enabled(true);

    let result = f.assistant.submit(VAGUE);

    assert_eq!(result, failed(HIDDEN));
    assert_eq!(checks.load(Ordering::SeqCst), 2);
    let asked = questions(&f.events);
    assert_eq!(asked.len(), 1);
    assert_eq!(finished(&f.events), vec![result]);
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(f.assistant.confirm(asked[0].id), failed(NO_LONGER_OPEN));
    assert!(os_calls(&f).is_empty());
    assert_eq!(decisions(&f), ["dropped"]);
}

#[test]
fn a_failed_action_after_yes_is_reported_failed() {
    let f = fixture_built(
        FakeProvider::new(vec![
            suggestion(ReplyKind::OpenApp, "powershell"),
            answer("ok"),
        ]),
        MockOs {
            fail: true,
            ..MockOs::default()
        },
        KnownFolders::default(),
        |a| a,
    );
    f.assistant.set_cloud_enabled(true);
    let question = ask(&f);

    let result = f.assistant.confirm(question.id);

    let ActionResult::Failed { reason } = &result else {
        panic!("expected Failed, got {result:?}");
    };
    assert!(reason.contains("not found"), "{reason}");
    assert_eq!(os_calls(&f).len(), 1);
    assert_eq!(f.assistant.state(), AssistantState::Error);
    assert_eq!(finished(&f.events), vec![result.clone()]);
    let lines = audit_lines(&f.audit_path);
    assert_eq!(lines[0]["decision"], "confirmed");
    assert_eq!(lines[0]["outcome"]["type"], "Failed");

    f.assistant.submit("and then");
    assert_eq!(history_outcomes(&f.provider), ["failed"]);
}

#[test]
fn a_spoken_suggestion_says_the_name_and_still_waits() {
    let f = fixture(vec![
        suggestion(ReplyKind::OpenApp, "powershell"),
        suggestion(ReplyKind::OpenApp, "command prompt"),
    ]);
    let cases = [
        "Open Windows PowerShell? Check the window.",
        "Open Command Prompt? Check the window.",
    ];
    for spoken in cases {
        f.assistant.start_listening().unwrap();
        f.events.lock().unwrap().clear();

        let result = f.assistant.submit_voice(VAGUE);

        assert_eq!(result, ActionResult::NeedsConfirmation);
        assert_eq!(f.tts.spoken().last(), Some(&voice::speakable(spoken)));
        assert_eq!(f.assistant.state(), AssistantState::Confirming);
        assert!(!f
            .events
            .lock()
            .unwrap()
            .contains(&AssistantEvent::StateChanged {
                state: AssistantState::Speaking
            }));
        assert!(finished(&f.events).is_empty());
    }
    assert_eq!(f.tts.spoken().len(), 2);
    let question = questions(&f.events).pop().unwrap();
    assert!(matches!(
        f.assistant.confirm(question.id),
        ActionResult::Ok { .. }
    ));
    assert_eq!(os_calls(&f), ["launch_installed cmd-id"]);
}

#[test]
fn a_late_transcript_leaves_the_question_alone() {
    let f = fixture(vec![suggestion(ReplyKind::OpenApp, "powershell")]);
    let question = ask(&f);

    // Speech cannot answer the question, and a transcript can only come from a listen.
    assert_eq!(f.assistant.submit_voice("yes"), failed(NOT_LISTENING));

    assert_eq!(f.assistant.state(), AssistantState::Confirming);
    assert!(matches!(
        f.assistant.confirm(question.id),
        ActionResult::Ok { .. }
    ));
}

#[test]
fn known_folder_files_open_at_once() {
    let (f, docs) = fixture_with_documents(
        vec![suggestion(ReplyKind::OpenFile, r"Documents\report.pdf")],
        MockOs::default(),
    );
    let file = docs.path().join("report.pdf");
    std::fs::write(&file, b"%PDF").unwrap();

    let result = f.assistant.submit(VAGUE);

    assert!(matches!(result, ActionResult::Ok { .. }), "{result:?}");
    assert!(questions(&f.events).is_empty());
    assert_eq!(os_calls(&f), [format!("open_path {}", canonical(&file))]);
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
            reply: reply(ReplyKind::Answer, "a").history_text(),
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
    // Turning cloud use off while waiting is covered by
    // `a_reply_after_cloud_off_is_dropped`: that reply is not even shown.
    let (provider, gate) = FakeProvider::gated(answers(&["one", "two"]));
    let f = fixture_with(provider);
    let first = spawn_submit(&f, "first");
    gate.wait_started();

    f.assistant.clear_chat();
    gate.release();

    assert_eq!(first.join().unwrap(), answered("one"));
    gate.release();
    f.assistant.submit("second");
    assert!(last_history(&f.provider).is_empty());
}

#[test]
fn a_reply_after_cloud_off_is_dropped() {
    let replies = [
        answer("LATE-ANSWER"),
        suggestion(ReplyKind::OpenApp, "notepad"),
        Err(LlmError::Timeout),
    ];
    for late in replies {
        for back_on in [false, true] {
            let name = format!("{late:?} back_on={back_on}");
            let (provider, gate) = FakeProvider::gated(vec![late.clone(), answer("next")]);
            let f = fixture_with(provider);
            f.assistant.start_listening().unwrap();
            let first = {
                let a = Arc::clone(&f.assistant);
                std::thread::spawn(move || a.submit_voice(VAGUE))
            };
            gate.wait_started();

            f.assistant.set_cloud_enabled(false);
            if back_on {
                f.assistant.set_cloud_enabled(true);
            }
            gate.release();

            assert_eq!(first.join().unwrap(), failed(CLOUD_OFF), "{name}");
            assert!(questions(&f.events).is_empty(), "{name}");
            assert_eq!(finished(&f.events), [failed(CLOUD_OFF)], "{name}");
            assert_eq!(f.assistant.state(), AssistantState::Idle, "{name}");
            assert!(f.tts.spoken().is_empty(), "{name}");
            assert!(os_calls(&f).is_empty(), "{name}");
            let lines = audit_lines(&f.audit_path);
            assert_eq!(lines.len(), 1, "{name}");
            assert_eq!(lines[0]["decision"], "dropped", "{name}");
            assert_eq!(lines[0]["outcome"]["reason"], CLOUD_OFF, "{name}");
            let text = std::fs::read_to_string(&f.audit_path).unwrap();
            assert!(!text.contains("LATE-ANSWER"), "{name}");

            f.assistant.set_cloud_enabled(true);
            gate.release();
            assert_eq!(f.assistant.submit("next"), answered("next"), "{name}");
            assert!(last_history(&f.provider).is_empty(), "{name}");
        }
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

#[test]
fn a_command_cancelled_before_it_is_sent_sends_nothing() {
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (go, go_rx) = std::sync::mpsc::channel::<()>();
    let entered_tx = Mutex::new(entered_tx);
    let go_rx = Mutex::new(go_rx);
    let reads = AtomicUsize::new(0);
    let f = fixture_built(
        FakeProvider::new(answers(&["never sent"])),
        MockOs::default(),
        KnownFolders::default(),
        move |a| {
            a.with_app_lister(Box::new(move || {
                // The fixture's own first reading goes through; the command's reading blocks
                // until the test has cancelled.
                if reads.fetch_add(1, Ordering::SeqCst) > 0 {
                    entered_tx.lock().unwrap().send(()).unwrap();
                    go_rx.lock().unwrap().recv().unwrap();
                }
                Ok(tools())
            }))
        },
    );
    f.assistant.set_cloud_enabled(true);
    let running = spawn_submit(&f, "open banana");

    entered.recv().unwrap();
    f.assistant.cancel();
    go.send(()).unwrap();
    let result = running.join().unwrap();

    assert_eq!(result, failed("Cancelled, so nothing was sent to Groq."));
    assert_eq!(
        f.provider.requests().len(),
        0,
        "the provider is never asked"
    );
    assert!(os_calls(&f).is_empty());
    assert_eq!(f.assistant.state(), AssistantState::Idle);
    assert_eq!(decisions(&f), ["dropped"]);
    assert!(finished(&f.events).is_empty());
}
