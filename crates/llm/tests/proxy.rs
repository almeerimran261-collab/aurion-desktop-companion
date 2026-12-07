//! The test constructor must ignore proxy settings. This is alone in its own
//! file, so its own process, because it changes environment variables.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use llm::testing::MemoryStore;
use llm::{Groq, LlmProvider, LlmRequest, SecretStore};

#[test]
fn the_test_endpoint_is_reached_directly_even_with_a_proxy_set() {
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
    for name in ["NO_PROXY", "no_proxy", "REQUEST_METHOD"] {
        std::env::remove_var(name);
    }
    for name in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
        std::env::set_var(name, &proxy_url);
    }

    // Never answers, so the request ends in a timeout either way.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());

    let secrets = Arc::new(MemoryStore::default());
    secrets.set("test-key").unwrap();
    let request = LlmRequest {
        sentence: "say hi".into(),
        history: vec![],
        app_names: vec![],
        site_names: vec![],
    };
    let _ = Groq::with_endpoint(secrets, url, Duration::from_millis(300)).ask(&request);

    assert_eq!(
        proxy.accept().map(|_| ()).map_err(|error| error.kind()),
        Err(ErrorKind::WouldBlock),
        "the request went to the proxy"
    );
    assert!(server.accept().is_ok(), "the server was not contacted");
}
