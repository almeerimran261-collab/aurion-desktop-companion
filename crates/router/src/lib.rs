//! Deterministic command router: turns typed text into an [`Intent`].
//!
//! Pure and total: it never panics and never touches the OS. Whether an intent
//! is allowed is decided later by the safety layer.

use contracts::Intent;

const UNKNOWN_RAW_MAX_CHARS: usize = 200;

/// Parse user text into an [`Intent`]. Unsupported input yields [`Intent::Unknown`].
pub fn parse(text: &str) -> Intent {
    let trimmed = text.trim();
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");

    parse_normalized(&collapsed).unwrap_or_else(|| Intent::Unknown {
        raw: trimmed.chars().take(UNKNOWN_RAW_MAX_CHARS).collect(),
    })
}

fn parse_normalized(s: &str) -> Option<Intent> {
    if ["cancel", "stop", "never mind", "nevermind"]
        .iter()
        .any(|word| s.eq_ignore_ascii_case(word))
    {
        return Some(Intent::Cancel);
    }

    if let Some(rest) =
        strip_prefix_ci(s, "open folder ").or_else(|| strip_prefix_ci(s, "open directory "))
    {
        return non_empty_path(rest).map(|path| Intent::OpenFolder { path });
    }
    if let Some(rest) = strip_prefix_ci(s, "open the ") {
        if let Some(path) = strip_suffix_ci(rest, " folder") {
            return non_empty_path(path).map(|path| Intent::OpenFolder { path });
        }
    }
    if let Some(rest) = strip_prefix_ci(s, "open file ") {
        return non_empty_path(rest).map(|path| Intent::OpenFile { path });
    }
    if let Some(rest) = strip_prefix_ci(s, "go to ") {
        return non_empty_name(rest).map(|target| Intent::OpenSite { target });
    }
    for verb in ["open ", "launch ", "start "] {
        if let Some(rest) = strip_prefix_ci(s, verb) {
            let name = non_empty_name(rest)?;
            // "open folder" with no path is an incomplete request, not an app called "folder".
            if matches!(name.as_str(), "folder" | "file" | "directory") {
                return None;
            }
            return Some(if looks_like_domain(&name) {
                Intent::OpenSite { target: name }
            } else {
                Intent::OpenApp { name }
            });
        }
    }
    None
}

/// A bare host such as `github.com`: has a dot, no spaces, no path separators.
fn looks_like_domain(name: &str) -> bool {
    name.contains('.') && !name.contains(' ') && !name.contains('\\') && !name.contains('/')
}

/// App and site names are matched case-insensitively, so they are lowercased.
fn non_empty_name(raw: &str) -> Option<String> {
    let name = strip_quotes(raw).to_lowercase();
    (!name.is_empty()).then_some(name)
}

/// Paths keep their original case.
fn non_empty_path(raw: &str) -> Option<String> {
    let path = strip_quotes(raw);
    (!path.is_empty()).then(|| path.to_string())
}

fn strip_quotes(s: &str) -> &str {
    s.trim().trim_matches(|c| c == '"' || c == '\'').trim()
}

/// Case-insensitive (ASCII) prefix strip that is safe on any UTF-8 input.
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let split = s.len().checked_sub(suffix.len())?;
    let tail = s.get(split..)?;
    tail.eq_ignore_ascii_case(suffix).then(|| &s[..split])
}
