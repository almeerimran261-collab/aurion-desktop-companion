use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use actions::{execute, OsAdapter};
use contracts::{Action, ActionResult};

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Launch(PathBuf),
    OpenPath(PathBuf),
    OpenUrl(String),
}

#[derive(Default)]
struct MockOs {
    calls: Mutex<Vec<Call>>,
    fail_with: Option<io::ErrorKind>,
}

impl MockOs {
    fn failing(kind: io::ErrorKind) -> Self {
        Self {
            fail_with: Some(kind),
            ..Self::default()
        }
    }

    fn record(&self, call: Call) -> io::Result<()> {
        self.calls.lock().unwrap().push(call);
        match self.fail_with {
            Some(kind) => Err(io::Error::from(kind)),
            None => Ok(()),
        }
    }
}

impl OsAdapter for MockOs {
    fn launch(&self, exe: &Path) -> io::Result<()> {
        self.record(Call::Launch(exe.to_path_buf()))
    }
    fn open_path(&self, path: &Path) -> io::Result<()> {
        self.record(Call::OpenPath(path.to_path_buf()))
    }
    fn open_url(&self, url: &str) -> io::Result<()> {
        self.record(Call::OpenUrl(url.to_string()))
    }
}

#[test]
fn execute_launch_calls_adapter_and_reports_ok() {
    let os = MockOs::default();
    let exe = PathBuf::from("C:\\Windows\\System32\\notepad.exe");

    let result = execute(&Action::LaunchApp { exe: exe.clone() }, &os);

    assert_eq!(*os.calls.lock().unwrap(), vec![Call::Launch(exe)]);
    match result {
        ActionResult::Ok { message } => assert!(message.contains("notepad.exe")),
        other => panic!("expected Ok, got {other:?}"),
    }
}

#[test]
fn execute_open_url_calls_adapter() {
    let os = MockOs::default();

    let result = execute(
        &Action::OpenUrl {
            url: "https://github.com".into(),
        },
        &os,
    );

    assert_eq!(
        *os.calls.lock().unwrap(),
        vec![Call::OpenUrl("https://github.com".into())]
    );
    assert!(matches!(result, ActionResult::Ok { .. }));
}

#[test]
fn execute_open_path_calls_adapter() {
    let os = MockOs::default();
    let path = PathBuf::from("D:\\work");

    let result = execute(&Action::OpenPath { path: path.clone() }, &os);

    assert_eq!(*os.calls.lock().unwrap(), vec![Call::OpenPath(path)]);
    assert!(matches!(result, ActionResult::Ok { .. }));
}

#[test]
fn adapter_error_becomes_failed_result_with_reason() {
    let os = MockOs::failing(io::ErrorKind::NotFound);

    let result = execute(
        &Action::LaunchApp {
            exe: PathBuf::from("C:\\missing\\app.exe"),
        },
        &os,
    );

    match result {
        ActionResult::Failed { reason } => {
            assert!(reason.to_lowercase().contains("not found"), "{reason}");
            assert!(reason.contains("app.exe"), "{reason}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn permission_denied_is_reported_as_such() {
    let os = MockOs::failing(io::ErrorKind::PermissionDenied);

    let result = execute(
        &Action::OpenUrl {
            url: "https://example.org".into(),
        },
        &os,
    );

    match result {
        ActionResult::Failed { reason } => {
            assert!(
                reason.to_lowercase().contains("permission denied"),
                "{reason}"
            )
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn an_installed_app_is_not_supported_yet_and_nothing_runs() {
    let os = MockOs::default();

    let result = execute(
        &Action::LaunchInstalled {
            id: "Spotify.Id".into(),
            name: "Spotify".into(),
            target: Some(PathBuf::from(r"C:\Apps\spotify.exe")),
        },
        &os,
    );

    assert!(os.calls.lock().unwrap().is_empty());
    assert_eq!(
        result,
        ActionResult::Failed {
            reason: "Couldn't open Spotify: not supported yet".into()
        }
    );
}
