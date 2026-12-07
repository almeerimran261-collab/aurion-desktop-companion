use std::fs;

use contracts::{ActionResult, Intent};
use safety::{AuditEntry, AuditLog, Source};

fn entry(input: &str) -> AuditEntry {
    AuditEntry {
        timestamp: "1733150000123".into(),
        input: input.into(),
        intent: Intent::OpenApp {
            name: "notepad".into(),
        },
        outcome: ActionResult::Ok {
            message: "Launched notepad.exe".into(),
        },
        source: Source::Rules,
        decision: None,
    }
}

#[test]
fn record_says_who_suggested_it_and_what_was_decided() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::new(path.clone());

    log.record(&entry("open notepad")).unwrap();
    log.record(&AuditEntry {
        source: Source::Cloud,
        decision: Some("declined".into()),
        ..entry("pull up notepad")
    })
    .unwrap();

    let text = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].contains(r#""source":"rules""#), "{}", lines[0]);
    assert!(lines[0].contains(r#""decision":null"#), "{}", lines[0]);
    assert!(lines[1].contains(r#""source":"cloud""#), "{}", lines[1]);
    assert!(
        lines[1].contains(r#""decision":"declined""#),
        "{}",
        lines[1]
    );
}

#[test]
fn record_appends_one_json_line_per_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = AuditLog::new(path.clone());

    log.record(&entry("open notepad")).unwrap();
    log.record(&entry("open notepad again")).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first["input"], "open notepad");
    assert_eq!(first["outcome"]["type"], "Ok");
    assert_eq!(first["intent"]["type"], "OpenApp");
}

#[test]
fn record_creates_missing_parent_directory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("deeper").join("audit.jsonl");

    AuditLog::new(path.clone()).record(&entry("x")).unwrap();

    assert!(path.exists());
}

#[test]
fn input_with_newlines_stays_on_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");

    AuditLog::new(path.clone())
        .record(&entry("open notepad\nforged line"))
        .unwrap();

    assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 1);
}
