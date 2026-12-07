use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use llm::testing::{reply, FakeProvider};
use llm::{KeyStatus, LlmError, LlmProvider, LlmRequest, ReplyKind};

fn request(sentence: &str) -> LlmRequest {
    LlmRequest {
        sentence: sentence.into(),
        history: vec![],
        app_names: vec![],
        site_names: vec![],
    }
}

#[test]
fn reply_helper_matches_what_parsing_the_raw_text_gives() {
    let made = reply(ReplyKind::OpenFile, "Documents\\\"a\".txt");
    assert_eq!(llm::parse_reply(&made.history_text()), Ok(made.clone()));
}

#[test]
fn replies_come_back_in_order_and_requests_are_recorded() {
    let fake = FakeProvider::new(vec![
        Ok(reply(ReplyKind::Answer, "one")),
        Err(LlmError::Timeout),
    ]);
    let shared = fake.clone();
    assert_eq!(fake.ask(&request("a")).unwrap().value, "one");
    assert_eq!(fake.ask(&request("b")), Err(LlmError::Timeout));
    assert_eq!(shared.requests(), vec![request("a"), request("b")]);
}

#[test]
fn ready_by_default_and_the_key_status_can_be_changed() {
    let fake = FakeProvider::new(vec![]);
    assert_eq!(fake.key_status(), KeyStatus::Ready);
    for status in [KeyStatus::Missing, KeyStatus::Unreadable, KeyStatus::Ready] {
        fake.clone().set_key_status(status);
        assert_eq!(fake.key_status(), status);
    }
}

#[test]
fn a_hook_runs_each_time_the_key_status_is_read() {
    let fake = FakeProvider::new(vec![]);
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    fake.on_key_status(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    });

    fake.key_status();
    fake.key_status();

    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn a_gated_ask_blocks_and_calls_are_released_one_at_a_time() {
    let (fake, gate) = FakeProvider::gated(vec![
        Ok(reply(ReplyKind::Answer, "first")),
        Ok(reply(ReplyKind::Answer, "second")),
    ]);
    let (tx, rx) = mpsc::channel();
    for sentence in ["a", "b"] {
        let (provider, tx) = (fake.clone(), tx.clone());
        std::thread::spawn(move || tx.send(provider.ask(&request(sentence))).unwrap());
        gate.wait_started();
    }
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());

    gate.release();
    let first = rx.recv_timeout(Duration::from_secs(1)).unwrap().unwrap();
    assert_eq!(first.value, "first");
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());

    gate.release();
    let second = rx.recv_timeout(Duration::from_secs(1)).unwrap().unwrap();
    assert_eq!(second.value, "second");
}
