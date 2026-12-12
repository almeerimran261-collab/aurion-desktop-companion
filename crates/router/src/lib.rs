//! Deterministic command router: turns typed text into an [`Intent`].
//!
//! Pure and total: it never panics and never touches the OS. Whether an intent
//! is allowed is decided later by the safety layer.
//!
//! Verbs ("open", "folder", ...) are matched case-insensitively and tolerate extra
//! whitespace, but the payload after them (a path or a URL) is passed through exactly as
//! typed: paths keep their spacing and URLs keep their case. Only app names, which are
//! looked up case-insensitively, are normalised.

use contracts::{Intent, VisualizerView};

const UNKNOWN_RAW_MAX_CHARS: usize = 200;

/// Parse user text into an [`Intent`]. Unsupported input yields [`Intent::Unknown`].
pub fn parse(text: &str) -> Intent {
    let trimmed = text.trim();
    parse_trimmed(trimmed).unwrap_or_else(|| Intent::Unknown {
        raw: trimmed.chars().take(UNKNOWN_RAW_MAX_CHARS).collect(),
    })
}

fn parse_trimmed(s: &str) -> Option<Intent> {
    let collapsed = collapse_whitespace(s);
    if ["cancel", "stop", "never mind", "nevermind"]
        .iter()
        .any(|word| collapsed.eq_ignore_ascii_case(word))
    {
        return Some(Intent::Cancel);
    }

    // Before the generic verbs, which would take these as an app or a folder name.
    if let Some(view) = parse_visualizer(&collapsed) {
        return Some(Intent::ShowVisualizer { view });
    }
    if let Some(place) = parse_place(&collapsed) {
        return Some(place);
    }

    if let Some(rest) =
        strip_words(s, &["open", "folder"]).or_else(|| strip_words(s, &["open", "directory"]))
    {
        return payload(rest).map(|path| Intent::OpenFolder { path });
    }
    if let Some(rest) = strip_words(s, &["open", "the"]) {
        if let Some(path) = strip_last_word(rest, "folder") {
            return payload(path).map(|path| Intent::OpenFolder { path });
        }
    }
    if let Some(rest) = strip_words(s, &["open", "file"]) {
        return payload(rest).map(|path| Intent::OpenFile { path });
    }
    if let Some(rest) = strip_words(s, &["go", "to"]) {
        return payload(rest).map(|target| Intent::OpenSite { target });
    }
    for verb in ["open", "launch", "start"] {
        if let Some(rest) = strip_words(s, &[verb]) {
            let target = payload(rest)?;
            return Some(if looks_like_domain(&target) {
                Intent::OpenSite { target }
            } else {
                Intent::OpenApp {
                    name: collapse_whitespace(&target).to_lowercase(),
                }
            });
        }
    }
    None
}

/// "This PC", File Explorer or a drive, such as "open the D drive". Trailing `.`, `!` and
/// `?` are ignored, since speech recognition adds them. `collapsed` has single spaces
/// between words.
fn parse_place(collapsed: &str) -> Option<Intent> {
    let lower = collapsed.to_ascii_lowercase();
    let said = lower.trim_end_matches(['.', '!', '?']).trim_end();
    if matches!(said, "open this pc" | "open my computer") {
        return Some(Intent::OpenThisPc);
    }
    // The installed app, not `open file <path>` of a file called "explorer".
    if matches!(said, "open file explorer" | "open explorer") {
        return Some(Intent::OpenApp {
            name: "file explorer".into(),
        });
    }

    let rest = strip_words(said, &["open"]).or_else(|| strip_words(said, &["go", "to"]))?;
    let rest = strip_words(rest, &["the"]).unwrap_or(rest);
    let rest = strip_last_word(rest, "folder").unwrap_or(rest);
    let rest = rest.trim_matches(['"', '\'']);
    let words: Vec<&str> = rest.split(' ').collect();
    let letter = match words.as_slice() {
        // "D", or "D:" as in "the D: drive".
        [letter, "drive"] | ["drive", letter] => letter.strip_suffix(':').unwrap_or(letter),
        // "D-drive", "D:" or "D:\"; never a bare "D", which is an app name.
        [one] => one
            .strip_suffix("-drive")
            .or_else(|| one.strip_suffix('\\').unwrap_or(one).strip_suffix(':'))?,
        _ => return None,
    };
    match letter.as_bytes() {
        [byte] if byte.is_ascii_alphabetic() => Some(Intent::OpenFolder {
            path: format!("{}:\\", char::from(byte.to_ascii_uppercase())),
        }),
        _ => None,
    }
}

/// "Open the visualizer", "show me sorting", "show bubble sort", "show me a linked list".
/// Only these whole sentences: "open sorting office" stays an app and "show me the linked
/// list file" stays unknown. Trailing `.`, `!` and `?` are ignored, as in [`parse_place`].
fn parse_visualizer(collapsed: &str) -> Option<VisualizerView> {
    let lower = collapsed.to_ascii_lowercase();
    let said = lower.trim_end_matches(['.', '!', '?']).trim_end();
    if matches!(
        said,
        "open visualizer" | "open the visualizer" | "open visualiser" | "open the visualiser"
    ) {
        return Some(VisualizerView::Bubble);
    }
    let rest = strip_words(said, &["show"])?;
    let rest = strip_words(rest, &["me"]).unwrap_or(rest);
    Some(match rest {
        "sorting" | "bubble sort" => VisualizerView::Bubble,
        "selection sort" => VisualizerView::Selection,
        "insertion sort" => VisualizerView::Insertion,
        "linked list" | "a linked list" => VisualizerView::LinkedList,
        _ => return None,
    })
}

/// A bare host such as `github.com`: has a dot, no spaces, no path separators before the
/// first `/` (a URL path after the host is fine).
fn looks_like_domain(target: &str) -> bool {
    let host = target.split(['/', '?', '#']).next().unwrap_or("");
    host.contains('.') && !target.contains(char::is_whitespace) && !target.contains('\\')
}

/// The text after a verb, with surrounding quotes and spaces removed and nothing else changed.
fn payload(rest: &str) -> Option<String> {
    let cleaned = rest.trim().trim_matches(['"', '\'']).trim();
    (!cleaned.is_empty()).then(|| cleaned.to_string())
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strip leading `words` (case-insensitive, any whitespace between them) and return the
/// untouched remainder. Boundary-safe on any UTF-8 input.
fn strip_words<'a>(s: &'a str, words: &[&str]) -> Option<&'a str> {
    let mut rest = s.trim_start();
    for word in words {
        let head = rest.get(..word.len())?;
        if !head.eq_ignore_ascii_case(word) {
            return None;
        }
        let after = &rest[word.len()..];
        if !after.is_empty() && !after.starts_with(char::is_whitespace) {
            return None; // "folders" is not "folder"
        }
        rest = after.trim_start();
    }
    Some(rest.trim_end())
}

/// If the last whitespace-separated word of `s` is `word` (case-insensitive), return the rest.
fn strip_last_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let (head, tail) = s.rsplit_once(char::is_whitespace)?;
    tail.eq_ignore_ascii_case(word).then(|| head.trim_end())
}
