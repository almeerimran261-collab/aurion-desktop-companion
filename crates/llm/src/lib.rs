//! Cloud language model support for Milo.
//!
//! This crate only turns a sentence into a reply. It cannot run anything: it
//! does not depend on `actions`, and a reply is untrusted text for the caller
//! to check.

mod groq;
mod prompt;
mod reply;
mod secret;
pub mod testing;

pub use groq::Groq;
pub use prompt::{request_body, Exchange, LlmRequest, MAX_HISTORY, MAX_SENTENCE_CHARS, MODEL};
pub use reply::{
    parse_reply, LlmReply, ReplyKind, MAX_ANSWER_CHARS, MAX_HISTORY_VALUE_CHARS, MAX_VALUE_CHARS,
};
pub use secret::{clean_key, move_key, CredentialStore, SecretStore};

/// Why the model gave no usable reply. The messages are shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LlmError {
    #[error("I couldn't reach Groq. Check your internet connection.")]
    Offline,
    #[error("Groq rejected the API key. Check it in Settings.")]
    BadKey,
    #[error("Groq's rate limit was reached. Try again later.")]
    RateLimited,
    /// The request was too big, most likely because of the history.
    #[error("That was too much for Groq. Press Clear chat and try again.")]
    TooLarge,
    #[error("Groq had a problem (error {0}). Try again later.")]
    Server(u16),
    #[error("Groq took too long to answer.")]
    Timeout,
    #[error("Groq sent a reply I couldn't use.")]
    BadReply,
    /// The saved key could not be used, so nothing was sent.
    #[error("I couldn't read your API key. Save it again in Settings.")]
    KeyUnreadable,
}

/// Whether the saved API key can be used. Never carries the key itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStatus {
    /// A key that could be sent is saved.
    Ready,
    /// No key is saved.
    Missing,
    /// The key store could not be read, or what it holds is not a usable key.
    Unreadable,
}

/// A language model that can be asked about one sentence.
pub trait LlmProvider: Send + Sync {
    /// Whether a usable key is saved. Reads the key store, so call it only for a sentence
    /// that would be sent.
    fn key_status(&self) -> KeyStatus;
    /// Sends one request and blocks until the reply or a failure.
    fn ask(&self, request: &LlmRequest) -> Result<LlmReply, LlmError>;
}
