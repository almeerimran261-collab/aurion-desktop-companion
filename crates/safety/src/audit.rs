//! Append-only audit log: one JSON object per line for every command that is run.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use contracts::{ActionResult, Intent};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    /// Unix epoch milliseconds, as a string.
    pub timestamp: String,
    /// What the user typed (truncated by the caller).
    pub input: String,
    pub intent: Intent,
    pub outcome: ActionResult,
}

#[derive(Debug, Clone)]
pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Append `entry` as one line. JSON escaping keeps newlines in the input from
    /// forging extra log lines.
    pub fn record(&self, entry: &AuditEntry) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut line = serde_json::to_string(entry).map_err(io::Error::other)?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())
    }
}
