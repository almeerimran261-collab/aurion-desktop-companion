//! Safety layer: validates intents into actions and records an audit log.

pub mod audit;
pub mod config;
pub mod validate;

pub use audit::{AuditEntry, AuditLog};
pub use config::SafetyConfig;
pub use validate::{normalize_url, validate, SafetyError};
