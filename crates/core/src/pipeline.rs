//! The command pipeline: text → router → safety → actions, with state, events and audit.
//!
//! `Assistant` takes `&self` everywhere. The state lock is never held while the OS is
//! called or while a reply is spoken, so a second `submit` during a running command is
//! rejected (not queued) and `cancel` can run at any time.
//!
//! Voice commands (`submit_voice`) are untrusted text exactly like typed ones: they go
//! through the same router, safety check, actions and audit log. Only voice commands are
//! spoken back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use actions::OsAdapter;
use contracts::{ActionResult, AssistantEvent, AssistantState, Intent};
use safety::{AuditEntry, AuditLog, SafetyConfig, Source};
use voice::TtsEngine;

use crate::cloud::Cloud;
use crate::state::{StateInput, StateMachine, TransitionError};

const AUDIT_INPUT_MAX_CHARS: usize = 1000;
const BUSY_MESSAGE: &str = "I'm busy with another command. Try again in a moment.";
const NOT_LISTENING_MESSAGE: &str = "I'm not listening. Hold the talk key and try again.";
pub(crate) const NOT_UNDERSTOOD_MESSAGE: &str = "I didn't understand that. Try \"open notepad\", \"open folder D:\\work\" or \"go to github.com\".";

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
    speaker: Option<Box<dyn TtsEngine>>,
    speak_replies: AtomicBool,
    pub(crate) cloud: Option<Cloud>,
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
            speaker: None,
            speak_replies: AtomicBool::new(true),
            cloud: None,
        }
    }

    /// Give the assistant a voice for replies to voice commands.
    pub fn with_speaker(mut self, speaker: Box<dyn TtsEngine>) -> Self {
        self.speaker = Some(speaker);
        self
    }

    /// Turn spoken replies on or off. Takes effect from the next reply.
    pub fn set_speak_replies(&self, on: bool) {
        self.speak_replies.store(on, Ordering::SeqCst);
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

        match self.begin() {
            Ok((began, generation)) => self.process(text, began, generation, false),
            Err(_) => self.reject(text, BUSY_MESSAGE),
        }
    }

    /// Push-to-talk was pressed. `Idle` or `Error` becomes `Listening`; a repeated press
    /// while already `Listening` (key auto-repeat) changes nothing. A press while `Speaking`
    /// stops the speech, disowns that command and listens. Refused while `Processing`.
    pub fn start_listening(&self) -> Result<(), String> {
        let busy = || BUSY_MESSAGE.to_string();
        let (changes, interrupted_speech) = {
            let mut inner = self.lock();
            let mut changes = Vec::new();
            let mut interrupted_speech = false;
            match inner.machine.state() {
                AssistantState::Listening => return Ok(()),
                AssistantState::Processing | AssistantState::Confirming => return Err(busy()),
                AssistantState::Speaking => {
                    // Bump the generation before stopping the speaker (see `cancel`).
                    inner.generation += 1;
                    changes.push(step(&mut inner.machine, StateInput::Cancel).map_err(|_| busy())?);
                    interrupted_speech = true;
                }
                AssistantState::Error => {
                    changes.push(step(&mut inner.machine, StateInput::Reset).map_err(|_| busy())?);
                }
                AssistantState::Idle => {}
            }
            changes.push(step(&mut inner.machine, StateInput::StartListening).map_err(|_| busy())?);
            (changes, interrupted_speech)
        };
        if interrupted_speech {
            self.stop_speech();
        }
        for change in changes {
            self.emit_change(change);
        }
        Ok(())
    }

    /// Run a recognised voice command. Same pipeline and audit as `submit` (the audit input
    /// is exactly the transcript), but it only runs from `Listening`: if listening was
    /// cancelled or ended meanwhile nothing is run. When spoken replies are on, the reply is read
    /// aloud before the command finishes.
    pub fn submit_voice(&self, text: &str) -> ActionResult {
        match self.begin_from_listening() {
            Ok((began, generation)) => self.process(text, began, generation, true),
            Err(AssistantState::Processing | AssistantState::Speaking) => {
                self.reject(text, BUSY_MESSAGE)
            }
            Err(_) => self.reject(text, NOT_LISTENING_MESSAGE),
        }
    }

    /// The listen produced nothing usable (heard nothing, recognizer error). `Listening`
    /// becomes `Error` and the failure is announced and audited. If listening was cancelled
    /// meanwhile the state is left alone and nothing is emitted or audited.
    pub fn fail_listening(&self, reason: &str) -> ActionResult {
        let failed = ActionResult::Failed {
            reason: reason.to_string(),
        };
        let change = {
            let mut inner = self.lock();
            if inner.machine.state() == AssistantState::Listening {
                step(&mut inner.machine, StateInput::ActionFailed).ok()
            } else {
                None
            }
        };
        if let Some(change) = change {
            self.record_audit("", &Intent::Unknown { raw: String::new() }, &failed);
            self.emit_change(change);
            (self.emit)(AssistantEvent::Finished {
                result: failed.clone(),
            });
        }
        failed
    }

    /// Stop whatever is happening (including speech) and return to Idle. A no-op on the
    /// state when already Idle. A command already running is disowned: it may still
    /// finish, but it can no longer affect the state, speak, or emit a result.
    pub fn cancel(&self) {
        let change = {
            let mut inner = self.lock();
            inner.generation += 1;
            step(&mut inner.machine, StateInput::Cancel).ok()
        };
        // The generation is bumped first: a speaker does not remember a stop issued before
        // `speak` is entered, so a command about to speak must see it is no longer the owner.
        self.stop_speech();
        if let Some(change) = change {
            self.emit_change(change);
        }
    }

    /// The shared tail of `submit` and `submit_voice`, once the command owns the state.
    fn process(&self, text: &str, began: Change, generation: u64, voice: bool) -> ActionResult {
        (self.emit)(AssistantEvent::CommandReceived {
            text: text.to_string(),
        });
        self.emit_change(began);

        let intent = router::parse(text);
        if let Some(model) = self.model_for(&intent) {
            return self.ask_model(model, text, &intent, generation, voice);
        }
        let result = self.run(&intent);
        self.record_audit(text, &intent, &result);
        self.finish(generation, &intent, result, voice)
    }

    /// Speak the reply to a voice command, then move the state on and announce the result.
    pub(crate) fn finish(
        &self,
        generation: u64,
        intent: &Intent,
        result: ActionResult,
        voice: bool,
    ) -> ActionResult {
        let input = match (intent, &result) {
            (Intent::Cancel, _) => StateInput::Cancel,
            (_, ActionResult::Ok { .. } | ActionResult::Answer { .. }) => {
                StateInput::ActionSucceeded
            }
            // `run` never returns `NeedsConfirmation`; if it did, nothing ran, so not success.
            (_, ActionResult::Failed { .. } | ActionResult::NeedsConfirmation) => {
                StateInput::ActionFailed
            }
        };
        if voice && input != StateInput::Cancel {
            self.speak_reply(generation, &result);
        }
        // None means this command was cancelled while it ran: it no longer owns the state,
        // so it must not change it or announce a result. The caller still gets the true result.
        if let Some(change) = self.transition_if_owner(generation, input) {
            self.emit_change(change);
            (self.emit)(AssistantEvent::Finished {
                result: result.clone(),
            });
        }
        result
    }

    /// Read the reply aloud if spoken replies are on, a speaker exists and the command still
    /// owns the state. No lock is held while speaking. Speech errors never change the result.
    fn speak_reply(&self, generation: u64, result: &ActionResult) {
        if !self.speak_replies.load(Ordering::SeqCst) {
            return;
        }
        let reply = match result {
            ActionResult::Ok { message } => message,
            ActionResult::Failed { reason } => reason,
            ActionResult::Answer { text } => text,
            ActionResult::NeedsConfirmation => return,
        };
        let Some(speaker) = self.speaker.as_deref() else {
            return;
        };
        let Some(change) = self.transition_if_owner(generation, StateInput::ResponseReady) else {
            return;
        };
        self.emit_change(change);
        // A cancel can land between the transition above and `speak`; the speaker would not
        // remember its stop, so check ownership right before speaking.
        if !self.owns(generation) {
            return;
        }
        if let Err(err) = speaker.speak(&voice::speakable(reply)) {
            eprintln!("aurion: could not speak the reply: {err}");
        }
    }

    fn stop_speech(&self) {
        if let Some(speaker) = &self.speaker {
            speaker.stop();
        }
    }

    /// Refuse a command without running it; the refusal is still audited.
    fn reject(&self, text: &str, reason: &str) -> ActionResult {
        let rejected = ActionResult::Failed {
            reason: reason.into(),
        };
        self.record_audit(text, &router::parse(text), &rejected);
        rejected
    }

    pub(crate) fn current_config(&self) -> SafetyConfig {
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
        self.record_audit_from(text, intent, result, Source::Rules, None);
    }

    pub(crate) fn record_audit_from(
        &self,
        text: &str,
        intent: &Intent,
        outcome: &ActionResult,
        source: Source,
        decision: Option<&str>,
    ) {
        let entry = AuditEntry {
            timestamp: epoch_millis(),
            input: text.chars().take(AUDIT_INPUT_MAX_CHARS).collect(),
            intent: intent.clone(),
            outcome: outcome.clone(),
            source,
            decision: decision.map(str::to_string),
        };
        if let Err(err) = self.audit.record(&entry) {
            eprintln!("aurion: could not write audit log: {err}");
        }
    }

    fn try_transition(&self, input: StateInput) -> Result<Change, TransitionError> {
        step(&mut self.lock().machine, input)
    }

    /// Start a command and return the generation that owns it.
    fn begin(&self) -> Result<(Change, u64), TransitionError> {
        let mut inner = self.lock();
        // A typed command never runs over an open microphone: the listen belongs to the
        // voice command (or its cancel). Voice commands use `begin_from_listening`.
        if inner.machine.state() == AssistantState::Listening {
            return Err(TransitionError {
                state: AssistantState::Listening,
                input: StateInput::BeginProcessing,
            });
        }
        let change = step(&mut inner.machine, StateInput::BeginProcessing)?;
        Ok((change, inner.generation))
    }

    /// Start a voice command; only allowed from `Listening`. On refusal, the current state.
    fn begin_from_listening(&self) -> Result<(Change, u64), AssistantState> {
        let mut inner = self.lock();
        let state = inner.machine.state();
        if state != AssistantState::Listening {
            return Err(state);
        }
        let change = step(&mut inner.machine, StateInput::BeginProcessing).map_err(|e| e.state)?;
        Ok((change, inner.generation))
    }

    /// Move a command along, but only if it still owns the state (it was not cancelled).
    fn transition_if_owner(&self, generation: u64, input: StateInput) -> Option<Change> {
        let mut inner = self.lock();
        if inner.generation != generation {
            return None;
        }
        step(&mut inner.machine, input).ok()
    }

    pub(crate) fn owns(&self, generation: u64) -> bool {
        self.lock().generation == generation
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

fn step(machine: &mut StateMachine, input: StateInput) -> Result<Change, TransitionError> {
    let from = machine.state();
    let to = machine.handle(input)?;
    Ok(Change { from, to })
}

fn epoch_millis() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
