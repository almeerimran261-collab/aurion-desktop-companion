//! The command pipeline: text → router → safety → actions, with state, events and audit.
//!
//! `Assistant` takes `&self` everywhere. The state lock is never held while the OS is
//! called, so a second `submit` during a running command is rejected (not queued) and
//! `cancel` can run at any time.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use actions::OsAdapter;
use contracts::{ActionResult, AssistantEvent, AssistantState, Intent};
use safety::{AuditEntry, AuditLog, SafetyConfig};

use crate::state::{StateInput, StateMachine, TransitionError};

const AUDIT_INPUT_MAX_CHARS: usize = 1000;
const BUSY_MESSAGE: &str = "I'm busy with another command. Try again in a moment.";
const NOT_UNDERSTOOD_MESSAGE: &str = "I didn't understand that. Try \"open notepad\", \"open folder D:\\work\" or \"go to github.com\".";

pub type EventSink = Box<dyn Fn(AssistantEvent) + Send + Sync>;

pub struct Assistant {
    machine: Mutex<StateMachine>,
    config: SafetyConfig,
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
            machine: Mutex::new(StateMachine::new()),
            config,
            os,
            audit,
            emit,
        }
    }

    pub fn state(&self) -> AssistantState {
        self.lock().state()
    }

    /// Run one typed command to completion and report exactly what happened.
    pub fn submit(&self, text: &str) -> ActionResult {
        // Recover from a previous failure; harmless (and ignored) in any other state.
        if let Ok(change) = self.try_transition(StateInput::Reset) {
            self.emit_change(change);
        }

        let began = match self.try_transition(StateInput::BeginProcessing) {
            Ok(change) => change,
            Err(_) => {
                return ActionResult::Failed {
                    reason: BUSY_MESSAGE.into(),
                }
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
        // Err means the command was cancelled while it ran; the state is already Idle.
        if let Ok(change) = self.try_transition(input) {
            self.emit_change(change);
        }
        (self.emit)(AssistantEvent::Finished {
            result: result.clone(),
        });
        result
    }

    /// Stop whatever is happening and return to Idle. A no-op when already Idle.
    pub fn cancel(&self) {
        if let Ok(change) = self.try_transition(StateInput::Cancel) {
            self.emit_change(change);
        }
    }

    fn run(&self, intent: &Intent) -> ActionResult {
        match intent {
            Intent::Cancel => ActionResult::Ok {
                message: "Cancelled.".into(),
            },
            Intent::Unknown { .. } => ActionResult::Failed {
                reason: NOT_UNDERSTOOD_MESSAGE.into(),
            },
            _ => match safety::validate(intent, &self.config) {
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
        let mut machine = self.lock();
        let from = machine.state();
        let to = machine.handle(input)?;
        Ok(Change { from, to })
    }

    fn emit_change(&self, change: Change) {
        if change.from != change.to {
            (self.emit)(AssistantEvent::StateChanged { state: change.to });
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, StateMachine> {
        self.machine.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn epoch_millis() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
