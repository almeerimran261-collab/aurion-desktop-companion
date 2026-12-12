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
        has_arguments: false,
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
        has_arguments: false,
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
            has_arguments: true,
        }]),
        ..SafetyConfig::default()
    };
    assert_eq!(
        open("  CHROME ", &cfg),
        Ok(Action::LaunchInstalled {
            id: "Chrome.Id".into(),
            name: "Google Chrome".into(),
            target: Some(PathBuf::from(r"C:\Apps\chrome.exe")),
            has_arguments: true,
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
        Err(SafetyError::AmbiguousApp { count: 6, .. })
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
        Action::ShowVisualizer {
            view: contracts::VisualizerView::Bubble,
        },
        Action::ShowVisualizer {
            view: contracts::VisualizerView::LinkedList,
        },
    ] {
        assert!(!needs_confirmation(&action), "{action:?}");
    }
}

fn entry(name: &str, id: &str, target: Option<&str>) -> Action {
    Action::LaunchInstalled {
        id: id.into(),
        name: name.into(),
        target: target.map(PathBuf::from),
        has_arguments: false,
    }
}

fn with_arguments(name: &str, id: &str, target: Option<&str>) -> Action {
    Action::LaunchInstalled {
        id: id.into(),
        name: name.into(),
        target: target.map(PathBuf::from),
        has_arguments: true,
    }
}

#[test]
fn real_shells_and_tools_by_name_need_a_yes() {
    for name in [
        "Git CMD",
        "MySQL 8.0 Command Line Client",
        "Command Palette",
        "Ubuntu",
        "Debian",
        "Kali Linux",
        "WSL Settings",
        "Windows Subsystem for Linux",
        "Windows Installation Assistant",
    ] {
        assert!(needs_confirmation(&installed(name, None)), "{name}");
    }
}

#[test]
fn real_shells_and_tools_by_target_need_a_yes() {
    for (name, target) in [
        ("MSYS2 MINGW64", "mingw64.exe"),
        ("Python 3.12 (64-bit)", "python.exe"),
        ("IDLE", "pythonw.exe"),
        ("Node.js", "node.exe"),
        ("Recovery Drive", "recoverydrive.exe"),
        ("Disk Cleanup", "cleanmgr.exe"),
        ("Resource Monitor", "perfmon.exe"),
    ] {
        assert!(needs_confirmation(&installed(name, Some(target))), "{name}");
    }
    for target in [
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
        "x.hta",
    ] {
        assert!(
            needs_confirmation(&installed("Friendly Name", Some(target))),
            "{target}"
        );
    }
}

#[test]
fn an_id_that_is_a_path_is_judged_like_a_target() {
    let system32 = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}";
    for file in ["cmd.exe", "perfmon.exe", "x.msc", "unins000.exe"] {
        let id = format!(r"{system32}\{file}");
        assert!(
            needs_confirmation(&entry("Friendly Name", &id, None)),
            "{id}"
        );
        // Also when the target says something harmless.
        let action = entry("Friendly Name", &id, Some("notepad.exe"));
        assert!(needs_confirmation(&action), "{id}");
    }
    let ordinary = format!(r"{system32}\notepad.exe");
    assert!(!needs_confirmation(&entry("Editor", &ordinary, None)));
    // An id that is not a path is not read as a file name.
    for id in ["Contoso.Setup_8wekyb3d8bbwe!App", "Chrome"] {
        assert!(
            !needs_confirmation(&entry("Friendly Name", id, None)),
            "{id}"
        );
    }
}

#[test]
fn everyday_apps_with_their_targets_still_run_at_once() {
    for (name, id, target) in [
        (
            "Google Chrome",
            "Chrome",
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        ),
        (
            "Calculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            None,
        ),
        (
            "Settings",
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            None,
        ),
        (
            "Word",
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\Microsoft Office\root\Office16\WINWORD.EXE",
            None,
        ),
        ("Spotify", "Spotify", Some("Spotify.exe")),
    ] {
        assert!(!needs_confirmation(&entry(name, id, target)), "{name}");
    }
}

#[test]
fn stray_spaces_do_not_defeat_an_exact_name() {
    for listed in ["Foo  Bar", "Foo Bar ", " Foo\tBar"] {
        assert_eq!(
            installed_name("foo bar", &["Foo Bar Viewer", listed]),
            listed,
            "{listed:?}"
        );
    }
    assert_eq!(
        installed_name(" foo   bar ", &["Foo Bar Viewer", "Foo Bar"]),
        "Foo Bar"
    );
    // The same name apart from spacing is one app.
    assert_eq!(installed_name("bar", &["Foo Bar", "Foo  Bar "]), "Foo Bar");
}

#[test]
fn ambiguous_names_are_listed_without_stray_spaces() {
    assert_eq!(
        error("studio", &["Studio  B ", " Studio A"]),
        "Several apps match: Studio A, Studio B. Say the full name."
    );
}

#[test]
fn explorer_with_its_own_arguments_needs_a_yes() {
    let explorer = r"C:\Windows\explorer.exe";
    assert!(needs_confirmation(&with_arguments(
        "Windows Software Development Kit",
        "Microsoft.AutoGenerated.{3B6E7DF3-19A3-70DB-96F6-86E65A17E61C}",
        Some(explorer),
    )));
    assert!(needs_confirmation(&with_arguments(
        "Friendly Name",
        "Friendly Name",
        Some("EXPLORER.EXE"),
    )));
    // A path-like id is judged the same way when the target could not be read.
    assert!(needs_confirmation(&with_arguments(
        "Friendly Name",
        r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\explorer.exe",
        None,
    )));
}

#[test]
fn explorer_without_arguments_runs_at_once() {
    assert!(!needs_confirmation(&entry(
        "File Explorer",
        "Microsoft.Windows.Explorer",
        Some("::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}"),
    )));
    assert!(!needs_confirmation(&entry(
        "Explorer",
        "Explorer",
        Some(r"C:\Windows\explorer.exe"),
    )));
    // Arguments alone do not make an ordinary app need a Yes.
    assert!(!needs_confirmation(&with_arguments(
        "Google Chrome",
        "Chrome",
        Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
    )));
}

#[test]
fn remote_control_and_system_tools_by_target_need_a_yes() {
    for target in [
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
        r"C:\Windows\System32\MSTSC.EXE",
    ] {
        assert!(
            needs_confirmation(&installed("Friendly Name", Some(target))),
            "{target}"
        );
    }
}

#[test]
fn control_panel_quick_assist_and_remote_desktop_by_name_need_a_yes() {
    for name in [
        "Control Panel",
        "Quick Assist",
        "Remote Desktop Connection",
        "Remote Desktop Services Client",
        "quick-assist",
    ] {
        assert!(needs_confirmation(&installed(name, None)), "{name}");
    }
    assert!(!needs_confirmation(&installed("Settings", None)));
}

#[test]
fn interpreters_and_linux_distributions_without_a_target_need_a_yes() {
    for name in [
        "Python 3.12",
        "Node.js",
        "Fedora Linux",
        "openSUSE Tumbleweed",
        "Oracle Linux 9",
        "Arch Linux",
    ] {
        let id = "Contoso.App_8wekyb3d8bbwe!App";
        assert!(needs_confirmation(&entry(name, id, None)), "{name}");
    }
}

#[test]
fn shortcuts_to_scripts_need_a_yes() {
    for file in [
        "x.js", "x.jse", "x.wsf", "x.wsh", "x.py", "x.pyw", "x.jar", "X.JS",
    ] {
        let target = format!(r"C:\Tools\{file}");
        assert!(
            needs_confirmation(&installed("Friendly Name", Some(&target))),
            "{file}"
        );
        // A path-like id is judged the same way when the target could not be read.
        let id = format!(r"{{6D809377-6AF0-444B-8957-A3773F02200E}}\{file}");
        assert!(
            needs_confirmation(&entry("Friendly Name", &id, None)),
            "{id}"
        );
    }
}
