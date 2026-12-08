//! Safety layer: validates intents into actions and records an audit log.

pub mod audit;
pub mod config;
pub mod confirm;
pub mod validate;

pub use audit::{AuditEntry, AuditLog, Source};
pub use config::SafetyConfig;
pub use confirm::needs_confirmation;
pub use validate::{normalize_url, validate, SafetyError};

/// The words of an app name: lower-case, split on anything not alphanumeric.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}
