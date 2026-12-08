//! Matching installed apps by name, and which of them need a Yes.

use std::path::PathBuf;
use std::sync::Arc;

use contracts::{Action, InstalledApp, Intent};
use safety::{needs_confirmation, validate, SafetyConfig, SafetyError};

fn app(name: &str) -> InstalledApp {
    InstalledApp {
        name: name.into(),
        id: name.into(),
        target: None,
    }
}

/// The built-in apps and sites plus these installed apps.
fn cfg_with(names: &[&str]) -> SafetyConfig {
    SafetyConfig {
        installed: Arc::new(names.iter().map(|name| app(name)).collect()),
        ..SafetyConfig::default_windows()
    }
}

fn open(name: &str, cfg: &SafetyConfig) -> Result<Action, SafetyError> {
    validate(&Intent::OpenApp { name: name.into() }, cfg)
}

fn installed_name(asked: &str, names: &[&str]) -> String {
    match open(asked, &cfg_with(names)) {
        Ok(Action::LaunchInstalled { name, .. }) => name,
        other => panic!("{asked}: {other:?}"),
    }
}

fn is_unknown(asked: &str, names: &[&str]) -> bool {
    matches!(
        open(asked, &cfg_with(names)),
        Err(SafetyError::UnknownApp(_))
    )
}

fn error(asked: &str, names: &[&str]) -> String {
    open(asked, &cfg_with(names)).unwrap_err().to_string()
}

fn installed(name: &str, target: Option<&str>) -> Action {
    Action::LaunchInstalled {
        id: name.into(),
        name: name.into(),
        target: target.map(PathBuf::from),
    }
}

#[test]
fn no_installed_apps_by_default() {
    assert!(SafetyConfig::default().installed.is_empty());
    assert!(SafetyConfig::default_windows().installed.is_empty());
}

#[test]
fn settings_and_built_in_apps_then_sites_come_first() {
    let mut cfg = cfg_with(&["Notepad", "GitHub", "Spotify"]);
    assert!(matches!(
        open("notepad", &cfg),
        Ok(Action::LaunchApp { .. })
    ));
    assert!(matches!(open("github", &cfg), Ok(Action::OpenUrl { .. })));
    cfg.apps.insert("spotify".into(), PathBuf::from("s.exe"));
    assert_eq!(
        open("spotify", &cfg),
        Ok(Action::LaunchApp {
            exe: PathBuf::from("s.exe")
        })
    );
}

#[test]
fn the_action_carries_the_listed_id_name_and_target() {
    let cfg = SafetyConfig {
        installed: Arc::new(vec![InstalledApp {
            name: "Google Chrome".into(),
            id: "Chrome.Id".into(),
            target: Some(PathBuf::from(r"C:\Apps\chrome.exe")),
        }]),
        ..SafetyConfig::default()
    };
    assert_eq!(
        open("  CHROME ", &cfg),
        Ok(Action::LaunchInstalled {
            id: "Chrome.Id".into(),
            name: "Google Chrome".into(),
            target: Some(PathBuf::from(r"C:\Apps\chrome.exe")),
        })
    );
}

#[test]
fn an_exact_name_wins_over_a_longer_one() {
    assert_eq!(installed_name("word", &["Word Viewer", "Word"]), "Word");
}

#[test]
fn every_asked_word_must_be_a_whole_word_of_the_name() {
    assert_eq!(
        installed_name("chrome", &["Google Chrome"]),
        "Google Chrome"
    );
    assert_eq!(
        installed_name("code visual", &["Visual Studio Code", "Visual Studio"]),
        "Visual Studio Code"
    );
    assert_eq!(installed_name("zip", &["7-Zip"]), "7-Zip");
    assert!(is_unknown("note", &["Sticky Notes"]));
    assert!(is_unknown("google maps", &["Google Chrome"]));
}

#[test]
fn a_request_with_no_words_matches_nothing() {
    for asked in ["", "   ", "-", "..."] {
        assert!(is_unknown(asked, &["Paint"]), "{asked:?}");
    }
}

#[test]
fn a_path_is_only_a_name_to_look_up() {
    assert!(is_unknown(r"c:\windows\system32\cmd.exe", &["Paint"]));
    assert!(is_unknown("paint /x", &["Paint"]));
}

#[test]
fn several_matches_open_nothing_and_name_at_most_five_sorted() {
    let six = [
        "Studio F", "studio B", "Studio E", "Studio A", "Studio D", "Studio C",
    ];
    assert_eq!(
        error("studio", &six),
        "Several apps match: Studio A, studio B, Studio C, Studio D, Studio E. Say the full name."
    );
    assert!(matches!(
        open("studio", &cfg_with(&six)),
        Err(SafetyError::AmbiguousApp(_))
    ));
}

#[test]
fn the_same_name_twice_is_one_app() {
    assert_eq!(installed_name("paint", &["Paint", "Paint"]), "Paint");
    assert_eq!(installed_name("paint", &["Paint", "PAINT"]), "Paint");
    assert_eq!(
        installed_name("chrome", &["Google Chrome", "Google Chrome"]),
        "Google Chrome"
    );
}

#[test]
fn system_tools_and_installers_by_name_need_a_yes() {
    for name in [
        "Command Prompt",
        "Windows PowerShell",
        "Terminal",
        "Git Bash",
        "Registry Editor",
        "Task Manager",
        "Task Scheduler",
        "Services",
        "Disk Management",
        "Computer Management",
        "Event Viewer",
        "System Configuration",
        "Run",
        "Uninstall Foo",
        "Foo Setup",
        "Foo Installer",
        "Install Foo",
        "Foo Uninstaller",
        "Developer Shell",
        "Command-Prompt",
    ] {
        assert!(needs_confirmation(&installed(name, None)), "{name}");
    }
}

#[test]
fn system_tools_and_installers_by_target_need_a_yes() {
    for target in [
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
        "x.msc",
        "x.cpl",
        "x.bat",
        "x.cmd",
        "x.ps1",
        "x.vbs",
        "x.reg",
        "unins000.exe",
        "uninstall.exe",
        "setup.exe",
        r"C:\Windows\System32\CMD.EXE",
        r"C:\Apps\FooSetup.exe",
        r"C:\Apps\foo-installer.exe",
        "cmd.exe. ",
    ] {
        assert!(
            needs_confirmation(&installed("Friendly Name", Some(target))),
            "{target}"
        );
    }
}

#[test]
fn ordinary_apps_do_not_need_a_yes() {
    for name in [
        "Google Chrome",
        "Calculator",
        "Settings",
        "Word",
        "Spotify",
        "Runner",
        "Remote Desktop Services Client",
    ] {
        assert!(!needs_confirmation(&installed(name, None)), "{name}");
    }
    // Only the file itself counts, not the folders it is in.
    let target = r"C:\Setup\cmd.exe.files\chrome.exe";
    assert!(!needs_confirmation(&installed("Chrome", Some(target))));
}

#[test]
fn everything_that_is_not_an_installed_app_runs_at_once() {
    for action in [
        Action::LaunchApp {
            exe: PathBuf::from("cmd.exe"),
        },
        Action::OpenPath {
            path: PathBuf::from(r"C:\setup"),
        },
        Action::OpenUrl {
            url: "https://example.com/setup".into(),
        },
        Action::OpenThisPc,
    ] {
        assert!(!needs_confirmation(&action), "{action:?}");
    }
}
