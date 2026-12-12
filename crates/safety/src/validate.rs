//! Turns an untrusted [`Intent`] into a safe [`Action`], or explains why not.
//!
//! This is the only place that creates `Action`s. Nothing here runs a command.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use contracts::{Action, Intent};
use thiserror::Error;

use crate::config::SafetyConfig;
use crate::words;

/// How many apps an ambiguous name is answered with.
const MAX_NAMED_MATCHES: usize = 5;

/// "Open file" only opens these plain document, picture, audio and video types.
///
/// This is an allowlist on purpose: Windows runs or installs far more file types than any
/// blocklist can keep up with (.vbe, .msc, .url, .appref-ms, .iso, ...). Anything not listed,
/// including files with no extension, is refused.
const ALLOWED_FILE_EXTENSIONS: &[&str] = &[
    // text and documents
    "txt", "md", "log", "csv", "json", "xml", "yaml", "yml", "toml", "pdf", "rtf", "doc", "docx",
    "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "epub", // pictures
    "png", "jpg", "jpeg", "gif", "bmp", "webp", // audio and video
    "mp3", "wav", "flac", "m4a", "ogg", "mp4", "mkv", "avi", "mov", "webm",
];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SafetyError {
    #[error("I don't know an app called \"{0}\".")]
    UnknownApp(String),
    /// `names`: at most five of them, for the user. `count`: how many matched in all, for
    /// the audit log, which never records installed-app names.
    #[error("Several apps match: {names}. Say the full name.")]
    AmbiguousApp { names: String, count: usize },
    #[error("I don't know a site called \"{0}\". Try a full address like example.com.")]
    UnknownSite(String),
    #[error("{0}")]
    BadPath(String),
    #[error("For safety I only open documents, pictures, audio and video, not {0} files.")]
    BlockedExtension(String),
    #[error("{0}")]
    BadUrl(String),
    #[error("That is not something I can open.")]
    Unsupported,
}

/// Validate `intent` against `cfg`.
pub fn validate(intent: &Intent, cfg: &SafetyConfig) -> Result<Action, SafetyError> {
    match intent {
        Intent::OpenApp { name } => resolve_app(name, cfg),
        Intent::OpenSite { target } => resolve_site(target, cfg),
        Intent::OpenFolder { path } => resolve_folder(path),
        Intent::OpenFile { path } => resolve_file(path),
        // A fixed view: nothing from the request goes into it.
        Intent::OpenThisPc => Ok(Action::OpenThisPc),
        // Milo's own window on one of a closed set of views.
        Intent::ShowVisualizer { view } => Ok(Action::ShowVisualizer { view: *view }),
        Intent::Cancel | Intent::Unknown { .. } => Err(SafetyError::Unsupported),
    }
}

fn resolve_app(name: &str, cfg: &SafetyConfig) -> Result<Action, SafetyError> {
    let key = name.trim().to_lowercase();
    if let Some(exe) = cfg.apps.get(&key) {
        return Ok(Action::LaunchApp { exe: exe.clone() });
    }
    // "open github" is parsed as an app name; fall back to site aliases.
    if let Some(url) = cfg.sites.get(&key) {
        return Ok(Action::OpenUrl { url: url.clone() });
    }
    resolve_installed(&key, cfg)?.ok_or_else(|| SafetyError::UnknownApp(name.trim().to_string()))
}

/// A name with its ends trimmed and each run of whitespace as one space.
fn collapse_whitespace(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The installed app called `key`, or else the only one whose name has every word of `key`.
/// `key` is lower-case, and is only ever compared with names: the action is built from the
/// list entry. Two different names are never chosen between.
fn resolve_installed(key: &str, cfg: &SafetyConfig) -> Result<Option<Action>, SafetyError> {
    let key = collapse_whitespace(key);
    let asked = words(&key);
    // A request with no words would otherwise match every name.
    if asked.is_empty() {
        return Ok(None);
    }
    // Keyed by lower-case name: sorted, and a name listed twice is one app (the first).
    let mut matches = BTreeMap::new();
    for app in cfg.installed.iter() {
        let name = collapse_whitespace(&app.name).to_lowercase();
        let has = words(&name);
        if asked.iter().all(|word| has.contains(word)) {
            matches.entry(name).or_insert(app);
        }
    }
    let found = match matches.get(&key) {
        Some(exact) => *exact,
        None if matches.len() > 1 => {
            let names: Vec<String> = matches
                .values()
                .take(MAX_NAMED_MATCHES)
                .map(|app| collapse_whitespace(&app.name))
                .collect();
            return Err(SafetyError::AmbiguousApp {
                names: names.join(", "),
                count: matches.len(),
            });
        }
        None => match matches.into_values().next() {
            Some(only) => only,
            None => return Ok(None),
        },
    };
    Ok(Some(Action::LaunchInstalled {
        id: found.id.clone(),
        name: found.name.clone(),
        target: found.target.clone(),
        has_arguments: found.has_arguments,
    }))
}

fn resolve_site(target: &str, cfg: &SafetyConfig) -> Result<Action, SafetyError> {
    let key = target.trim().to_lowercase();
    if let Some(url) = cfg.sites.get(&key) {
        return Ok(Action::OpenUrl { url: url.clone() });
    }
    Ok(Action::OpenUrl {
        url: normalize_url(target)?,
    })
}

/// Accept only plain http/https URLs (or a bare domain, which becomes https).
pub fn normalize_url(target: &str) -> Result<String, SafetyError> {
    let t = target.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return Err(bad_url("That address is empty or contains spaces."));
    }

    let (scheme, rest) = match t.split_once("://") {
        Some((scheme, rest)) => {
            let scheme = scheme.to_ascii_lowercase();
            if scheme != "http" && scheme != "https" {
                return Err(bad_url("Only http and https addresses are allowed."));
            }
            (scheme, rest)
        }
        None if t.contains(':') => {
            return Err(bad_url("Only http and https addresses are allowed."));
        }
        None if !t.contains('.') => return Err(SafetyError::UnknownSite(t.to_string())),
        None => ("https".to_string(), t),
    };

    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(host_end);
    if !is_plain_host(host) {
        return Err(bad_url("That doesn't look like a valid web address."));
    }
    Ok(format!("{scheme}://{}{tail}", host.to_ascii_lowercase()))
}

/// A dotted host name: letters, digits, hyphens and dots only. This rejects `@`, `:` and spaces.
fn is_plain_host(host: &str) -> bool {
    !host.is_empty()
        && host.contains('.')
        && !host.contains("..")
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

fn bad_url(message: &str) -> SafetyError {
    SafetyError::BadUrl(message.to_string())
}

fn resolve_folder(raw: &str) -> Result<Action, SafetyError> {
    let path = clean_path(raw)?;
    let canonical = canonicalize_existing(&path)?;
    if !canonical.is_dir() {
        return Err(SafetyError::BadPath(format!(
            "{} is not a folder.",
            path.display()
        )));
    }
    Ok(Action::OpenPath { path: canonical })
}

fn resolve_file(raw: &str) -> Result<Action, SafetyError> {
    let path = clean_path(raw)?;
    check_extension(&path)?;
    let canonical = canonicalize_existing(&path)?;
    check_extension(&canonical)?;
    if !canonical.is_file() {
        return Err(SafetyError::BadPath(format!(
            "{} is not a file.",
            path.display()
        )));
    }
    Ok(Action::OpenPath { path: canonical })
}

/// Trim quotes and spaces, then reject anything that is not a plain absolute local path.
fn clean_path(raw: &str) -> Result<PathBuf, SafetyError> {
    let p = raw.trim().trim_matches(['"', '\'']).trim();
    if p.is_empty() {
        return Err(SafetyError::BadPath("The path is empty.".into()));
    }
    if is_network(p) {
        return Err(network_path());
    }
    // A colon is only valid as the drive separator (C:). Anything else could be an NTFS stream.
    if p.char_indices().any(|(i, c)| c == ':' && i != 1) {
        return Err(SafetyError::BadPath(
            "That path contains a character that is not allowed.".into(),
        ));
    }
    let path = Path::new(p);
    if !path.is_absolute() {
        return Err(SafetyError::BadPath(format!(
            "{p} is not a full path. Use something like D:\\work."
        )));
    }
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(SafetyError::BadPath(
            "Paths containing .. are not allowed.".into(),
        ));
    }
    Ok(path.to_path_buf())
}

fn check_extension(path: &Path) -> Result<(), SafetyError> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let name = name.unwrap_or_default();
    // Windows ignores trailing dots and spaces, so "setup.exe." is still setup.exe.
    let name = name.trim_end_matches(['.', ' ']);
    match name.rsplit_once('.') {
        Some((_, ext)) if ALLOWED_FILE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) => {
            Ok(())
        }
        Some((_, ext)) => Err(SafetyError::BlockedExtension(format!(".{ext}"))),
        None => Err(SafetyError::BlockedExtension("extension-less".into())),
    }
}

fn canonicalize_existing(path: &Path) -> Result<PathBuf, SafetyError> {
    let canonical = fs::canonicalize(path)
        .map_err(|_| SafetyError::BadPath(format!("{} does not exist.", path.display())))?;
    local_resolved(canonical)
}

/// The resolved path without its verbatim prefix, if it is local. Anything still starting
/// with `\\` (`\\?\UNC\...`, `\\server\share`) is a network path: a mapped network drive or a
/// link to a share resolves to one even when the path as written looked local.
fn local_resolved(canonical: PathBuf) -> Result<PathBuf, SafetyError> {
    let path = strip_verbatim_prefix(canonical);
    if is_network(&path.to_string_lossy()) {
        return Err(network_path());
    }
    Ok(path)
}

fn is_network(path: &str) -> bool {
    path.starts_with("\\\\") || path.starts_with("//")
}

fn network_path() -> SafetyError {
    SafetyError::BadPath("Network (UNC) paths are not allowed.".into())
}

/// `fs::canonicalize` returns `\\?\C:\...` on Windows; turn it back into `C:\...`.
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network() -> Result<PathBuf, SafetyError> {
        Err(SafetyError::BadPath(
            "Network (UNC) paths are not allowed.".into(),
        ))
    }

    #[test]
    fn a_resolved_network_path_is_refused() {
        // What a mapped network drive or a link to a share resolves to.
        for resolved in [
            r"\\?\UNC\server\share\work",
            r"\\?\unc\server\share",
            r"\\server\share\notes.txt",
            r"\\?\GLOBALROOT\Device\Mup\server\share",
        ] {
            assert_eq!(
                local_resolved(PathBuf::from(resolved)),
                network(),
                "{resolved}"
            );
        }
    }

    #[test]
    fn a_resolved_local_path_keeps_working() {
        for (resolved, shown) in [
            (r"\\?\D:\", r"D:\"),
            (r"\\?\C:\work\notes.txt", r"C:\work\notes.txt"),
            (r"D:\work", r"D:\work"),
        ] {
            assert_eq!(
                local_resolved(PathBuf::from(resolved)),
                Ok(PathBuf::from(shown)),
                "{resolved}"
            );
        }
    }
}
