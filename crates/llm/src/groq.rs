//! The Groq adapter: one HTTPS request per question, with no retries and no
//! redirects. Errors carry at most a status code, never the key, the response
//! body or the HTTP library's own text.

use std::io::{self, Read};
use std::sync::Arc;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde_json::Value;

use crate::{
    clean_key, parse_reply, request_body, KeyStatus, LlmError, LlmProvider, LlmReply, LlmRequest,
    SecretStore,
};

const ENDPOINT: &str = "https://api.groq.com/openai/v1/chat/completions";
const TIMEOUT: Duration = Duration::from_secs(20);
/// A larger response is refused instead of being read to the end.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// Asks Groq, using the key in `secrets`.
pub struct Groq {
    secrets: Arc<dyn SecretStore>,
    url: String,
    timeout: Duration,
    /// Off only for tests, whose local server must be reached directly.
    use_proxy: bool,
}

impl Groq {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            url: ENDPOINT.to_string(),
            timeout: TIMEOUT,
            use_proxy: true,
        }
    }

    /// For tests against a local server. No proxy is used.
    #[doc(hidden)]
    pub fn with_endpoint(secrets: Arc<dyn SecretStore>, url: String, timeout: Duration) -> Self {
        Self {
            secrets,
            url,
            timeout,
            use_proxy: false,
        }
    }
}

impl LlmProvider for Groq {
    fn key_status(&self) -> KeyStatus {
        match self.secrets.get() {
            Ok(Some(key)) if clean_key(&key).is_ok() => KeyStatus::Ready,
            Ok(Some(_)) | Err(_) => KeyStatus::Unreadable,
            Ok(None) => KeyStatus::Missing,
        }
    }

    /// Must not be called on an async runtime thread.
    fn ask(&self, request: &LlmRequest) -> Result<LlmReply, LlmError> {
        // A missing, unreadable or malformed key sends nothing.
        let key = self
            .secrets
            .get()
            .map_err(|_| LlmError::KeyUnreadable)?
            .ok_or(LlmError::BadKey)?;
        let key = clean_key(&key).map_err(|_| LlmError::KeyUnreadable)?;

        // Built here because a blocking client must not be created or dropped
        // on an async runtime thread.
        let mut builder = Client::builder()
            .redirect(Policy::none())
            .retry(reqwest::retry::never());
        if !self.use_proxy {
            builder = builder.no_proxy();
        }
        let client = builder.build().map_err(|_| LlmError::Offline)?;
        let response = client
            .post(&self.url)
            // Set on the request, not the client: only this one is a single
            // deadline that also covers reading the body.
            .timeout(self.timeout)
            .bearer_auth(key)
            .json(&request_body(request))
            .send()
            .map_err(|error| network_error(error.is_timeout()))?;

        match response.status().as_u16() {
            200..=299 => read_reply(response),
            401 | 403 => Err(LlmError::BadKey),
            413 => Err(LlmError::TooLarge),
            429 => Err(LlmError::RateLimited),
            status => Err(LlmError::Server(status)),
        }
    }
}

fn read_reply(response: Response) -> Result<LlmReply, LlmError> {
    let mut body = Vec::new();
    response
        .take(MAX_BODY_BYTES as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|error| network_error(timed_out(&error)))?;
    if body.len() > MAX_BODY_BYTES {
        return Err(LlmError::BadReply);
    }
    let json: Value = serde_json::from_slice(&body).map_err(|_| LlmError::BadReply)?;
    let content = json["choices"][0]["message"]["content"]
        .as_str()
        .ok_or(LlmError::BadReply)?;
    parse_reply(content)
}

fn network_error(timed_out: bool) -> LlmError {
    if timed_out {
        LlmError::Timeout
    } else {
        LlmError::Offline
    }
}

/// Whether reading the body failed because time ran out.
fn timed_out(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::TimedOut
        || error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<reqwest::Error>())
            .is_some_and(reqwest::Error::is_timeout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::MemoryStore;

    /// Checked here, without a request: no test may call the real service.
    #[test]
    fn only_the_real_endpoint_uses_the_system_proxy() {
        let real = Groq::new(Arc::new(MemoryStore::default()));
        assert!(real.use_proxy);
        assert_eq!((real.url.as_str(), real.timeout), (ENDPOINT, TIMEOUT));

        let local = Groq::with_endpoint(
            Arc::new(MemoryStore::default()),
            "http://127.0.0.1:1/".to_string(),
            TIMEOUT,
        );
        assert!(!local.use_proxy);
    }
}
