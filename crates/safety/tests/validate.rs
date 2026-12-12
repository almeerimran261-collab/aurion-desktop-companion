use std::fs;

use contracts::{Action, Intent};
use safety::{validate, SafetyConfig, SafetyError};

fn cfg() -> SafetyConfig {
    SafetyConfig::default_windows()
}

fn open_site(target: &str) -> Result<Action, SafetyError> {
    validate(
        &Intent::OpenSite {
            target: target.into(),
        },
        &cfg(),
    )
}

fn open_file(path: &str) -> Result<Action, SafetyError> {
    validate(&Intent::OpenFile { path: path.into() }, &cfg())
}

fn open_folder(path: &str) -> Result<Action, SafetyError> {
    validate(&Intent::OpenFolder { path: path.into() }, &cfg())
}

fn url_of(result: Result<Action, SafetyError>) -> String {
    match result {
        Ok(Action::OpenUrl { url }) => url,
        other => panic!("expected OpenUrl, got {other:?}"),
    }
}

#[test]
fn known_app_resolves_to_launch_action() {
    let action = validate(
        &Intent::OpenApp {
            name: "Notepad".into(),
        },
        &cfg(),
    )
    .unwrap();
    match action {
        Action::LaunchApp { exe } => {
            assert!(exe
                .to_string_lossy()
                .to_lowercase()
                .ends_with("notepad.exe"))
        }
        other => panic!("expected LaunchApp, got {other:?}"),
    }
}

#[test]
fn unknown_app_is_rejected() {
    let err = validate(
        &Intent::OpenApp {
            name: "definitely-not-installed".into(),
        },
        &cfg(),
    )
    .unwrap_err();
    assert!(matches!(err, SafetyError::UnknownApp(_)));
    assert!(err.to_string().contains("definitely-not-installed"));
}

#[test]
fn app_name_falls_back_to_site_alias() {
    let action = validate(
        &Intent::OpenApp {
            name: "github".into(),
        },
        &cfg(),
    )
    .unwrap();
    assert_eq!(
        action,
        Action::OpenUrl {
            url: "https://github.com".into()
        }
    );
}

#[test]
fn site_alias_resolves_to_https_url() {
    assert_eq!(url_of(open_site("youtube")), "https://www.youtube.com");
}

#[test]
fn bare_domain_becomes_https() {
    assert_eq!(url_of(open_site("example.org")), "https://example.org");
}

#[test]
fn rejects_javascript_file_and_data_urls() {
    for bad in [
        "javascript:alert(1)",
        "file:///C:/Windows/System32/cmd.exe",
        "data:text/html,<script>alert(1)</script>",
        "ftp://example.org",
    ] {
        assert!(
            matches!(open_site(bad), Err(SafetyError::BadUrl(_))),
            "should reject {bad}"
        );
    }
}

#[test]
fn rejects_userinfo_url_trick() {
    assert!(matches!(
        open_site("https://github.com@evil.com"),
        Err(SafetyError::BadUrl(_))
    ));
}

#[test]
fn uppercase_scheme_is_accepted_as_https() {
    assert_eq!(
        url_of(open_site("HTTPS://example.org")),
        "https://example.org"
    );
}

#[test]
fn rejects_urls_with_whitespace() {
    assert!(matches!(
        open_site("example.org evil.com"),
        Err(SafetyError::BadUrl(_))
    ));
}

#[test]
fn rejects_executable_and_script_files() {
    let dir = tempfile::tempdir().unwrap();
    for ext in [
        "exe", "bat", "cmd", "com", "ps1", "vbs", "js", "msi", "scr", "lnk", "EXE",
    ] {
        let path = dir.path().join(format!("thing.{ext}"));
        fs::write(&path, b"x").unwrap();
        let result = open_file(path.to_str().unwrap());
        assert!(
            matches!(result, Err(SafetyError::BlockedExtension(_))),
            "should block .{ext}, got {result:?}"
        );
    }
}

#[test]
fn rejects_executable_even_with_trailing_dot_or_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("setup.exe.");
    assert!(matches!(
        open_file(missing.to_str().unwrap()),
        Err(SafetyError::BlockedExtension(_))
    ));
}

#[test]
fn rejects_alternate_data_stream_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = format!("{}\\notes.txt:evil.exe", dir.path().display());
    assert!(matches!(open_file(&path), Err(SafetyError::BadPath(_))));
}

#[test]
fn ordinary_file_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    fs::write(&path, b"hello").unwrap();
    assert!(matches!(
        open_file(path.to_str().unwrap()),
        Ok(Action::OpenPath { .. })
    ));
}

#[test]
fn existing_folder_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        open_folder(dir.path().to_str().unwrap()),
        Ok(Action::OpenPath { .. })
    ));
}

#[test]
fn nonexistent_folder_is_rejected_with_message() {
    let err = open_folder("D:\\this\\folder\\does\\not\\exist").unwrap_err();
    assert!(matches!(err, SafetyError::BadPath(_)));
    assert!(err.to_string().to_lowercase().contains("exist"));
}

#[test]
fn folder_intent_rejects_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    fs::write(&path, b"hello").unwrap();
    assert!(matches!(
        open_folder(path.to_str().unwrap()),
        Err(SafetyError::BadPath(_))
    ));
}

#[test]
fn relative_and_dotdot_paths_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let dotdot = format!("{}\\..", dir.path().display());
    for bad in ["downloads", ".\\work", "..\\work", dotdot.as_str()] {
        assert!(
            matches!(open_folder(bad), Err(SafetyError::BadPath(_))),
            "should reject {bad}"
        );
    }
}

#[test]
fn unc_path_rejected() {
    for bad in ["\\\\server\\share", "\\\\?\\C:\\Windows", "//server/share"] {
        assert!(
            matches!(open_folder(bad), Err(SafetyError::BadPath(_))),
            "should reject {bad}"
        );
    }
}

#[test]
fn quoted_and_trailing_space_path_is_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let quoted = format!("  \"{}\"  ", dir.path().display());
    assert!(matches!(open_folder(&quoted), Ok(Action::OpenPath { .. })));
}

#[test]
fn cancel_and_unknown_are_unsupported() {
    assert!(matches!(
        validate(&Intent::Cancel, &cfg()),
        Err(SafetyError::Unsupported)
    ));
    assert!(matches!(
        validate(&Intent::Unknown { raw: "hi".into() }, &cfg()),
        Err(SafetyError::Unsupported)
    ));
}

#[test]
fn this_pc_needs_no_path() {
    assert_eq!(
        validate(&Intent::OpenThisPc, &SafetyConfig::default()),
        Ok(Action::OpenThisPc)
    );
}

#[test]
fn a_visualizer_request_becomes_the_same_view() {
    use contracts::VisualizerView;
    for view in [
        VisualizerView::Bubble,
        VisualizerView::Selection,
        VisualizerView::Insertion,
        VisualizerView::LinkedList,
    ] {
        assert_eq!(
            validate(&Intent::ShowVisualizer { view }, &SafetyConfig::default()),
            Ok(Action::ShowVisualizer { view })
        );
    }
}

#[test]
fn the_system_drive_root_is_a_folder() {
    let path = format!("{}\\", std::env::var("SystemDrive").unwrap());
    assert!(matches!(
        validate(&Intent::OpenFolder { path }, &SafetyConfig::default()),
        Ok(Action::OpenPath { .. })
    ));
}

#[test]
fn rejects_every_file_type_that_windows_would_run_or_install() {
    let dir = tempfile::tempdir().unwrap();
    for ext in [
        "vbe",
        "jse",
        "wsh",
        "msc",
        "url",
        "appref-ms",
        "application",
        "chm",
        "scf",
        "settingcontent-ms",
        "appinstaller",
        "msix",
        "inf",
        "iso",
        "msp",
        "mst",
        "diagcab",
        "xbap",
        "gadget",
        "ps1xml",
        "psm1",
        "psd1",
        "ws",
        "sct",
        "xll",
        "website",
        "py",
        "html",
        "svg",
        "dll",
        "sys",
        "MSC",
    ] {
        let path = dir.path().join(format!("thing.{ext}"));
        fs::write(&path, b"x").unwrap();
        let result = open_file(path.to_str().unwrap());
        assert!(
            matches!(result, Err(SafetyError::BlockedExtension(_))),
            "should block .{ext}, got {result:?}"
        );
    }
}

#[test]
fn rejects_files_without_an_extension() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("README");
    fs::write(&path, b"x").unwrap();
    assert!(matches!(
        open_file(path.to_str().unwrap()),
        Err(SafetyError::BlockedExtension(_))
    ));
}

#[test]
fn allows_common_document_and_media_types() {
    let dir = tempfile::tempdir().unwrap();
    for ext in [
        "txt", "md", "pdf", "docx", "xlsx", "pptx", "csv", "png", "jpg", "mp3", "mp4", "json",
        "PDF",
    ] {
        let path = dir.path().join(format!("thing.{ext}"));
        fs::write(&path, b"x").unwrap();
        let result = open_file(path.to_str().unwrap());
        assert!(
            matches!(result, Ok(Action::OpenPath { .. })),
            "should allow .{ext}, got {result:?}"
        );
    }
}
