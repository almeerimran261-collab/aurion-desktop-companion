//! Loads, validates and saves the user's settings, and merges them into the allowlist.
//!
//! Settings can only widen what Milo may open by explicit user choice (an app path or a
//! site address), and every entry is checked here before it is ever saved or used.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use contracts::{AppEntry, SettingsSnapshot, SiteEntry, UserSettings};
use safety::SafetyConfig;
use thiserror::Error;

const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_ENTRIES: usize = 50;
const MAX_NAME_CHARS: usize = 40;
/// Modifier spellings understood by the shortcut parser the app registers with.
const MODIFIERS: &[&str] = &[
    "ctrl",
    "control",
    "alt",
    "option",
    "shift",
    "super",
    "cmd",
    "command",
    "cmdorctrl",
    "cmdorcontrol",
    "commandorctrl",
    "commandorcontrol",
];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    /// The settings are not acceptable; the message is shown to the user as is.
    #[error("{0}")]
    Invalid(String),
    #[error("Could not save settings: {0}")]
    Io(String),
}

fn invalid<T>(message: impl Into<String>) -> Result<T, SettingsError> {
    Err(SettingsError::Invalid(message.into()))
}

/// Check every field, including that each app's `.exe` exists right now. Run before saving.
pub fn validate(s: &UserSettings) -> Result<(), SettingsError> {
    validate_structure(s)?;
    for a in &s.apps {
        let name = a.name.trim().to_lowercase();
        if !Path::new(a.path.trim()).is_file() {
            return invalid(format!("The file for \"{name}\" does not exist."));
        }
    }
    Ok(())
}

/// Everything except "does the file exist". Used when loading, so an unplugged drive or an
/// app that moved never costs the user the rest of their settings.
fn validate_structure(s: &UserSettings) -> Result<(), SettingsError> {
    validate_shortcut(&s.shortcut)?;
    validate_shortcut(&s.push_to_talk)?;
    let squash = |v: &str| {
        v.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase()
    };
    if squash(&s.shortcut) == squash(&s.push_to_talk) {
        return invalid("The push-to-talk shortcut must be different from the summon shortcut.");
    }
    if s.apps.len() > MAX_ENTRIES || s.sites.len() > MAX_ENTRIES {
        return invalid(format!(
            "At most {MAX_ENTRIES} apps and {MAX_ENTRIES} sites are allowed."
        ));
    }
    let mut seen = HashSet::new();
    for a in &s.apps {
        let name = validate_name(&a.name, "app")?;
        if !seen.insert(name.clone()) {
            return invalid(format!("The app name \"{name}\" is used twice."));
        }
        validate_app_path(&name, &a.path)?;
    }
    let mut seen = HashSet::new();
    for site in &s.sites {
        let name = validate_name(&site.name, "site")?;
        if !seen.insert(name.clone()) {
            return invalid(format!("The site name \"{name}\" is used twice."));
        }
        validate_site_url(&name, &site.url)?;
    }
    Ok(())
}

/// The exact values that are saved and used: lowercase trimmed names, trimmed paths and
/// normalised URLs. What was validated is what gets launched. Assumes `s` is valid.
pub fn normalize(s: &UserSettings) -> UserSettings {
    UserSettings {
        shortcut: s.shortcut.trim().to_string(),
        push_to_talk: s.push_to_talk.trim().to_string(),
        speak_replies: s.speak_replies,
        start_with_windows: s.start_with_windows,
        cloud_enabled: s.cloud_enabled,
        voice: s.voice,
        apps: s
            .apps
            .iter()
            .map(|a| AppEntry {
                name: a.name.trim().to_lowercase(),
                path: a.path.trim().to_string(),
            })
            .collect(),
        sites: s
            .sites
            .iter()
            .map(|site| SiteEntry {
                name: site.name.trim().to_lowercase(),
                url: safety::normalize_url(site.url.trim())
                    .unwrap_or_else(|_| site.url.trim().to_string()),
            })
            .collect(),
    }
}

/// Defaults plus the user's entries (a user entry wins over a built-in with the same name).
/// Assumes `s` passed [`validate`].
pub fn build_config(s: &UserSettings) -> SafetyConfig {
    let s = normalize(s);
    let mut cfg = SafetyConfig::default_windows();
    for a in s.apps {
        cfg.apps.insert(a.name, PathBuf::from(a.path));
    }
    for site in s.sites {
        cfg.sites.insert(site.name, site.url);
    }
    cfg
}

/// Read the settings file. Never fails: a missing file gives defaults; a damaged one is set
/// aside as `<file>.bad` and defaults are used, with a warning for the user.
pub fn load(path: &Path) -> SettingsSnapshot {
    let defaults = |warning: Option<String>| SettingsSnapshot {
        settings: UserSettings::default(),
        warning,
    };
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return defaults(None),
        Err(err) => {
            return defaults(Some(format!(
                "Could not read settings ({err}). Using defaults."
            )))
        }
    };
    let parsed = if meta.len() > MAX_FILE_BYTES {
        Err("it is too large".to_string())
    } else {
        fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<UserSettings>(&bytes).map_err(|e| e.to_string())
            })
            .and_then(|s| {
                let (s, changed) = resolve_shortcut_clash(s);
                validate_structure(&s)
                    .map(|()| (normalize(&s), changed))
                    .map_err(|e| e.to_string())
            })
    };
    match parsed {
        Ok((settings, warning)) => SettingsSnapshot { settings, warning },
        Err(reason) => {
            let bad = free_backup_name(path);
            let moved = fs::rename(path, &bad).is_ok();
            let kept = if moved {
                format!(" The damaged file was kept as {}.", bad.display())
            } else {
                String::new()
            };
            defaults(Some(format!(
                "Your settings file could not be used ({reason}), so defaults are active.{kept}"
            )))
        }
    }
}

/// Settings saved before push-to-talk existed can use, as their summon key, the key that is
/// now the push-to-talk default. Only the push-to-talk key is replaced (the first of
/// [`FALLBACK_PUSH_TO_TALK`] that differs from the summon key) so the user's apps and sites
/// are not lost; the warning says what changed. Anything else wrong is left to
/// `validate_structure`.
fn resolve_shortcut_clash(mut s: UserSettings) -> (UserSettings, Option<String>) {
    let squash = |v: &str| {
        v.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase()
    };
    let clash = validate_shortcut(&s.shortcut).is_ok()
        && validate_shortcut(&s.push_to_talk).is_ok()
        && squash(&s.shortcut) == squash(&s.push_to_talk);
    if !clash {
        return (s, None);
    }
    let summon = squash(&s.shortcut);
    let Some(replacement) = FALLBACK_PUSH_TO_TALK
        .iter()
        .find(|candidate| squash(candidate) != summon)
    else {
        return (s, None);
    };
    let warning = format!(
        "Your summon shortcut ({}) is the same as the push-to-talk shortcut, so push-to-talk is now {replacement}. Change it in Settings if you prefer another key.",
        s.shortcut.trim()
    );
    s.push_to_talk = (*replacement).to_string();
    (s, Some(warning))
}

/// Tried in order when a saved summon key clashes with push-to-talk.
const FALLBACK_PUSH_TO_TALK: [&str; 3] = ["Ctrl+Alt+V", "Ctrl+Alt+B", "Ctrl+Alt+T"];

/// `<file>.bad`, or `<file>.bad.1`, `.bad.2`, ... so an earlier backup is never overwritten.
fn free_backup_name(path: &Path) -> PathBuf {
    let first = PathBuf::from(format!("{}.bad", path.display()));
    if !first.exists() {
        return first;
    }
    (1..)
        .map(|n| PathBuf::from(format!("{}.bad.{n}", path.display())))
        .find(|candidate| !candidate.exists())
        .expect("an unused backup name exists")
}

/// Validate, then write atomically (temp file, then rename).
pub fn save(path: &Path, s: &UserSettings) -> Result<(), SettingsError> {
    validate(s)?;
    let s = &normalize(s);
    let io = |e: std::io::Error| SettingsError::Io(e.to_string());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    let json = serde_json::to_vec_pretty(s).map_err(|e| SettingsError::Io(e.to_string()))?;
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    fs::write(&tmp, json).map_err(io)?;
    fs::rename(&tmp, path).map_err(io)
}

fn validate_shortcut(shortcut: &str) -> Result<(), SettingsError> {
    let hint = "Use a modifier and one key, for example Ctrl+Alt+A.";
    let parts: Vec<&str> = shortcut.split('+').map(str::trim).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return invalid(format!("That shortcut is not valid. {hint}"));
    }
    let is_modifier = |p: &str| MODIFIERS.contains(&p.to_ascii_lowercase().as_str());
    let modifiers = parts.iter().filter(|p| is_modifier(p)).count();
    let keys = parts.len() - modifiers;
    if modifiers == 0 || keys != 1 {
        return invalid(format!("That shortcut is not valid. {hint}"));
    }
    // The same parser the app registers shortcuts with, so "valid" means "can be registered".
    if shortcut.parse::<global_hotkey::hotkey::HotKey>().is_err() {
        return invalid(format!("Milo does not know that key combination. {hint}"));
    }
    Ok(())
}

/// Returns the normalised (trimmed, lowercase) name.
fn validate_name(raw: &str, kind: &str) -> Result<String, SettingsError> {
    let name = raw.trim().to_lowercase();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return invalid(format!(
            "Each {kind} needs a name of 1 to {MAX_NAME_CHARS} characters."
        ));
    }
    let ok = name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'));
    if !ok {
        return invalid(format!(
            "The {kind} name \"{name}\" may only use letters, digits, spaces, - _ and ."
        ));
    }
    Ok(name)
}

fn validate_app_path(name: &str, raw: &str) -> Result<(), SettingsError> {
    let path = Path::new(raw.trim());
    if raw.trim().starts_with(r"\\") || !path.is_absolute() {
        return invalid(format!(
            "The path for \"{name}\" must be a full local path such as C:\\Tools\\app.exe."
        ));
    }
    let is_exe = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_exe {
        return invalid(format!(
            "The path for \"{name}\" must point to an .exe file."
        ));
    }
    Ok(())
}

fn validate_site_url(name: &str, raw: &str) -> Result<(), SettingsError> {
    let url = raw.trim();
    if !url.contains("://") {
        return invalid(format!(
            "The address for \"{name}\" must start with http:// or https://."
        ));
    }
    safety::normalize_url(url)
        .map(|_| ())
        .map_err(|e| SettingsError::Invalid(format!("The address for \"{name}\": {e}")))
}
