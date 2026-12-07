use std::sync::mpsc;
use std::time::Duration;

use llm::testing::{reply, FakeProvider};
use llm::{LlmError, LlmProvider, LlmRequest, ReplyKind};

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
    assert_eq!(llm::parse_reply(&made.raw), Ok(made.clone()));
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
fn ready_by_default_and_can_be_switched_off() {
    let fake = FakeProvider::new(vec![]);
    assert!(fake.ready());
    fake.clone().set_ready(false);
    assert!(!fake.ready());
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
