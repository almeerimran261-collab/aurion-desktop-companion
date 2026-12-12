//! Executes validated [`Action`]s through an [`OsAdapter`] and reports the honest result.

mod adapter;
mod installed;
mod windows;

use std::io;

use contracts::{Action, ActionResult, VisualizerView};

pub use adapter::OsAdapter;
pub use installed::installed_apps;
pub use windows::WindowsAdapter;

/// Run `action`. Any OS error becomes `ActionResult::Failed`; success is only reported
/// when the adapter reported success.
pub fn execute(action: &Action, os: &dyn OsAdapter) -> ActionResult {
    let (outcome, target, success_message) = match action {
        Action::LaunchApp { exe } => (
            os.launch(exe),
            exe.display().to_string(),
            format!("Launched {}", file_name(exe)),
        ),
        Action::OpenPath { path } => (
            os.open_path(path),
            path.display().to_string(),
            format!("Opened {}", path.display()),
        ),
        Action::OpenUrl { url } => (os.open_url(url), url.clone(), format!("Opened {url}")),
        Action::OpenThisPc => (
            os.open_this_pc(),
            "This PC".to_string(),
            "Opened This PC".to_string(),
        ),
        Action::LaunchInstalled { id, name, .. } => (
            os.launch_installed(id),
            name.clone(),
            format!("Launched {name}"),
        ),
        Action::ShowVisualizer { view } => {
            let name = view_name(*view);
            return match os.show_visualizer(*view) {
                Ok(()) => ActionResult::Ok {
                    message: format!("Showing {name}"),
                },
                Err(err) => ActionResult::Failed {
                    reason: format!("Couldn't show {name}: {}", describe(&err)),
                },
            };
        }
    };

    match outcome {
        Ok(()) => ActionResult::Ok {
            message: success_message,
        },
        Err(err) => ActionResult::Failed {
            reason: format!("Couldn't open {target}: {}", describe(&err)),
        },
    }
}

/// How a view is named in replies, written and spoken.
fn view_name(view: VisualizerView) -> &'static str {
    match view {
        VisualizerView::Bubble => "bubble sort",
        VisualizerView::Selection => "selection sort",
        VisualizerView::Insertion => "insertion sort",
        VisualizerView::LinkedList => "the linked list",
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn describe(err: &io::Error) -> String {
    match err.kind() {
        io::ErrorKind::NotFound => "not found".to_string(),
        io::ErrorKind::PermissionDenied => "permission denied".to_string(),
        _ => err.to_string(),
    }
}
