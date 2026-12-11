use std::fs;
use std::path::{Path, PathBuf};

use contracts::{AppEntry, SiteEntry, UserSettings, DEFAULT_SHORTCUT};
use settings::{build_config, load, save, validate};
use tempfile::TempDir;

fn exe_in(dir: &TempDir, name: &str) -> String {
    let path = dir.path().join(name);
    fs::write(&path, b"MZ").unwrap();
    path.to_string_lossy().into_owned()
}

fn app(name: &str, path: &str) -> AppEntry {
    AppEntry {
        name: name.into(),
        path: path.into(),
    }
}

fn site(name: &str, url: &str) -> SiteEntry {
    SiteEntry {
        name: name.into(),
        url: url.into(),
    }
}

fn with_app(a: AppEntry) -> UserSettings {
    UserSettings {
        apps: vec![a],
        ..UserSettings::default()
    }
}

fn with_site(s: SiteEntry) -> UserSettings {
    UserSettings {
        sites: vec![s],
        ..UserSettings::default()
    }
}

fn with_shortcut(s: &str) -> UserSettings {
    UserSettings {
        shortcut: s.into(),
        ..UserSettings::default()
    }
}

fn settings_path(dir: &TempDir) -> PathBuf {
    dir.path().join("settings.json")
}

fn bad_copy(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.bad", path.display()))
}

// ---------- load ----------

#[test]
fn missing_file_loads_defaults_without_warning() {
    let dir = TempDir::new().unwrap();
    let snap = load(&settings_path(&dir));
    assert_eq!(snap.settings, UserSettings::default());
    assert_eq!(snap.warning, None);
}

#[test]
fn corrupt_file_loads_defaults_warns_and_keeps_bad_copy() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(&path, b"{ this is not json").unwrap();
    let snap = load(&path);
    assert_eq!(snap.settings, UserSettings::default());
    assert!(snap.warning.is_some());
    assert_eq!(fs::read(bad_copy(&path)).unwrap(), b"{ this is not json");
}

#[test]
fn oversized_file_is_treated_as_corrupt() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(&path, vec![b' '; 300 * 1024]).unwrap();
    let snap = load(&path);
    assert_eq!(snap.settings, UserSettings::default());
    assert!(snap.warning.is_some());
    assert!(bad_copy(&path).exists());
}

#[test]
fn empty_file_is_treated_as_corrupt() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(&path, b"").unwrap();
    let snap = load(&path);
    assert_eq!(snap.settings, UserSettings::default());
    assert!(snap.warning.is_some());
}

#[test]
fn file_that_parses_but_is_invalid_is_treated_as_corrupt() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(&path, br#"{"shortcut":"Space"}"#).unwrap();
    let snap = load(&path);
    assert_eq!(snap.settings.shortcut, DEFAULT_SHORTCUT);
    assert!(snap.warning.is_some());
    assert!(bad_copy(&path).exists());
}

// ---------- save ----------

#[test]
fn save_then_load_round_trips() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let exe = exe_in(&dir, "tool.exe");
    let s = UserSettings {
        shortcut: "Ctrl+Shift+K".into(),
        apps: vec![app("tool", &exe)],
        sites: vec![site("docs", "https://docs.rs")],
        ..UserSettings::default()
    };
    save(&path, &s).unwrap();
    let snap = load(&path);
    assert_eq!(snap.settings, s);
    assert_eq!(snap.warning, None);
}

#[test]
fn save_creates_missing_parent_directory() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("nested").join("settings.json");
    save(&path, &UserSettings::default()).unwrap();
    assert!(path.exists());
}

#[test]
fn save_rejects_invalid_and_leaves_existing_file_untouched() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    save(&path, &UserSettings::default()).unwrap();
    let before = fs::read(&path).unwrap();
    let err = save(&path, &with_shortcut("Space")).unwrap_err();
    assert!(!err.to_string().is_empty());
    assert_eq!(fs::read(&path).unwrap(), before);
}

// ---------- shortcut ----------

#[test]
fn shortcut_without_modifier_rejected() {
    assert!(validate(&with_shortcut("Space")).is_err());
}

#[test]
fn shortcut_with_two_keys_rejected() {
    assert!(validate(&with_shortcut("Ctrl+A+B")).is_err());
}

#[test]
fn shortcut_empty_part_rejected() {
    assert!(validate(&with_shortcut("Ctrl++A")).is_err());
    assert!(validate(&with_shortcut("")).is_err());
    assert!(validate(&with_shortcut("Ctrl+")).is_err());
}

#[test]
fn shortcut_only_modifiers_rejected() {
    assert!(validate(&with_shortcut("Ctrl+Alt")).is_err());
}

#[test]
fn shortcut_ctrl_alt_space_accepted() {
    assert!(validate(&with_shortcut("Ctrl+Alt+Space")).is_ok());
    assert!(validate(&with_shortcut("ctrl+shift+k")).is_ok());
}

// ---------- push to talk ----------

fn with_push_to_talk(s: &str) -> UserSettings {
    UserSettings {
        push_to_talk: s.into(),
        ..UserSettings::default()
    }
}

#[test]
fn push_to_talk_must_be_a_valid_shortcut() {
    assert!(validate(&with_push_to_talk("Ctrl+Alt+V")).is_ok());
    assert!(validate(&with_push_to_talk("V")).is_err());
    assert!(validate(&with_push_to_talk("")).is_err());
    assert!(validate(&with_push_to_talk("Ctrl+Alt")).is_err());
}

#[test]
fn push_to_talk_must_differ_from_summon_shortcut() {
    assert!(validate(&with_push_to_talk(DEFAULT_SHORTCUT)).is_err());
}

#[test]
fn push_to_talk_with_different_case_and_spaces_still_counts_as_same() {
    let s = UserSettings {
        shortcut: "Ctrl+Alt+A".into(),
        push_to_talk: "ctrl + alt + a".into(),
        ..UserSettings::default()
    };
    assert!(validate(&s).is_err());
}

#[test]
fn voice_fields_survive_save_and_load() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let s = UserSettings {
        push_to_talk: " Ctrl+Shift+V ".into(),
        speak_replies: false,
        start_with_windows: true,
        ..UserSettings::default()
    };
    save(&path, &s).unwrap();
    let loaded = load(&path).settings;
    assert_eq!(loaded.push_to_talk, "Ctrl+Shift+V");
    assert!(!loaded.speak_replies);
    assert!(loaded.start_with_windows);
}

// ---------- apps ----------

#[test]
fn app_with_relative_path_rejected() {
    assert!(validate(&with_app(app("tool", "tool.exe"))).is_err());
}

#[test]
fn app_with_unc_path_rejected() {
    assert!(validate(&with_app(app("tool", r"\\server\share\tool.exe"))).is_err());
}

#[test]
fn app_pointing_at_missing_file_rejected() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("nope.exe").to_string_lossy().into_owned();
    assert!(validate(&with_app(app("tool", &missing))).is_err());
}

#[test]
fn app_pointing_at_folder_rejected() {
    let dir = TempDir::new().unwrap();
    let folder = dir.path().join("dir.exe");
    fs::create_dir(&folder).unwrap();
    assert!(validate(&with_app(app("tool", &folder.to_string_lossy()))).is_err());
}

#[test]
fn app_with_non_exe_extension_rejected() {
    let dir = TempDir::new().unwrap();
    for name in ["script.bat", "doc.txt", "link.lnk", "noext"] {
        let p = exe_in(&dir, name);
        assert!(validate(&with_app(app("tool", &p))).is_err(), "{name}");
    }
}

#[test]
fn app_with_uppercase_exe_extension_accepted() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "TOOL.EXE");
    assert!(validate(&with_app(app("tool", &p))).is_ok());
}

// ---------- names ----------

#[test]
fn duplicate_names_rejected_case_insensitively() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "a.exe");
    let s = UserSettings {
        apps: vec![app("Tool", &p), app("tool", &p)],
        ..UserSettings::default()
    };
    assert!(validate(&s).is_err());
    let s = UserSettings {
        sites: vec![
            site("Docs", "https://docs.rs"),
            site("docs", "https://docs.rs"),
        ],
        ..UserSettings::default()
    };
    assert!(validate(&s).is_err());
}

#[test]
fn name_with_slash_rejected() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "a.exe");
    assert!(validate(&with_app(app("a/b", &p))).is_err());
    assert!(validate(&with_app(app("a\\b", &p))).is_err());
}

#[test]
fn empty_or_blank_or_too_long_name_rejected() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "a.exe");
    assert!(validate(&with_app(app("", &p))).is_err());
    assert!(validate(&with_app(app("   ", &p))).is_err());
    assert!(validate(&with_app(app(&"x".repeat(41), &p))).is_err());
}

#[test]
fn too_many_entries_rejected() {
    let sites: Vec<SiteEntry> = (0..51)
        .map(|i| site(&format!("s{i}"), "https://docs.rs"))
        .collect();
    let s = UserSettings {
        sites,
        ..UserSettings::default()
    };
    assert!(validate(&s).is_err());
}

// ---------- sites ----------

#[test]
fn site_with_javascript_scheme_rejected() {
    assert!(validate(&with_site(site("x", "javascript:alert(1)"))).is_err());
}

#[test]
fn site_with_file_scheme_rejected() {
    assert!(validate(&with_site(site("x", "file:///C:/Windows/notepad.exe"))).is_err());
}

#[test]
fn site_with_userinfo_rejected() {
    assert!(validate(&with_site(site("x", "https://good.com@evil.com/"))).is_err());
}

#[test]
fn site_with_space_rejected() {
    assert!(validate(&with_site(site("x", "https://exa mple.com"))).is_err());
}

#[test]
fn site_without_scheme_rejected() {
    assert!(validate(&with_site(site("x", "docs.rs"))).is_err());
}

#[test]
fn site_https_accepted() {
    assert!(validate(&with_site(site("docs", "https://docs.rs/std"))).is_ok());
}

// ---------- build_config ----------

#[test]
fn build_config_keeps_defaults_and_adds_user_entries() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "tool.exe");
    let s = UserSettings {
        apps: vec![app("tool", &p)],
        sites: vec![site("docs", "https://docs.rs")],
        ..UserSettings::default()
    };
    let cfg = build_config(&s);
    assert!(cfg.apps.contains_key("notepad"));
    assert!(cfg.sites.contains_key("github"));
    assert_eq!(cfg.apps.get("tool"), Some(&PathBuf::from(&p)));
    assert_eq!(
        cfg.sites.get("docs").map(String::as_str),
        Some("https://docs.rs")
    );
}

#[test]
fn user_entry_overrides_default_with_same_name() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "mynotepad.exe");
    let cfg = build_config(&with_app(app("notepad", &p)));
    assert_eq!(cfg.apps.get("notepad"), Some(&PathBuf::from(&p)));
}

#[test]
fn build_config_lowercases_and_trims_names() {
    let dir = TempDir::new().unwrap();
    let p = exe_in(&dir, "tool.exe");
    let cfg = build_config(&with_app(app("  MyTool ", &p)));
    assert!(cfg.apps.contains_key("mytool"));
}

// ---------- final review fixes ----------

#[test]
fn stale_app_path_at_load_does_not_wipe_the_other_settings() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let exe = exe_in(&dir, "portable.exe");
    let s = UserSettings {
        shortcut: "Ctrl+Shift+K".into(),
        apps: vec![app("portable", &exe)],
        sites: vec![site("docs", "https://docs.rs")],
        ..UserSettings::default()
    };
    save(&path, &s).unwrap();
    fs::remove_file(&exe).unwrap(); // drive unplugged / app updated away

    let snap = load(&path);

    assert_eq!(snap.settings, s);
    assert!(!bad_copy(&path).exists());
}

#[test]
fn a_second_damaged_file_does_not_overwrite_the_first_backup() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(&path, b"first damage").unwrap();
    load(&path);
    fs::write(&path, b"second damage").unwrap();
    load(&path);

    let backups: Vec<Vec<u8>> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".bad"))
        .map(|e| fs::read(e.path()).unwrap())
        .collect();
    assert!(backups.contains(&b"first damage".to_vec()));
    assert!(backups.contains(&b"second damage".to_vec()));
}

#[test]
fn save_writes_trimmed_path_and_normalised_url() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let exe = exe_in(&dir, "tool.exe");
    let s = UserSettings {
        apps: vec![app(" Tool ", &format!("  {exe}\n"))],
        sites: vec![site("docs", " HTTPS://Docs.RS/Std ")],
        ..UserSettings::default()
    };
    save(&path, &s).unwrap();
    let saved = load(&path).settings;
    assert_eq!(saved.apps[0].name, "tool");
    assert_eq!(saved.apps[0].path, exe);
    assert_eq!(saved.sites[0].url, "https://docs.rs/Std");
}

#[test]
fn build_config_uses_the_trimmed_path_and_normalised_url() {
    let dir = TempDir::new().unwrap();
    let exe = exe_in(&dir, "tool.exe");
    let s = UserSettings {
        apps: vec![app("tool", &format!(" {exe} "))],
        sites: vec![site("docs", "HTTPS://Docs.RS")],
        ..UserSettings::default()
    };
    let cfg = build_config(&s);
    assert_eq!(cfg.apps.get("tool"), Some(&PathBuf::from(&exe)));
    assert_eq!(
        cfg.sites.get("docs").map(String::as_str),
        Some("https://docs.rs")
    );
}

#[test]
fn win_plus_space_rejected_because_the_shortcut_parser_cannot_use_it() {
    assert!(validate(&with_shortcut("Win+Space")).is_err());
}

#[test]
fn unknown_key_rejected() {
    assert!(validate(&with_shortcut("Ctrl+Foo")).is_err());
}

#[test]
fn modifier_spellings_the_parser_understands_are_accepted() {
    for s in [
        "Control+Alt+Space",
        "Option+Shift+K",
        "CmdOrCtrl+Alt+J",
        "Super+K",
    ] {
        assert!(validate(&with_shortcut(s)).is_ok(), "{s}");
    }
}

// ---------- upgrade: a saved summon key equal to the new push-to-talk default ----------

#[test]
fn saved_summon_key_equal_to_push_to_talk_keeps_apps_and_sites() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let exe = exe_in(&dir, "tool.exe");
    let file = serde_json::json!({
        "shortcut": "Ctrl+Alt+V",
        "apps": [{ "name": "tool", "path": exe }],
        "sites": [{ "name": "docs", "url": "https://docs.rs" }],
    });
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

    let snap = load(&path);

    assert_eq!(snap.settings.shortcut, "Ctrl+Alt+V");
    assert_eq!(snap.settings.push_to_talk, "Ctrl+Alt+B");
    assert_eq!(snap.settings.apps, vec![app("tool", &exe)]);
    assert_eq!(snap.settings.sites, vec![site("docs", "https://docs.rs")]);
    let warning = snap.warning.expect("the change is reported");
    assert!(
        warning.contains("push-to-talk") && warning.contains("Ctrl+Alt+B"),
        "{warning}"
    );
    assert!(!bad_copy(&path).exists(), "the file is not set aside");
    // Saving still insists on two different keys.
    assert!(validate(&UserSettings {
        shortcut: "Ctrl+Alt+V".into(),
        push_to_talk: "Ctrl+Alt+V".into(),
        ..UserSettings::default()
    })
    .is_err());
}

#[test]
fn replacement_push_to_talk_skips_a_summon_key_that_equals_the_first_choice() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(
        &path,
        br#"{"shortcut":"ctrl + alt + v","push_to_talk":"Ctrl+Alt+V"}"#,
    )
    .unwrap();
    assert_eq!(load(&path).settings.push_to_talk, "Ctrl+Alt+B");

    fs::write(
        &path,
        br#"{"shortcut":"Ctrl+Alt+B","push_to_talk":"Ctrl+Alt+B"}"#,
    )
    .unwrap();
    assert_eq!(load(&path).settings.push_to_talk, "Ctrl+Alt+V");
}

// ---------- cloud ----------

#[test]
fn file_without_cloud_enabled_loads_it_off_and_keeps_apps() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let exe = exe_in(&dir, "tool.exe");
    let file = serde_json::json!({ "apps": [{ "name": "tool", "path": exe }] });
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

    let snap = load(&path);

    assert!(!snap.settings.cloud_enabled);
    assert_eq!(snap.settings.apps, vec![app("tool", &exe)]);
    assert_eq!(snap.warning, None);
}

#[test]
fn cloud_enabled_survives_save_and_load() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let s = UserSettings {
        cloud_enabled: true,
        ..UserSettings::default()
    };
    save(&path, &s).unwrap();
    assert!(load(&path).settings.cloud_enabled);
}

// ---------- natural voice ----------

#[test]
fn file_without_voice_loads_heart_without_a_warning() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    fs::write(&path, br#"{"shortcut":"Ctrl+Alt+A"}"#).unwrap();

    let snap = load(&path);

    assert_eq!(snap.settings.voice, contracts::NaturalVoice::Heart);
    assert_eq!(snap.warning, None);
}

#[test]
fn unknown_voice_loads_heart_and_the_file_is_not_set_aside() {
    let dir = TempDir::new().unwrap();
    let path = settings_path(&dir);
    let exe = exe_in(&dir, "tool.exe");
    let file = serde_json::json!({ "voice": "nobody", "apps": [{ "name": "tool", "path": exe }] });
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

    let snap = load(&path);

    assert_eq!(snap.settings.voice, contracts::NaturalVoice::Heart);
    assert_eq!(snap.settings.apps, vec![app("tool", &exe)]);
    assert_eq!(snap.warning, None);
    assert!(path.exists());
    assert!(!PathBuf::from(format!("{}.bad", path.display())).exists());
}

#[test]
fn each_voice_survives_save_and_load() {
    for voice in [
        contracts::NaturalVoice::Heart,
        contracts::NaturalVoice::Adam,
        contracts::NaturalVoice::Emma,
    ] {
        let dir = TempDir::new().unwrap();
        let path = settings_path(&dir);
        let s = UserSettings {
            voice,
            ..UserSettings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path).settings.voice, voice);
    }
}
