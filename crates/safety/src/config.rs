use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use contracts::InstalledApp;

/// What the assistant is allowed to open. Names of `apps` and `sites` are lowercase keys.
#[derive(Debug, Clone, Default)]
pub struct SafetyConfig {
    /// App name -> full path of the executable.
    pub apps: HashMap<String, PathBuf>,
    /// Site alias -> full http(s) URL.
    pub sites: HashMap<String, String>,
    /// Apps Windows lists as installed, tried after `apps` and `sites`. Shared, not copied,
    /// because the config is cloned for every command.
    pub installed: Arc<Vec<InstalledApp>>,
}

impl SafetyConfig {
    /// Built-in defaults for Windows. User configuration arrives in a later milestone.
    pub fn default_windows() -> Self {
        let system32 =
            PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
                .join("System32");

        let apps = [
            ("notepad", system32.join("notepad.exe")),
            ("calculator", system32.join("calc.exe")),
        ]
        .into_iter()
        .map(|(name, path)| (name.to_string(), path))
        .collect();

        let sites = [
            ("github", "https://github.com"),
            ("youtube", "https://www.youtube.com"),
            ("google", "https://www.google.com"),
        ]
        .into_iter()
        .map(|(name, url)| (name.to_string(), url.to_string()))
        .collect();

        Self {
            apps,
            sites,
            installed: Arc::default(),
        }
    }
}
