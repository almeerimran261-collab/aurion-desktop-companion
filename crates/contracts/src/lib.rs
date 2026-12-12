//! Shared types between the Milo Rust backend and the TypeScript UI.
//!
//! Every type the UI sees derives `ts_rs::TS`; running `cargo test -p contracts` regenerates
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
    /// Waiting for the user to approve or refuse a proposed action.
    Confirming,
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
    OpenThisPc,
    ShowVisualizer { view: VisualizerView },
    Cancel,
    Unknown { raw: String },
}

/// What the visualizer window shows. A closed set, never free text. `Intent::ShowVisualizer`
/// is only produced by the built-in rules, never by the cloud model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VisualizerView {
    #[default]
    Bubble,
    Selection,
    Insertion,
    LinkedList,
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
    OpenThisPc,
    /// An entry of the installed-app list, copied from it.
    LaunchInstalled {
        id: String,
        name: String,
        #[ts(type = "string | null")]
        target: Option<PathBuf>,
        /// Whether the entry passes its own arguments to `target`.
        has_arguments: bool,
    },
    /// Open (or bring to the front) Milo's own visualizer window on `view`.
    ShowVisualizer {
        view: VisualizerView,
    },
}

/// An app Windows lists as installed. Stays on this PC: the UI never receives the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    /// The name people see.
    pub name: String,
    /// What Windows knows the entry by.
    pub id: String,
    /// The file the entry starts, when it is known.
    pub target: Option<PathBuf>,
    /// Whether the entry passes its own arguments to `target`. Only the fact is kept,
    /// never the arguments themselves.
    pub has_arguments: bool,
}

/// A question the user must answer before a proposed action runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Confirmation {
    /// Identifies the pending request, so a late answer cannot approve a newer one.
    pub id: u32,
    pub question: String,
    pub detail: String,
}

/// The honest outcome of an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum ActionResult {
    Ok {
        message: String,
    },
    Failed {
        reason: String,
    },
    /// A spoken or written answer; nothing was opened.
    Answer {
        text: String,
    },
    /// Nothing has run yet: the user has to confirm first.
    NeedsConfirmation,
}

/// Events the backend sends to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum AssistantEvent {
    StateChanged { state: AssistantState },
    CommandReceived { text: String },
    Finished { result: ActionResult },
    ConfirmRequested { confirmation: Confirmation },
}

/// Shortcut used when the user has not chosen one (not Ctrl+Alt+Space, which the Claude
/// desktop app uses).
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+A";

/// Push-to-talk shortcut used when the user has not chosen one.
pub const DEFAULT_PUSH_TO_TALK: &str = "Ctrl+Alt+V";

/// An app the user allows Milo to open: a name and the full path of its `.exe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
}

/// A website alias the user allows Milo to open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SiteEntry {
    pub name: String,
    pub url: String,
}

/// Which Kokoro speaker Milo's natural voice uses. A closed set, never free text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum NaturalVoice {
    #[default]
    Heart,
    Adam,
    Emma,
}

impl NaturalVoice {
    /// The speaker number inside the Kokoro voices file.
    pub fn speaker_id(self) -> i32 {
        match self {
            Self::Heart => 3,
            Self::Adam => 11,
            Self::Emma => 21,
        }
    }

    /// The name shown in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Self::Heart => "Heart (US, woman)",
            Self::Adam => "Adam (US, man)",
            Self::Emma => "Emma (UK, woman)",
        }
    }
}

/// Which engine reads replies aloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum VoiceEngine {
    /// The offline Kokoro voice.
    Natural,
    /// The Windows system voice.
    System,
}

/// What Settings shows about the voice: the engine in use and, in plain words, why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VoiceStatus {
    pub engine: VoiceEngine,
    pub detail: String,
}

/// An unknown or malformed voice falls back to Heart instead of making the whole settings
/// file unreadable (it would be set aside as damaged and the user's apps lost).
fn lenient_voice<'de, D: serde::Deserializer<'de>>(d: D) -> Result<NaturalVoice, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Lenient {
        Known(NaturalVoice),
        Unknown(serde::de::IgnoredAny),
    }
    Ok(match Lenient::deserialize(d)? {
        Lenient::Known(voice) => voice,
        Lenient::Unknown(_) => NaturalVoice::default(),
    })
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
    /// Whether commands may be sent to a cloud language model. Off unless the user turns it on.
    pub cloud_enabled: bool,
    /// The natural voice used for spoken replies.
    #[serde(deserialize_with = "lenient_voice")]
    pub voice: NaturalVoice,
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
            cloud_enabled: false,
            voice: NaturalVoice::default(),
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
