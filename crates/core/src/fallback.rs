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
            return (!raw.is_empty() && !means_cancel(raw) && !is_lone_reply(raw))
                .then(|| NOT_UNDERSTOOD_MESSAGE.to_string());
        }
        // Only a name found nowhere: a name matching several installed apps is answered here.
        Intent::OpenApp { .. } => refusal().filter(|err| matches!(err, SafetyError::UnknownApp(_))),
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
        Intent::OpenFolder { .. }
        | Intent::OpenFile { .. }
        | Intent::OpenThisPc
        // Built in and always valid: nothing about it is ever sent.
        | Intent::ShowVisualizer { .. }
        | Intent::Cancel => None,
    };
    reason.map(|err| err.to_string())
}

/// A short sentence such as "Stop it." or "never mind that": the router only knows the exact
/// words, but someone trying to call it off must not have the sentence sent anywhere.
fn means_cancel(text: &str) -> bool {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|word| !word.is_empty())
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    words.len() <= 3
        && matches!(
            words.as_slice(),
            ["cancel" | "stop" | "nevermind", ..] | ["never", "mind", ..]
        )
}

/// A lone "yes", "no", "ok" or "okay", ignoring case and surrounding punctuation: most likely
/// meant for a question, which only the Yes and No buttons can answer, so it is never sent.
pub(crate) fn is_lone_reply(text: &str) -> bool {
    let word = text
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    matches!(word.as_str(), "yes" | "no" | "ok" | "okay")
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

/// Characters other than controls that show as nothing, change how their neighbours are
/// shown, or have no agreed appearance (private use).
const HIDDEN_RANGES: &[(char, char)] = &[
    ('\u{00AD}', '\u{00AD}'),    // soft hyphen
    ('\u{034F}', '\u{034F}'),    // combining grapheme joiner
    ('\u{0600}', '\u{0605}'),    // Arabic number signs
    ('\u{061C}', '\u{061C}'),    // Arabic letter mark
    ('\u{06DD}', '\u{06DD}'),    // Arabic end of ayah
    ('\u{070F}', '\u{070F}'),    // Syriac abbreviation mark
    ('\u{08E2}', '\u{08E2}'),    // Arabic disputed end of ayah
    ('\u{115F}', '\u{1160}'),    // Hangul fillers
    ('\u{17B4}', '\u{17B5}'),    // Khmer inherent vowels
    ('\u{180B}', '\u{180F}'),    // Mongolian selectors
    ('\u{200B}', '\u{200F}'),    // zero width and direction marks
    ('\u{2028}', '\u{202E}'),    // line separators and direction embedding
    ('\u{2060}', '\u{206F}'),    // invisible operators and direction isolates
    ('\u{3164}', '\u{3164}'),    // Hangul filler
    ('\u{E000}', '\u{F8FF}'),    // private use
    ('\u{FE00}', '\u{FE0F}'),    // variation selectors
    ('\u{FEFF}', '\u{FEFF}'),    // byte order mark
    ('\u{FFA0}', '\u{FFA0}'),    // halfwidth Hangul filler
    ('\u{FFF0}', '\u{FFFB}'),    // specials
    ('\u{110BD}', '\u{110BD}'),  // Kaithi number sign
    ('\u{13430}', '\u{1343F}'),  // Egyptian hieroglyph controls
    ('\u{1BCA0}', '\u{1BCA3}'),  // shorthand controls
    ('\u{1D173}', '\u{1D17A}'),  // musical controls
    ('\u{E0000}', '\u{E0FFF}'),  // tags and more variation selectors
    ('\u{F0000}', '\u{10FFFD}'), // private use planes
];

fn is_hidden(c: char) -> bool {
    c.is_control()
        || HIDDEN_RANGES
            .iter()
            .any(|&(first, last)| (first..=last).contains(&c))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use contracts::InstalledApp;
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
            // Only contains the visualizer's words.
            "show me the linked list file",
            "show me sorting algorithms",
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
            "open this pc",
            "open my computer",
            // Whether or not there is a Q drive, the answer is local.
            "open q drive",
            "open the visualizer",
            "show me sorting",
            "show insertion sort",
            "show me a linked list",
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
    fn a_name_matching_several_installed_apps_is_not_asked() {
        let installed = ["Studio One", "Studio Two"].map(|name| InstalledApp {
            name: name.into(),
            id: name.into(),
            target: None,
            has_arguments: false,
        });
        let cfg = SafetyConfig {
            installed: Arc::new(installed.to_vec()),
            ..SafetyConfig::default()
        };
        assert_eq!(needs_model(&router::parse("open studio"), &cfg), None);
        assert_eq!(needs_model(&router::parse("open studio one"), &cfg), None);
        assert!(needs_model(&router::parse("open studio three"), &cfg).is_some());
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
    fn every_invisible_or_private_range_is_refused_at_both_ends() {
        let ranges = [
            (0x00AD, 0x00AD),
            (0x034F, 0x034F),
            (0x0600, 0x0605),
            (0x061C, 0x061C),
            (0x06DD, 0x06DD),
            (0x070F, 0x070F),
            (0x08E2, 0x08E2),
            (0x115F, 0x1160),
            (0x17B4, 0x17B5),
            (0x180B, 0x180F),
            (0x200B, 0x200F),
            (0x2028, 0x202E),
            (0x2060, 0x206F),
            (0x3164, 0x3164),
            (0xE000, 0xF8FF),
            (0xFE00, 0xFE0F),
            (0xFEFF, 0xFEFF),
            (0xFFA0, 0xFFA0),
            (0xFFF0, 0xFFFB),
            (0x110BD, 0x110BD),
            (0x13430, 0x1343F),
            (0x1BCA0, 0x1BCA3),
            (0x1D173, 0x1D17A),
            (0xE0000, 0xE0FFF),
            (0xF0000, 0x10FFFD),
        ];
        for (first, last) in ranges {
            for code in [first, last] {
                let c = char::from_u32(code).unwrap();
                assert_eq!(
                    suggest(ReplyKind::OpenFile, &format!("Documents\\a{c}.txt")),
                    Err(REFUSED.to_string()),
                    "U+{code:04X}"
                );
            }
        }
    }

    #[test]
    fn neighbours_of_the_refused_ranges_are_accepted() {
        let neighbours = [
            '\u{AC}',
            '\u{AE}',
            '\u{34E}',
            '\u{350}',
            '\u{5FF}',
            '\u{606}',
            '\u{61B}',
            '\u{61D}',
            '\u{6DE}',
            '\u{710}',
            '\u{1161}',
            '\u{17B6}',
            '\u{180A}',
            '\u{1810}',
            '\u{200A}',
            '\u{2010}',
            '\u{2027}',
            '\u{202F}',
            '\u{2070}',
            '\u{3163}',
            '\u{3165}',
            '\u{F900}',
            '\u{FE10}',
            '\u{FF9F}',
            '\u{FFA1}',
            '\u{FFFC}',
            '\u{1D17B}',
        ];
        for c in neighbours {
            assert!(
                suggest(ReplyKind::OpenFile, &format!("Documents\\a{c}b.txt")).is_ok(),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    #[test]
    fn ordinary_text_in_other_scripts_is_accepted() {
        let names = [
            "Caf\u{e9} r\u{e9}sum\u{e9}.pdf",
            // The same accent as a combining mark.
            "Cafe\u{301}.pdf",
            "Z\u{fc}rich \u{e5}\u{f1}.txt",
            // Arabic, with vowel marks.
            "\u{645}\u{64E}\u{644}\u{64E}\u{641}\u{651}.pdf",
            // Urdu.
            "\u{627}\u{631}\u{62F}\u{648} \u{6A9}\u{6CC} \u{641}\u{627}\u{626}\u{644}\u{6D4}.txt",
            // Chinese, Japanese and Korean.
            "\u{6587}\u{4EF6}\u{3002}.txt",
            "\u{30EC}\u{30DD}\u{30FC}\u{30C8}\u{3068}.txt",
            "\u{BCF4}\u{ACE0}\u{C11C}.txt",
        ];
        for name in names {
            assert_eq!(
                suggest(ReplyKind::OpenFile, &format!("Documents\\{name}")),
                Ok(Intent::OpenFile {
                    path: format!("D:\\OneDrive\\Documents\\{name}"),
                }),
                "{name}"
            );
        }
    }

    #[test]
    fn a_short_sentence_meant_as_cancel_stays_local() {
        let cases = [
            "cancel.",
            "stop!",
            "Stop it",
            "cancel that",
            "never mind that",
            "Never mind.",
            "Nevermind, thanks.",
            "CANCEL, PLEASE!",
            "stop stop stop",
            "\"Stop.\"",
            "... stop that now",
        ];
        for sentence in cases {
            assert_eq!(asked(sentence), None, "{sentence}");
        }
    }

    #[test]
    fn a_lone_yes_no_or_ok_stays_local() {
        for sentence in ["yes", "No", "OK", "okay.", " Yes! ", "\"no\"", "...ok?"] {
            assert_eq!(asked(sentence), None, "{sentence}");
            assert!(is_lone_reply(sentence), "{sentence}");
        }
        for sentence in [
            "yes please",
            "ok google",
            "no way",
            "yesterday",
            "okay then",
            "o k",
        ] {
            assert!(!is_lone_reply(sentence), "{sentence}");
        }
    }

    #[test]
    fn longer_or_different_sentences_are_still_asked() {
        let cases = [
            "yes please open my downloads",
            "ok google",
            "stop windows from updating how",
            "cancel my meeting tomorrow",
            "never mind the weather today",
            "never gonna",
            "stopwatch please",
            "please stop",
            "mind that",
        ];
        for sentence in cases {
            assert!(asked(sentence).is_some(), "{sentence}");
        }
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
    fn no_reply_can_become_a_visualizer_request() {
        // Exhaustive, so a new kind has to be looked at here.
        let kinds = [
            ReplyKind::OpenApp,
            ReplyKind::OpenSite,
            ReplyKind::OpenFolder,
            ReplyKind::OpenFile,
            ReplyKind::Answer,
        ];
        for kind in kinds {
            match kind {
                ReplyKind::OpenApp
                | ReplyKind::OpenSite
                | ReplyKind::OpenFolder
                | ReplyKind::OpenFile
                | ReplyKind::Answer => {}
            }
            for value in [
                "visualizer",
                "open visualizer",
                "show me bubble sort",
                "linked list",
                r"Documents\visualizer",
            ] {
                let intent = suggest(kind, value);
                assert!(
                    !matches!(intent, Ok(Intent::ShowVisualizer { .. })),
                    "{kind:?} {value:?} -> {intent:?}"
                );
            }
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
