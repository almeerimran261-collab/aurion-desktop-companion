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
    "command line",
    "command palette",
    "subsystem for linux",
    "control panel",
    "quick assist",
    "remote desktop",
    "oracle linux",
    "arch linux",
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
    "installation",
    "cmd",
    "wsl",
    "ubuntu",
    "debian",
    "kali",
    "fedora",
    "opensuse",
    "python",
    "node",
];

/// Programs (shells, interpreters, system tools) that need a Yes whatever the entry is called.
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
    "git-bash.exe",
    "git-cmd.exe",
    "powershell_ise.exe",
    "wscript.exe",
    "cscript.exe",
    "mintty.exe",
    "msys2.exe",
    "mingw64.exe",
    "ucrt64.exe",
    "clang64.exe",
    "clangarm64.exe",
    "mysql.exe",
    "python.exe",
    "pythonw.exe",
    "py.exe",
    "node.exe",
    "msiexec.exe",
    "mshta.exe",
    "rundll32.exe",
    "control.exe",
    "recoverydrive.exe",
    "cleanmgr.exe",
    "dfrgui.exe",
    "iscsicpl.exe",
    "odbcad32.exe",
    "mdsched.exe",
    "appverif.exe",
    "perfmon.exe",
    "conhost.exe",
    "regsvr32.exe",
    "forfiles.exe",
    "msbuild.exe",
    "schtasks.exe",
    "reg.exe",
    "sc.exe",
    "wmic.exe",
    "ssh.exe",
    "mstsc.exe",
    "quickassist.exe",
];

/// Programs that need a Yes when the entry passes them arguments of its own: Explorer can
/// open anything it is given, so only a plain File Explorer runs at once.
const TARGET_FILES_WITH_ARGUMENTS: &[&str] = &["explorer.exe"];

/// Consoles, control panel items and scripts.
const TARGET_EXTENSIONS: &[&str] = &[
    "msc", "cpl", "bat", "cmd", "ps1", "vbs", "reg", "hta", "js", "jse", "wsf", "wsh", "py", "pyw",
    "jar",
];

/// A target file name containing one of these is an installer or uninstaller
/// ("unins000.exe", "FooSetup.exe").
const TARGET_PARTS: &[&str] = &["unins", "install", "setup"];

/// Whether the user must say Yes before `action` runs. Only installed apps can need it:
/// the other actions are limited by `validate`, or were chosen by the user in Settings.
pub fn needs_confirmation(action: &Action) -> bool {
    match action {
        Action::LaunchInstalled {
            id,
            name,
            target,
            has_arguments,
        } => {
            let risky = |file: &Path| risky_target(file, *has_arguments);
            risky_name(name)
                || target.as_deref().is_some_and(risky)
                // A backstop for when the target could not be read: many ids are paths,
                // such as "{GUID}\cmd.exe".
                || (id.contains(['\\', '/']) && risky(Path::new(id)))
        }
        Action::LaunchApp { .. }
        | Action::OpenPath { .. }
        | Action::OpenUrl { .. }
        | Action::OpenThisPc
        | Action::ShowVisualizer { .. } => false,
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
fn risky_target(target: &Path, has_arguments: bool) -> bool {
    let Some(file) = target.file_name() else {
        return false;
    };
    let file = file.to_string_lossy().to_lowercase();
    // Windows ignores trailing dots and spaces, so "cmd.exe." is still cmd.exe.
    let file = file.trim_end_matches(['.', ' ']);
    let (stem, extension) = file.rsplit_once('.').unwrap_or((file, ""));
    TARGET_FILES.contains(&file)
        || (has_arguments && TARGET_FILES_WITH_ARGUMENTS.contains(&file))
        || TARGET_EXTENSIONS.contains(&extension)
        || TARGET_PARTS.iter().any(|part| stem.contains(part))
}
