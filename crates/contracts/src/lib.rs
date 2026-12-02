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
