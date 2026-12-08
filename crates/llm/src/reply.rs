//! Strict parsing of the model's reply.

use serde::Deserialize;

use crate::LlmError;

/// Answers longer than this many characters are cut.
pub const MAX_ANSWER_CHARS: usize = 2000;
/// Action values longer than this many characters are refused.
pub const MAX_VALUE_CHARS: usize = 2000;
/// A reply's value is cut to this many characters when it is kept in the history.
pub const MAX_HISTORY_VALUE_CHARS: usize = 1000;

/// What the model wants AURION to do with `value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyKind {
    Answer,
    OpenApp,
    OpenSite,
    OpenFolder,
    OpenFile,
}

impl ReplyKind {
    pub(crate) const ALL: [Self; 5] = [
        Self::Answer,
        Self::OpenApp,
        Self::OpenSite,
        Self::OpenFolder,
        Self::OpenFile,
    ];

    /// The name used for this kind in the JSON reply.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Answer => "answer",
            Self::OpenApp => "open_app",
            Self::OpenSite => "open_site",
            Self::OpenFolder => "open_folder",
            Self::OpenFile => "open_file",
        }
    }
}

/// A reply that matched the expected shape. `value` is still untrusted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmReply {
    pub kind: ReplyKind,
    pub value: String,
}

impl LlmReply {
    /// The reply as it is kept in the history: `kind` and `value` written again as JSON, with
    /// `value` cut to `MAX_HISTORY_VALUE_CHARS` characters, so the history stays small.
    pub fn history_text(&self) -> String {
        let value = match self.value.char_indices().nth(MAX_HISTORY_VALUE_CHARS) {
            Some((end, _)) => &self.value[..end],
            None => &self.value,
        };
        serde_json::json!({ "kind": self.kind.name(), "value": value }).to_string()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    kind: String,
    value: String,
}

/// Parses the model's message content. Anything that is not exactly a JSON
/// object with a known `kind` and a non-blank `value` is `BadReply`.
pub fn parse_reply(content: &str) -> Result<LlmReply, LlmError> {
    // serde would also accept a two-element array for a struct.
    if !content.trim_start().starts_with('{') {
        return Err(LlmError::BadReply);
    }
    let wire: Wire = serde_json::from_str(content).map_err(|_| LlmError::BadReply)?;
    let kind = ReplyKind::ALL
        .into_iter()
        .find(|kind| kind.name() == wire.kind)
        .ok_or(LlmError::BadReply)?;
    let mut value = wire.value;
    if kind == ReplyKind::Answer {
        if let Some((end, _)) = value.char_indices().nth(MAX_ANSWER_CHARS) {
            value.truncate(end);
        }
    } else if value.chars().count() > MAX_VALUE_CHARS {
        return Err(LlmError::BadReply);
    }
    // Checked after the cut, so a shown answer is never blank.
    if value.trim().is_empty() {
        return Err(LlmError::BadReply);
    }
    Ok(LlmReply { kind, value })
}
