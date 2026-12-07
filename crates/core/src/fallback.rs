//! When a sentence is handed to the cloud model, and what is accepted back.
//!
//! Nothing here runs anything. A model's reply is untrusted: the most it can become is an
//! [`Intent`], which still has to pass `safety::validate` like typed input.

use contracts::Intent;
use llm::{LlmReply, ReplyKind};
use safety::{SafetyConfig, SafetyError};

use crate::known_folders::KnownFolders;
use crate::pipeline::NOT_UNDERSTOOD_MESSAGE;

const REFUSED_SUGGESTION: &str = "Groq suggested something I won't show.";

/// `None`: handle the intent as usual. `Some(reason)`: ask the model; `reason` is the
/// message the user would get without it.
///
/// Only text the rules could not make sense of is asked about. A refusal of a real path or
/// address is final.
pub fn needs_model(intent: &Intent, cfg: &SafetyConfig) -> Option<String> {
    let refusal = || safety::validate(intent, cfg).err();
    let reason = match intent {
        Intent::Unknown { raw } => {
            return (!raw.is_empty()).then(|| NOT_UNDERSTOOD_MESSAGE.to_string());
        }
        // Fails only for a name that is neither an app nor a site.
        Intent::OpenApp { .. } => refusal(),
        // A site alias validates, so a refused target is never one.
        Intent::OpenSite { target } => refusal().filter(|err| {
            matches!(err, SafetyError::UnknownSite(_))
                || target.trim().contains(char::is_whitespace)
        }),
        // With no separator or colon it cannot be a full path, so it is always refused.
        Intent::OpenFolder { path } | Intent::OpenFile { path }
            if !path.contains(['\\', '/', ':']) =>
        {
            refusal()
        }
        Intent::OpenFolder { .. } | Intent::OpenFile { .. } | Intent::Cancel => None,
    };
    reason.map(|err| err.to_string())
}

/// A model's `open_*` reply as an [`Intent`]. `Err` is the refusal message.
///
/// The value is checked before anything else touches it: a hidden or direction-changing
/// character could make the confirmation question show something other than what would open.
pub fn suggested_intent(reply: &LlmReply, folders: &KnownFolders) -> Result<Intent, String> {
    let refused = || REFUSED_SUGGESTION.to_string();
    if reply.value.chars().any(is_hidden) {
        return Err(refused());
    }
    let value = reply.value.trim();
    Ok(match reply.kind {
        // Normalised as the router does for typed app names.
        ReplyKind::OpenApp => Intent::OpenApp {
            name: value
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
        },
        ReplyKind::OpenSite => Intent::OpenSite {
            target: value.to_string(),
        },
        ReplyKind::OpenFolder => Intent::OpenFolder {
            path: folders.expand(value)?,
        },
        ReplyKind::OpenFile => Intent::OpenFile {
            path: folders.expand(value)?,
        },
        // An answer is only ever shown; the caller does not pass it here.
        ReplyKind::Answer => return Err(refused()),
    })
}

/// Control characters, zero-width characters and bidirectional formatting.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
        )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use llm::testing::reply;

    use super::*;

    const REFUSED: &str = "Groq suggested something I won't show.";

    fn asked(sentence: &str) -> Option<String> {
        needs_model(&router::parse(sentence), &SafetyConfig::default_windows())
    }

    fn folders() -> KnownFolders {
        KnownFolders::new(vec![("documents", PathBuf::from(r"D:\OneDrive\Documents"))])
    }

    fn suggest(kind: ReplyKind, value: &str) -> Result<Intent, String> {
        suggested_intent(&reply(kind, value), &folders())
    }

    #[test]
    fn sentences_the_rules_cannot_handle_are_asked() {
        let cases = [
            "can you pull up my downloads",
            "open my downloads",
            "open the downloads folder",
            "open folder downloads",
            "go to my email",
            "go to youtube please",
            "go to intranet",
            "open file report",
            "open file report.pdf",
        ];
        for sentence in cases {
            assert!(asked(sentence).is_some(), "{sentence}");
        }
    }

    #[test]
    fn everything_else_is_not_asked() {
        let cases = [
            "cancel",
            "stop",
            "",
            "   ",
            "open notepad",
            "open github",
            "go to github",
            "go to github.com",
            "go to javascript:alert(1)",
            "go to file:///c:/windows",
            r"open folder D:\nope",
            r"open folder \\server\share",
            "open folder //server/share",
            "open folder C:",
            r"open file C:\x\setup.exe",
        ];
        for sentence in cases {
            assert_eq!(asked(sentence), None, "{sentence}");
        }
    }

    #[test]
    fn the_reason_is_the_message_given_without_the_model() {
        let cfg = SafetyConfig::default_windows();
        assert_eq!(
            asked("make me a sandwich").as_deref(),
            Some(NOT_UNDERSTOOD_MESSAGE)
        );
        for sentence in [
            "open my downloads",
            "go to my email",
            "go to intranet",
            "open folder downloads",
            "open file report",
        ] {
            let refusal = safety::validate(&router::parse(sentence), &cfg).unwrap_err();
            assert_eq!(asked(sentence), Some(refusal.to_string()), "{sentence}");
        }
    }

    #[test]
    fn a_site_alias_with_a_space_is_not_asked() {
        let mut cfg = SafetyConfig::default();
        cfg.sites
            .insert("my email".into(), "https://mail.example.com".into());
        assert_eq!(needs_model(&router::parse("go to my email"), &cfg), None);
    }

    #[test]
    fn hidden_and_control_characters_are_refused() {
        let kinds = [
            ReplyKind::OpenApp,
            ReplyKind::OpenSite,
            ReplyKind::OpenFolder,
            ReplyKind::OpenFile,
        ];
        let bad = [
            '\0', '\t', '\n', '\r', '\u{1b}', '\u{7f}', '\u{85}', '\u{200B}', '\u{200F}',
            '\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}', '\u{FEFF}',
        ];
        for kind in kinds {
            for c in bad {
                // In the middle and at the end, so trimming cannot hide one.
                for value in [format!("a{c}b"), format!("ab{c}")] {
                    assert_eq!(
                        suggest(kind, &value),
                        Err(REFUSED.to_string()),
                        "{kind:?} {value:?}"
                    );
                }
            }
        }
        assert_eq!(
            suggest(ReplyKind::OpenFile, "Documents\\\u{202E}fdp.exe"),
            Err(REFUSED.to_string())
        );
    }

    #[test]
    fn replies_become_intents() {
        let cases = [
            (
                ReplyKind::OpenApp,
                "Notepad",
                Intent::OpenApp {
                    name: "notepad".into(),
                },
            ),
            (
                ReplyKind::OpenSite,
                " https://Example.com/A ",
                Intent::OpenSite {
                    target: "https://Example.com/A".into(),
                },
            ),
            (
                ReplyKind::OpenFolder,
                "Documents",
                Intent::OpenFolder {
                    path: r"D:\OneDrive\Documents".into(),
                },
            ),
            (
                ReplyKind::OpenFile,
                r" Documents\report.pdf ",
                Intent::OpenFile {
                    path: r"D:\OneDrive\Documents\report.pdf".into(),
                },
            ),
            (
                ReplyKind::OpenFolder,
                r"C:\work",
                Intent::OpenFolder {
                    path: r"C:\work".into(),
                },
            ),
        ];
        for (kind, value, expected) in cases {
            assert_eq!(suggest(kind, value), Ok(expected), "{value}");
        }
    }

    #[test]
    fn an_unsafe_path_inside_a_known_folder_is_refused() {
        for kind in [ReplyKind::OpenFolder, ReplyKind::OpenFile] {
            assert_eq!(
                suggest(kind, r"Documents\..\x"),
                Err("That isn't a safe path inside Documents.".to_string())
            );
        }
    }

    #[test]
    fn an_answer_is_never_an_intent() {
        assert_eq!(
            suggest(ReplyKind::Answer, "open notepad"),
            Err(REFUSED.to_string())
        );
    }
}
