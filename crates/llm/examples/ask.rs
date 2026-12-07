//! Sends one real request with the saved key. For developers only.
//!
//! `cargo run -p llm --example ask -- "what is a linked list"`

use std::sync::Arc;

use llm::{CredentialStore, Groq, LlmProvider, LlmRequest, SecretStore};

fn main() {
    let sentence = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if sentence.trim().is_empty() {
        println!("Usage: cargo run -p llm --example ask -- \"your question\"");
        return;
    }
    match CredentialStore.get() {
        Ok(Some(_)) => {}
        Ok(None) => return println!("No key saved. Add it in AURION's Settings."),
        Err(error) => return println!("{error}"),
    }
    let request = LlmRequest {
        sentence,
        history: vec![],
        app_names: vec![],
        site_names: vec![],
    };
    match Groq::new(Arc::new(CredentialStore)).ask(&request) {
        Ok(reply) => println!("{:?}: {}", reply.kind, reply.value),
        Err(error) => println!("{error}"),
    }
}
