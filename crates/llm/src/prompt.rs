//! What is sent to the model: fixed instructions, recent history, the
//! sentence, and the names (never the paths or addresses) of apps and sites.

use serde_json::{json, Value};

use crate::ReplyKind;

pub const MODEL: &str = "openai/gpt-oss-120b";
/// A longer sentence is cut to this many characters before it is sent.
pub const MAX_SENTENCE_CHARS: usize = 1000;
/// Only this many of the newest exchanges are sent.
pub const MAX_HISTORY: usize = 6;

/// One earlier turn with the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub user: String,
    /// The model's reply as `LlmReply::history_text` writes it: `{kind, value}` JSON with the
    /// value cut to `MAX_HISTORY_VALUE_CHARS` characters.
    pub reply: String,
    /// One word for what happened with the reply.
    pub outcome: &'static str,
}

/// Everything that may be sent for one sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmRequest {
    pub sentence: String,
    /// Oldest first.
    pub history: Vec<Exchange>,
    pub app_names: Vec<String>,
    pub site_names: Vec<String>,
}

/// The JSON body of the chat completion request: strict structured output,
/// no streaming and no tools.
pub fn request_body(request: &LlmRequest) -> Value {
    let mut messages = vec![message("system", &system_prompt(request))];
    let skip = request.history.len().saturating_sub(MAX_HISTORY);
    for exchange in &request.history[skip..] {
        messages.push(message("user", cap(&exchange.user)));
        messages.push(message(
            "assistant",
            &format!("{}\n[outcome: {}]", exchange.reply, exchange.outcome),
        ));
    }
    messages.push(message("user", cap(&request.sentence)));

    let kinds = ReplyKind::ALL.map(ReplyKind::name);
    json!({
        "model": MODEL,
        "messages": messages,
        "max_completion_tokens": 2048,
        "reasoning_effort": "low",
        "include_reasoning": false,
        "response_format": {
            "type": "json_schema",
            "json_schema": {
                "name": "milo_reply",
                "strict": true,
                "schema": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": kinds },
                        "value": { "type": "string" }
                    },
                    "required": ["kind", "value"],
                    "additionalProperties": false
                }
            }
        }
    })
}

fn message(role: &str, content: &str) -> Value {
    json!({ "role": role, "content": content })
}

/// The first `MAX_SENTENCE_CHARS` characters of `text`.
fn cap(text: &str) -> &str {
    match text.char_indices().nth(MAX_SENTENCE_CHARS) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

fn system_prompt(request: &LlmRequest) -> String {
    format!(
        r"You are the language model behind Milo, a Windows desktop assistant.
Reply with `kind` and `value`.
- `answer`: `value` is your reply in plain text.
- `open_app`: `value` is one of the app names listed below, or any app on this PC, named as the user said it.
- `open_site`: `value` is one of the site names listed below, or an http(s) address.
- `open_folder` and `open_file`: `value` is a folder or file path. It may be written as Desktop|Documents|Downloads|Pictures|Music|Videos, optionally followed by `\` and a relative path, or as a full path.
Use an `open_*` kind only when the user asks to open something.
Never claim to have done anything: Milo checks your suggestion and then opens it itself; it may ask the user first for system tools and installers.
When unsure, use `answer` and ask.
A line such as [outcome: shown] after an earlier reply is a note from Milo about what happened; do not write it yourself.

App names: {}
Site names: {}",
        list(&request.app_names),
        list(&request.site_names)
    )
}

fn list(names: &[String]) -> String {
    if names.is_empty() {
        "(none)".to_string()
    } else {
        names.join(", ")
    }
}
