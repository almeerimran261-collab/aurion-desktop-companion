//! The command pipeline: text → router → safety → actions, with state, events and audit.
//!
//! `Assistant` takes `&self` everywhere. The state lock is never held while the OS is
//! called, so a second `submit` during a running command is rejected (not queued) and
//! `cancel` can run at any time.

use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use actions::OsAdapter;
use contracts::{ActionResult, AssistantEvent, AssistantState, Intent};
use safety::{AuditEntry, AuditLog, SafetyConfig};

use crate::state::{StateInput, StateMachine, TransitionError};

const AUDIT_INPUT_MAX_CHARS: usize = 1000;
const BUSY_MESSAGE: &str = "I'm busy with another command. Try again in a moment.";
const NOT_UNDERSTOOD_MESSAGE: &str = "I didn't understand that. Try \"open notepad\", \"open folder D:\\work\" or \"go to github.com\".";

pub type EventSink = Box<dyn Fn(AssistantEvent) + Send + Sync>;

/// The state machine plus a generation counter. `cancel` bumps the generation, so a command
/// that was cancelled while it ran can never change the state of (or emit a result for) a
/// command started after the cancel.
struct Inner {
    machine: StateMachine,
    generation: u64,
}

pub struct Assistant {
    inner: Mutex<Inner>,
    config: RwLock<SafetyConfig>,
    os: Box<dyn OsAdapter + Send + Sync>,
    audit: AuditLog,
    emit: EventSink,
}

struct Change {
    from: AssistantState,
    to: AssistantState,
}

impl Assistant {
    pub fn new(
        config: SafetyConfig,
        os: Box<dyn OsAdapter + Send + Sync>,
        audit: AuditLog,
        emit: EventSink,
    ) -> Self {
        Self {
            inner: Mutex::new(Inner {
                machine: StateMachine::new(),
                generation: 0,
            }),
            config: RwLock::new(config),
            os,
            audit,
            emit,
        }
    }

    /// Replace the allowlist. Takes effect from the next command; a command already running
    /// keeps the config it started with.
    pub fn set_config(&self, config: SafetyConfig) {
        *self
            .config
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = config;
    }

    pub fn state(&self) -> AssistantState {
        self.lock().machine.state()
    }

    /// Run one typed command to completion and report exactly what happened.
    pub fn submit(&self, text: &str) -> ActionResult {
        // Recover from a previous failure; harmless (and ignored) in any other state.
        if let Ok(change) = self.try_transition(StateInput::Reset) {
            self.emit_change(change);
        }

        let (began, generation) = match self.begin() {
            Ok(started) => started,
            Err(_) => {
                let rejected = ActionResult::Failed {
                    reason: BUSY_MESSAGE.into(),
                };
                self.record_audit(text, &router::parse(text), &rejected);
                return rejected;
            }
        };
        (self.emit)(AssistantEvent::CommandReceived {
            text: text.to_string(),
        });
        self.emit_change(began);

        let intent = router::parse(text);
        let result = self.run(&intent);
        self.record_audit(text, &intent, &result);

        let input = match (&intent, &result) {
            (Intent::Cancel, _) => StateInput::Cancel,
            (_, ActionResult::Ok { .. }) => StateInput::ActionSucceeded,
            (_, ActionResult::Failed { .. }) => StateInput::ActionFailed,
        };
        // None means this command was cancelled while it ran: it no longer owns the state,
        // so it must not change it or announce a result. The caller still gets the true result.
        if let Some(change) = self.finish(generation, input) {
            self.emit_change(change);
            (self.emit)(AssistantEvent::Finished {
                result: result.clone(),
            });
        }
        result
    }

    /// Stop whatever is happening and return to Idle. A no-op when already Idle.
    /// A command already running is disowned: it may still finish, but it can no longer
    /// affect the state or emit a result.
    pub fn cancel(&self) {
        let change = {
            let mut inner = self.lock();
            inner.generation += 1;
            let from = inner.machine.state();
            inner
                .machine
                .handle(StateInput::Cancel)
                .ok()
                .map(|to| Change { from, to })
        };
        if let Some(change) = change {
            self.emit_change(change);
        }
    }

    fn current_config(&self) -> SafetyConfig {
        self.config
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn run(&self, intent: &Intent) -> ActionResult {
        match intent {
            Intent::Cancel => ActionResult::Ok {
                message: "Cancelled.".into(),
            },
            Intent::Unknown { .. } => ActionResult::Failed {
                reason: NOT_UNDERSTOOD_MESSAGE.into(),
            },
            _ => match safety::validate(intent, &self.current_config()) {
                Ok(action) => actions::execute(&action, self.os.as_ref()),
                Err(err) => ActionResult::Failed {
                    reason: err.to_string(),
                },
            },
        }
    }

    /// An audit failure is reported on stderr but never hides the action's own result.
    fn record_audit(&self, text: &str, intent: &Intent, result: &ActionResult) {
        let entry = AuditEntry {
            timestamp: epoch_millis(),
            input: text.chars().take(AUDIT_INPUT_MAX_CHARS).collect(),
            intent: intent.clone(),
            outcome: result.clone(),
        };
        if let Err(err) = self.audit.record(&entry) {
            eprintln!("aurion: could not write audit log: {err}");
        }
    }

    fn try_transition(&self, input: StateInput) -> Result<Change, TransitionError> {
        let mut inner = self.lock();
        let from = inner.machine.state();
        let to = inner.machine.handle(input)?;
        Ok(Change { from, to })
    }

    /// Start a command and return the generation that owns it.
    fn begin(&self) -> Result<(Change, u64), TransitionError> {
        let mut inner = self.lock();
        let from = inner.machine.state();
        let to = inner.machine.handle(StateInput::BeginProcessing)?;
        Ok((Change { from, to }, inner.generation))
    }

    /// Complete a command, but only if it still owns the state (it was not cancelled).
    fn finish(&self, generation: u64, input: StateInput) -> Option<Change> {
        let mut inner = self.lock();
        if inner.generation != generation {
            return None;
        }
        let from = inner.machine.state();
        let to = inner.machine.handle(input).ok()?;
        Some(Change { from, to })
    }

    fn emit_change(&self, change: Change) {
        if change.from != change.to {
            (self.emit)(AssistantEvent::StateChanged { state: change.to });
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn epoch_millis() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
