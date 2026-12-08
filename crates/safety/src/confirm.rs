//! Which actions the user has to say Yes to first: system tools, installers and uninstallers
//! found in the installed-app list.
//!
//! This is a block list and cannot be complete.

use std::path::Path;

use contracts::Action;

use crate::words;

/// A name containing one of these needs a Yes.
const NAME_PHRASES: &[&str] = &[
    "command prompt",
    "powershell",
    "terminal",
    "registry editor",
    "task manager",
    "task scheduler",
    "disk management",
    "computer management",
    "event viewer",
    "system configuration",
];

/// A name that is exactly one of these needs a Yes.
const WHOLE_NAMES: &[&str] = &["run", "services"];

/// A name with one of these words needs a Yes.
const NAME_WORDS: &[&str] = &[
    "bash",
    "shell",
    "uninstall",
    "uninstaller",
    "setup",
    "install",
    "installer",
];

/// Programs that need a Yes whatever the entry is called.
const TARGET_FILES: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wt.exe",
    "bash.exe",
    "wsl.exe",
    "regedit.exe",
    "mmc.exe",
    "msconfig.exe",
    "diskpart.exe",
    "taskmgr.exe",
];

/// Consoles, control panel items and scripts.
const TARGET_EXTENSIONS: &[&str] = &["msc", "cpl", "bat", "cmd", "ps1", "vbs", "reg"];

/// A target file name containing one of these is an installer or uninstaller
/// ("unins000.exe", "FooSetup.exe").
const TARGET_PARTS: &[&str] = &["unins", "install", "setup"];

/// Whether the user must say Yes before `action` runs. Only installed apps can need it:
/// the other actions are limited by `validate`, or were chosen by the user in Settings.
pub fn needs_confirmation(action: &Action) -> bool {
    match action {
        Action::LaunchInstalled { name, target, .. } => {
            risky_name(name) || target.as_deref().is_some_and(risky_target)
        }
        Action::LaunchApp { .. }
        | Action::OpenPath { .. }
        | Action::OpenUrl { .. }
        | Action::OpenThisPc => false,
    }
}

fn risky_name(name: &str) -> bool {
    let words = words(name);
    // Single spaces between the words, so punctuation cannot split a phrase.
    let name = words.join(" ");
    NAME_PHRASES.iter().any(|phrase| name.contains(phrase))
        || WHOLE_NAMES.contains(&name.as_str())
        || words.iter().any(|word| NAME_WORDS.contains(&word.as_str()))
}

/// Judged by the file name only, not the folders it is in.
fn risky_target(target: &Path) -> bool {
    let Some(file) = target.file_name() else {
        return false;
    };
    let file = file.to_string_lossy().to_lowercase();
    // Windows ignores trailing dots and spaces, so "cmd.exe." is still cmd.exe.
    let file = file.trim_end_matches(['.', ' ']);
    let (stem, extension) = file.rsplit_once('.').unwrap_or((file, ""));
    TARGET_FILES.contains(&file)
        || TARGET_EXTENSIONS.contains(&extension)
        || TARGET_PARTS.iter().any(|part| stem.contains(part))
}
