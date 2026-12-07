//! Test doubles for the llm crate. Nothing here touches the network or the
//! Windows Credential Manager.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::{KeyStatus, LlmError, LlmProvider, LlmReply, LlmRequest, ReplyKind, SecretStore};

/// TEST DOUBLE: a `SecretStore` that keeps the key in memory only.
#[derive(Default)]
pub struct MemoryStore {
    key: Mutex<Option<String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.key.lock().unwrap().clone())
    }

    fn set(&self, key: &str) -> Result<(), String> {
        *self.key.lock().unwrap() = Some(key.to_string());
        Ok(())
    }

    fn delete(&self) -> Result<(), String> {
        *self.key.lock().unwrap() = None;
        Ok(())
    }
}

/// A reply as `parse_reply` would return it for the model writing `value`.
pub fn reply(kind: ReplyKind, value: &str) -> LlmReply {
    LlmReply {
        kind,
        value: value.to_string(),
    }
}

type Hook = Arc<dyn Fn() + Send + Sync>;

/// TEST DOUBLE: an `LlmProvider` that hands out canned results in order and
/// records every request. Clones share the same state, so a test can keep one
/// and give the other away. Asking more often than there are results panics.
#[derive(Clone)]
pub struct FakeProvider {
    inner: Arc<Inner>,
}

struct Inner {
    results: Mutex<VecDeque<Result<LlmReply, LlmError>>>,
    requests: Mutex<Vec<LlmRequest>>,
    key_status: Mutex<KeyStatus>,
    on_key_status: Mutex<Option<Hook>>,
    gate: Option<Arc<GateState>>,
}

impl FakeProvider {
    /// `ask` returns at once.
    pub fn new(results: Vec<Result<LlmReply, LlmError>>) -> Self {
        Self::build(results, None)
    }

    /// Each `ask` blocks until the returned `Gate` releases it.
    pub fn gated(results: Vec<Result<LlmReply, LlmError>>) -> (Self, Gate) {
        let state = Arc::new(GateState::default());
        let gate = Gate {
            state: Arc::clone(&state),
        };
        (Self::build(results, Some(state)), gate)
    }

    fn build(results: Vec<Result<LlmReply, LlmError>>, gate: Option<Arc<GateState>>) -> Self {
        Self {
            inner: Arc::new(Inner {
                results: Mutex::new(results.into()),
                requests: Mutex::new(Vec::new()),
                key_status: Mutex::new(KeyStatus::Ready),
                on_key_status: Mutex::new(None),
                gate,
            }),
        }
    }

    /// Every request passed to `ask`, in order.
    pub fn requests(&self) -> Vec<LlmRequest> {
        self.inner.requests.lock().unwrap().clone()
    }

    /// What `key_status` returns from now on. It starts as `Ready`.
    pub fn set_key_status(&self, status: KeyStatus) {
        *self.inner.key_status.lock().unwrap() = status;
    }

    /// Run `hook` every time `key_status` is called, before it returns.
    pub fn on_key_status(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self.inner.on_key_status.lock().unwrap() = Some(Arc::new(hook));
    }
}

impl LlmProvider for FakeProvider {
    fn key_status(&self) -> KeyStatus {
        let hook = self.inner.on_key_status.lock().unwrap().clone();
        if let Some(hook) = hook {
            hook();
        }
        *self.inner.key_status.lock().unwrap()
    }

    fn ask(&self, request: &LlmRequest) -> Result<LlmReply, LlmError> {
        // Record the request and take its result together, so concurrent
        // calls get results in the order they were recorded.
        let (ticket, result) = {
            let mut requests = self.inner.requests.lock().unwrap();
            requests.push(request.clone());
            let result = self.inner.results.lock().unwrap().pop_front();
            (requests.len(), result)
        };
        let result = result.expect("FakeProvider has no result left for this request");
        if let Some(gate) = &self.inner.gate {
            gate.pass(ticket);
        }
        result
    }
}

/// Controls a gated `FakeProvider`. Calls are released one at a time, oldest
/// first, so a test can finish an earlier call while a later one still waits.
pub struct Gate {
    state: Arc<GateState>,
}

#[derive(Default)]
struct GateState {
    counts: Mutex<Counts>,
    changed: Condvar,
}

#[derive(Default)]
struct Counts {
    /// Calls that have reached the gate.
    started: usize,
    /// Calls `wait_started` has already reported.
    seen: usize,
    /// Calls allowed to return.
    released: usize,
}

impl Gate {
    /// Blocks until one more call than last time is inside `ask`. Panics after
    /// five seconds so a broken test fails instead of hanging.
    pub fn wait_started(&self) {
        let counts = self.state.counts.lock().unwrap();
        let (mut counts, timeout) = self
            .state
            .changed
            .wait_timeout_while(counts, Duration::from_secs(5), |c| c.started <= c.seen)
            .unwrap();
        assert!(!timeout.timed_out(), "no call reached the gate");
        counts.seen += 1;
    }

    /// Lets the oldest call that has not been released return. Called early, it
    /// releases the next call in advance.
    pub fn release(&self) {
        self.state.counts.lock().unwrap().released += 1;
        self.state.changed.notify_all();
    }
}

impl GateState {
    fn pass(&self, ticket: usize) {
        let mut counts = self.counts.lock().unwrap();
        counts.started += 1;
        self.changed.notify_all();
        while counts.released < ticket {
            counts = self.changed.wait(counts).unwrap();
        }
    }
}
