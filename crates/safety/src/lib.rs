//! Safety layer: validates intents into actions. (The audit log is added in Task 9.)

pub mod config;
pub mod validate;

pub use config::SafetyConfig;
pub use validate::{validate, SafetyError};
