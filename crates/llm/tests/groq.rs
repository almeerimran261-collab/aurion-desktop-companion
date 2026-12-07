//! The Groq adapter against a local fake server. Nothing here reaches the real
//! service or the real Credential Manager.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use llm::testing::MemoryStore;
use llm::{Groq, KeyStatus, LlmError, LlmProvider, LlmRequest, ReplyKind, SecretStore};

const KEY: &str = "test-key";
const OK_BODY: &str =
    r#"{"choices":[{"message":{"content":"{\"kind\":\"answer\",\"value\":\"hi\"}"}}]}"#;

fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/openai/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    (listener, url)
}

/// Reads the headers and the whole body of one request.
fn read_request(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).unwrap();
        data.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&data);
        if let Some(end) = text.find("\r\n\r\n") {
            let length = text[..end]
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if data.len() >= end + 4 + length {
                break;
            }
        }
        if read == 0 {
            break;
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

/// Answers one request. Returns the URL to use and, once joined, the request.
fn serve(status_line: &str, extra_headers: &str, body: &str) -> (String, JoinHandle<String>) {
    let (listener, url) = listen();
    let response = format!(
        "HTTP/1.1 {status_line}\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_request(&mut stream);
        // The client may hang up early, for example on an oversized body.
        let _ = stream.write_all(response.as_bytes());
        request
    });
    (url, handle)
}

fn store(key: Option<&str>) -> Arc<MemoryStore> {
    let store = Arc::new(MemoryStore::default());
    if let Some(key) = key {
        store.set(key).unwrap();
    }
    store
}

fn groq_at(url: String, timeout: Duration) -> Groq {
    Groq::with_endpoint(store(Some(KEY)), url, timeout)
}

fn request() -> LlmRequest {
    LlmRequest {
        sentence: "say hi".into(),
        history: vec![],
        app_names: vec![],
        site_names: vec![],
    }
}

fn ask_server(status_line: &str, extra_headers: &str, body: &str) -> LlmError {
    let (url, handle) = serve(status_line, extra_headers, body);
    let error = groq_at(url, Duration::from_secs(5))
        .ask(&request())
        .unwrap_err();
    handle.join().unwrap();
    error
}

#[test]
fn success_returns_the_parsed_reply_and_sends_the_key() {
    let (url, handle) = serve("200 OK", "Content-Type: application/json\r\n", OK_BODY);
    let groq = groq_at(url, Duration::from_secs(5));
    assert_eq!(groq.key_status(), KeyStatus::Ready);

    let reply = groq.ask(&request()).unwrap();
    assert_eq!(
        (reply.kind, reply.value.as_str()),
        (ReplyKind::Answer, "hi")
    );

    let sent = handle.join().unwrap();
    assert!(sent.starts_with("POST /openai/v1/chat/completions "));
    let header = sent
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        .map(|(_, value)| value.trim());
    assert_eq!(header, Some("Bearer test-key"));
    assert!(sent.contains("openai/gpt-oss-120b"));
}

#[test]
fn statuses_map_to_errors() {
    for (status, expected) in [
        ("401 Unauthorized", LlmError::BadKey),
        ("403 Forbidden", LlmError::BadKey),
        ("429 Too Many Requests", LlmError::RateLimited),
        ("413 Payload Too Large", LlmError::TooLarge),
        ("500 Internal Server Error", LlmError::Server(500)),
        ("400 Bad Request", LlmError::Server(400)),
    ] {
        assert_eq!(ask_server(status, "", "{}"), expected, "{status}");
    }
}

#[test]
fn redirects_are_not_followed() {
    let (target, url) = listen();
    target.set_nonblocking(true).unwrap();
    let location = format!("Location: {url}\r\n");
    assert_eq!(
        ask_server("302 Found", &location, ""),
        LlmError::Server(302)
    );
    assert_eq!(target.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
fn junk_and_oversized_bodies_are_bad_replies() {
    // Valid apart from its size, so only the limit can refuse it.
    let oversized = format!("{OK_BODY}{}", " ".repeat(64 * 1024));
    for body in [
        "not json",
        r#"{"choices":[]}"#,
        r#"{"choices":[{"message":{"content":null}}]}"#,
        r#"{"choices":[{"message":{"content":"hello"}}]}"#,
        oversized.as_str(),
    ] {
        assert_eq!(ask_server("200 OK", "", body), LlmError::BadReply);
    }
}

#[test]
fn nothing_listening_is_offline() {
    let (listener, url) = listen();
    drop(listener);
    let groq = groq_at(url, Duration::from_secs(10));
    assert_eq!(groq.ask(&request()), Err(LlmError::Offline));
}

#[test]
fn a_silent_server_times_out() {
    // The listener is kept open but never answers.
    let (_listener, url) = listen();
    let groq = groq_at(url, Duration::from_millis(200));
    assert_eq!(groq.ask(&request()), Err(LlmError::Timeout));
}

#[test]
fn the_timeout_covers_a_body_that_trickles_in() {
    let (listener, url) = listen();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
        // Each byte arrives well within the timeout; the whole body does not.
        for _ in 0..60 {
            thread::sleep(Duration::from_millis(50));
            if stream.write_all(b" ").is_err() {
                break;
            }
        }
    });
    let started = Instant::now();
    let groq = groq_at(url, Duration::from_millis(500));
    assert_eq!(groq.ask(&request()), Err(LlmError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(2));
    server.join().unwrap();
}

/// A store that cannot be read.
struct BrokenStore;

impl SecretStore for BrokenStore {
    fn get(&self) -> Result<Option<String>, String> {
        Err("the store failed".into())
    }

    fn set(&self, _key: &str) -> Result<(), String> {
        Err("the store failed".into())
    }

    fn delete(&self) -> Result<(), String> {
        Err("the store failed".into())
    }
}

/// Asks with `secrets` and checks that the server was never contacted.
fn ask_without_a_request(secrets: Arc<dyn SecretStore>) -> (KeyStatus, LlmError) {
    let (listener, url) = listen();
    listener.set_nonblocking(true).unwrap();
    let groq = Groq::with_endpoint(secrets, url, Duration::from_secs(1));
    let status = groq.key_status();
    let error = groq.ask(&request()).unwrap_err();
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    (status, error)
}

#[test]
fn no_key_means_missing_and_bad_key_without_a_request() {
    assert_eq!(
        ask_without_a_request(store(None)),
        (KeyStatus::Missing, LlmError::BadKey)
    );
}

#[test]
fn a_malformed_saved_key_is_unreadable_and_sends_nothing() {
    for saved in [
        "",
        "two words",
        "line
break",
    ] {
        assert_eq!(
            ask_without_a_request(store(Some(saved))),
            (KeyStatus::Unreadable, LlmError::KeyUnreadable),
            "{saved:?}"
        );
    }
}

#[test]
fn a_store_that_cannot_be_read_is_unreadable_and_sends_nothing() {
    assert_eq!(
        ask_without_a_request(Arc::new(BrokenStore)),
        (KeyStatus::Unreadable, LlmError::KeyUnreadable)
    );
}

#[test]
fn errors_never_contain_the_key_or_the_body() {
    let error = ask_server("500 Internal Server Error", "", "secret test-key");
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains(KEY));
    assert!(!shown.contains("secret"));
}
