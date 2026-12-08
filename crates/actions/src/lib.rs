//! Executes validated [`Action`]s through an [`OsAdapter`] and reports the honest result.

mod adapter;
mod windows;

use std::io;

use contracts::{Action, ActionResult};

pub use adapter::OsAdapter;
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
        // Placeholder until the adapter can open it.
        Action::OpenThisPc => (
            Err(io::Error::other("not supported yet")),
            "This PC".to_string(),
            String::new(),
        ),
        // Placeholder until the adapter can start it.
        Action::LaunchInstalled { name, .. } => (
            Err(io::Error::other("not supported yet")),
            name.clone(),
            String::new(),
        ),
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
