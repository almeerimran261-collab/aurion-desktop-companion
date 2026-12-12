use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use actions::{execute, OsAdapter};
use contracts::{Action, ActionResult, VisualizerView};

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Launch(PathBuf),
    OpenPath(PathBuf),
    OpenUrl(String),
    LaunchInstalled(String),
    OpenThisPc,
    ShowVisualizer(VisualizerView),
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
    fn launch_installed(&self, id: &str) -> io::Result<()> {
        self.record(Call::LaunchInstalled(id.to_string()))
    }
    fn open_this_pc(&self) -> io::Result<()> {
        self.record(Call::OpenThisPc)
    }
    fn show_visualizer(&self, view: VisualizerView) -> io::Result<()> {
        self.record(Call::ShowVisualizer(view))
    }
}

/// Implements only the required methods, so `show_visualizer` is the trait's default.
struct OldOs;

impl OsAdapter for OldOs {
    fn launch(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn open_path(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn open_url(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn launch_installed(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn open_this_pc(&self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn each_visualizer_view_is_shown_once_through_the_adapter() {
    for (view, message) in [
        (VisualizerView::Bubble, "Showing bubble sort"),
        (VisualizerView::Selection, "Showing selection sort"),
        (VisualizerView::Insertion, "Showing insertion sort"),
        (VisualizerView::LinkedList, "Showing the linked list"),
    ] {
        let os = MockOs::default();

        let result = execute(&Action::ShowVisualizer { view }, &os);

        assert_eq!(
            result,
            ActionResult::Ok {
                message: message.into()
            }
        );
        assert_eq!(*os.calls.lock().unwrap(), vec![Call::ShowVisualizer(view)]);
    }
}

#[test]
fn a_visualizer_that_fails_to_open_is_reported_honestly() {
    let os = MockOs::failing(io::ErrorKind::PermissionDenied);

    let result = execute(
        &Action::ShowVisualizer {
            view: VisualizerView::Insertion,
        },
        &os,
    );

    assert_eq!(
        result,
        ActionResult::Failed {
            reason: "Couldn't show insertion sort: permission denied".into()
        }
    );
    assert_eq!(
        *os.calls.lock().unwrap(),
        vec![Call::ShowVisualizer(VisualizerView::Insertion)]
    );
}

#[test]
fn an_adapter_without_a_visualizer_fails_instead_of_claiming_success() {
    let result = execute(
        &Action::ShowVisualizer {
            view: VisualizerView::Bubble,
        },
        &OldOs,
    );

    match result {
        ActionResult::Failed { reason } => {
            assert!(reason.starts_with("Couldn't show bubble sort:"), "{reason}")
        }
        other => panic!("expected Failed, got {other:?}"),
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
fn an_installed_app_is_launched_by_its_id_and_named_in_the_reply() {
    let os = MockOs::default();

    let result = execute(
        &Action::LaunchInstalled {
            id: "A!App".into(),
            name: "Notes".into(),
            target: None,
            has_arguments: false,
        },
        &os,
    );

    assert_eq!(
        result,
        ActionResult::Ok {
            message: "Launched Notes".into()
        }
    );
    assert_eq!(
        *os.calls.lock().unwrap(),
        vec![Call::LaunchInstalled("A!App".into())]
    );
}

#[test]
fn an_installed_app_that_fails_is_reported_by_name() {
    let os = MockOs::failing(io::ErrorKind::NotFound);

    let result = execute(
        &Action::LaunchInstalled {
            id: "Spotify.Id".into(),
            name: "Spotify".into(),
            target: Some(PathBuf::from(r"C:\Apps\spotify.exe")),
            has_arguments: false,
        },
        &os,
    );

    assert_eq!(
        result,
        ActionResult::Failed {
            reason: "Couldn't open Spotify: not found".into()
        }
    );
    assert_eq!(
        *os.calls.lock().unwrap(),
        vec![Call::LaunchInstalled("Spotify.Id".into())]
    );
}

#[test]
fn this_pc_is_opened_through_the_adapter() {
    let os = MockOs::default();

    let result = execute(&Action::OpenThisPc, &os);

    assert_eq!(
        result,
        ActionResult::Ok {
            message: "Opened This PC".into()
        }
    );
    assert_eq!(*os.calls.lock().unwrap(), vec![Call::OpenThisPc]);
}

#[test]
fn this_pc_failing_is_reported_honestly() {
    let os = MockOs::failing(io::ErrorKind::PermissionDenied);

    let result = execute(&Action::OpenThisPc, &os);

    match result {
        ActionResult::Failed { reason } => {
            assert!(reason.starts_with("Couldn't open This PC:"), "{reason}");
            assert!(reason.contains("permission denied"), "{reason}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(*os.calls.lock().unwrap(), vec![Call::OpenThisPc]);
}
