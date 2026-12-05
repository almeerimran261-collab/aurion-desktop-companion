//! Shared types between the AURION Rust backend and the TypeScript UI.
//!
//! Every type derives `ts_rs::TS`; running `cargo test -p contracts` regenerates
//! the TypeScript definitions into `ui/src/generated/`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What the assistant is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum AssistantState {
    Idle,
    Listening,
    Processing,
    Speaking,
    Error,
}

/// A parsed user request. Produced by the router, not yet trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum Intent {
    OpenApp { name: String },
    OpenFolder { path: String },
    OpenFile { path: String },
    OpenSite { target: String },
    Cancel,
    Unknown { raw: String },
}

/// A validated operation that is safe to execute. Produced only by the safety layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum Action {
    LaunchApp {
        #[ts(type = "string")]
        exe: PathBuf,
    },
    OpenPath {
        #[ts(type = "string")]
        path: PathBuf,
    },
    OpenUrl {
        url: String,
    },
}

/// The honest outcome of an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum ActionResult {
    Ok { message: String },
    Failed { reason: String },
}

/// Events the backend sends to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum AssistantEvent {
    StateChanged { state: AssistantState },
    CommandReceived { text: String },
    Finished { result: ActionResult },
}

/// Shortcut used when the user has not chosen one (not Ctrl+Alt+Space, which the Claude
/// desktop app uses).
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+A";

/// Push-to-talk shortcut used when the user has not chosen one.
pub const DEFAULT_PUSH_TO_TALK: &str = "Ctrl+Alt+V";

/// An app the user allows AURION to open: a name and the full path of its `.exe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
}

/// A website alias the user allows AURION to open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SiteEntry {
    pub name: String,
    pub url: String,
}

/// Everything the user can configure. Stored as `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct UserSettings {
    pub shortcut: String,
    pub apps: Vec<AppEntry>,
    pub sites: Vec<SiteEntry>,
    pub push_to_talk: String,
    pub speak_replies: bool,
    pub start_with_windows: bool,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            shortcut: DEFAULT_SHORTCUT.to_string(),
            apps: Vec::new(),
            sites: Vec::new(),
            push_to_talk: DEFAULT_PUSH_TO_TALK.to_string(),
            speak_replies: true,
            start_with_windows: false,
        }
    }
}

/// The settings currently in force, plus a warning to show the user (for example when a
/// damaged settings file was set aside).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingsSnapshot {
    pub settings: UserSettings,
    pub warning: Option<String>,
}
