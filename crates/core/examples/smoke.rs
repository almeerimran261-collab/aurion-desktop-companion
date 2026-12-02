//! Manual acceptance check with the REAL Windows adapter.
//!
//! Run: `cargo run -p aurion-core --example smoke`
//! This really opens a browser tab, Notepad and an Explorer window, and writes an audit log
//! into the temp folder. It exits non-zero if any expected outcome is wrong.

use actions::WindowsAdapter;
use aurion_core::Assistant;
use contracts::ActionResult;
use safety::{AuditLog, SafetyConfig};

fn main() {
    let audit_path = std::env::temp_dir().join("aurion-smoke-audit.jsonl");
    let _ = std::fs::remove_file(&audit_path);
    let assistant = Assistant::new(
        SafetyConfig::default_windows(),
        Box::new(WindowsAdapter),
        AuditLog::new(audit_path.clone()),
        Box::new(|_event| {}),
    );

    // (command, should it succeed?)
    let cases = [
        ("open github", true),
        ("open notepad", true),
        ("open folder D:\\destop_buddy", true),
        ("open file C:\\Windows\\notepad.exe", false),
        ("go to javascript:alert(1)", false),
        ("javascript:alert(1)", false),
    ];

    let mut failures = 0;
    for (command, should_succeed) in cases {
        let result = assistant.submit(command);
        let succeeded = matches!(result, ActionResult::Ok { .. });
        let verdict = if succeeded == should_succeed {
            "PASS"
        } else {
            "FAIL"
        };
        if succeeded != should_succeed {
            failures += 1;
        }
        println!("{verdict}  {command:<40} -> {result:?}");
    }

    println!("audit log: {}", audit_path.display());
    if failures > 0 {
        eprintln!("{failures} case(s) did not behave as expected");
        std::process::exit(1);
    }
}
