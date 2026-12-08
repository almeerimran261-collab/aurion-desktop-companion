//! The command pipeline: text → router → safety → actions, with state, events and audit.
//!
//! `Assistant` takes `&self` everywhere. The state lock is never held while the OS is
//! called or while a reply is spoken, so a second `submit` during a running command is
//! rejected (not queued) and `cancel` can run at any time.
//!
//! Voice commands (`submit_voice`) are untrusted text exactly like typed ones: they go
//! through the same router, safety check, actions and audit log. Only voice commands are
//! spoken back.
//!
//! A validated action runs at once, unless `safety::needs_confirmation` says it is a system
//! tool or an installer: then it is put to the user as a question, however it arrived.
//!
//! The installed-app list is kept beside the Settings config and added to it for each
//! command, so changing Settings never loses it. It is only read through the lister, with no
//! lock held, and is never logged, sent or stored.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use actions::OsAdapter;
use contracts::{ActionResult, AssistantEvent, AssistantState, InstalledApp, Intent};
use safety::{AuditEntry, AuditLog, SafetyConfig, SafetyError, Source};
use voice::TtsEngine;

use crate::cloud::{Cloud, Pending, CONFIRM_TIMEOUT};
use crate::fallback::is_lone_reply;
use crate::state::{StateInput, StateMachine, TransitionError};

/// Reads the installed-app list. It may block for a moment; it is never called with a lock
/// held.
pub type AppLister = Box<dyn Fn() -> io::Result<Vec<InstalledApp>> + Send + Sync>;

const AUDIT_INPUT_MAX_CHARS: usize = 1000;
/// The audit decision of an action that ran without a question.
pub(crate) const RUN_AT_ONCE: &str = "auto";
/// A typed or spoken command cancelled before it ran or its question was shown.
pub(crate) const CANCELLED_MESSAGE: &str = "Cancelled, so nothing was opened.";
const BUSY_MESSAGE: &str = "I'm busy with another command. Try again in a moment.";
const NOT_LISTENING_MESSAGE: &str = "I'm not listening. Hold the talk key and try again.";
/// A typed "yes" or "no" that dropped an open question: only the buttons answer one.
const USE_BUTTONS_MESSAGE: &str =
    "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons.";
pub(crate) const NOT_UNDERSTOOD_MESSAGE: &str = "I didn't understand that. Try \"open notepad\", \"open folder D:\\work\" or \"go to github.com\".";

pub type EventSink = Box<dyn Fn(AssistantEvent) + Send + Sync>;

/// The state machine plus a generation counter. `cancel` bumps the generation, so a command
/// that was cancelled while it ran can never change the state of (or emit a result for) a
/// command started after the cancel.
///
/// `pending` is the open question (about a typed, spoken or suggested system tool) while
/// (and only while) the state is `Confirming`: every
/// way out of `Confirming` takes it under the same lock. Settling a question (Yes, No, a
/// drop) does not bump the generation, so once the suggesting command has asked, it must
/// make no further `transition_if_owner` call: it would still look like the owner.
pub(crate) struct Inner {
    pub(crate) machine: StateMachine,
    pub(crate) generation: u64,
    pub(crate) pending: Option<Pending>,
    /// The id the next question gets. Ids only ever increase.
    pub(crate) next_id: u32,
}

impl Inner {
    /// Take the open question if `id` is `None` or names it. The state is left alone.
    pub(crate) fn take_pending(&mut self, id: Option<u32>) -> Option<Pending> {
        match (&self.pending, id) {
            (Some(pending), Some(id)) if pending.id != id => None,
            _ => self.pending.take(),
        }
    }

    /// Drop the open question, if any, and leave `Confirming` for `Idle`.
    pub(crate) fn drop_question(&mut self) -> Option<(Pending, Change)> {
        let pending = self.take_pending(None)?;
        let change = step(&mut self.machine, StateInput::Cancel).ok()?;
        Some((pending, change))
    }

    /// As `drop_question`, but only for a question about a cloud suggestion.
    pub(crate) fn drop_cloud_question(&mut self) -> Option<(Pending, Change)> {
        if !self.pending.as_ref().is_some_and(Pending::is_suggestion) {
            return None;
        }
        self.drop_question()
    }
}

/// The last installed-app list read, and how the newest reading went.
#[derive(Default)]
struct Apps {
    list: Arc<Vec<InstalledApp>>,
    /// The newest reading failed: `list` is what an earlier one found, if any.
    unreadable: bool,
    /// The reading `list` and `unreadable` come from. A slower, older reading never
    /// overwrites a newer one.
    reading: u64,
}

pub struct Assistant {
    inner: Mutex<Inner>,
    config: RwLock<SafetyConfig>,
    apps: RwLock<Apps>,
    app_lister: Option<AppLister>,
    /// The number the next reading of the list gets.
    next_reading: AtomicU64,
    pub(crate) os: Box<dyn OsAdapter + Send + Sync>,
    audit: AuditLog,
    pub(crate) emit: EventSink,
    speaker: Option<Box<dyn TtsEngine>>,
    speak_replies: AtomicBool,
    pub(crate) cloud: Option<Cloud>,
    /// Whether the window can be seen. Never called with a lock held.
    pub(crate) window_visible: Box<dyn Fn() -> bool + Send + Sync>,
    pub(crate) confirm_timeout: Duration,
}

pub(crate) struct Change {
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
                pending: None,
                next_id: 1,
            }),
            config: RwLock::new(config),
            apps: RwLock::default(),
            app_lister: None,
            next_reading: AtomicU64::new(1),
            os,
            audit,
            emit,
            speaker: None,
            speak_replies: AtomicBool::new(true),
            cloud: None,
            window_visible: Box::new(|| true),
            confirm_timeout: CONFIRM_TIMEOUT,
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

    /// How to read the installed-app list. Nothing is read until `refresh_apps`, or until a
    /// command names an app that is not known.
    pub fn with_app_lister(mut self, lister: AppLister) -> Self {
        self.app_lister = Some(lister);
        self
    }

    /// Read the installed-app list again and keep it for the next commands. No lock is held
    /// while it is read, so commands and `cancel` go on meanwhile. If the reading fails, the
    /// list read before is kept. Does nothing without a lister.
    pub fn refresh_apps(&self) {
        let Some(lister) = &self.app_lister else {
            return;
        };
        let reading = self.next_reading.fetch_add(1, Ordering::SeqCst);
        let listed = lister();
        let mut apps = self.apps.write().unwrap_or_else(PoisonError::into_inner);
        if reading < apps.reading {
            return;
        }
        apps.reading = reading;
        match listed {
            Ok(list) => {
                apps.list = Arc::new(list);
                apps.unreadable = false;
            }
            // Only the error: the list itself is never logged.
            Err(err) => {
                eprintln!("milo: could not read the installed apps: {err}");
                apps.unreadable = true;
            }
        }
    }

    /// Replace the allowlist. Takes effect from the next command; a command already running
    /// keeps the config it started with. The installed-app list is kept: whatever
    /// `config.installed` holds is ignored.
    pub fn set_config(&self, config: SafetyConfig) {
        *self.config.write().unwrap_or_else(PoisonError::into_inner) = config;
    }

    pub fn state(&self) -> AssistantState {
        self.lock().machine.state()
    }

    /// Run one typed command to completion and report exactly what happened. An open
    /// question is dropped first, so the new command never runs from `Confirming`.
    pub fn submit(&self, text: &str) -> ActionResult {
        let (changes, dropped, began) = {
            let mut inner = self.lock();
            let mut changes = Vec::new();
            // Recover from a previous failure; harmless (and ignored) in any other state.
            if let Ok(change) = step(&mut inner.machine, StateInput::Reset) {
                changes.push(change);
            }
            let dropped = inner.drop_question().map(|(pending, change)| {
                changes.push(change);
                pending
            });
            (changes, dropped, begin(&mut inner))
        };
        let dropped_question = dropped.is_some();
        if let Some(pending) = dropped {
            self.stop_speech();
            self.settle_dropped(pending);
        }
        for change in changes {
            self.emit_change(change);
        }

        match began {
            Ok((began, generation)) => {
                self.process(text, began, generation, false, dropped_question)
            }
            Err(_) => self.reject(text, BUSY_MESSAGE),
        }
    }

    /// Push-to-talk was pressed. `Idle` or `Error` becomes `Listening`; a repeated press
    /// while already `Listening` (key auto-repeat) changes nothing. A press while `Speaking`
    /// stops the speech, disowns that command and listens. A press while `Confirming` drops
    /// the question (nothing runs) and listens. Refused while `Processing`.
    pub fn start_listening(&self) -> Result<(), String> {
        let busy = || BUSY_MESSAGE.to_string();
        let (changes, interrupted_speech, dropped) = {
            let mut inner = self.lock();
            let mut changes = Vec::new();
            let mut interrupted_speech = false;
            let mut dropped = None;
            match inner.machine.state() {
                AssistantState::Listening => return Ok(()),
                AssistantState::Processing => return Err(busy()),
                AssistantState::Confirming => {
                    let (pending, change) = inner.drop_question().ok_or_else(busy)?;
                    changes.push(change);
                    dropped = Some(pending);
                    // The question may still be being read aloud.
                    interrupted_speech = true;
                }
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
            (changes, interrupted_speech, dropped)
        };
        if interrupted_speech {
            self.stop_speech();
        }
        if let Some(pending) = dropped {
            self.settle_dropped(pending);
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
    ///
    /// While `Confirming` the transcript is refused as not listening and the question stays
    /// open: speech can never answer a question, and listening again would have dropped it.
    pub fn submit_voice(&self, text: &str) -> ActionResult {
        match self.begin_from_listening() {
            Ok((began, generation)) => self.process(text, began, generation, true, false),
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
        let (change, dropped) = {
            let mut inner = self.lock();
            inner.generation += 1;
            let dropped = inner.take_pending(None);
            (step(&mut inner.machine, StateInput::Cancel).ok(), dropped)
        };
        // The generation is bumped first: a speaker does not remember a stop issued before
        // `speak` is entered, so a command about to speak must see it is no longer the owner.
        self.stop_speech();
        if let Some(pending) = dropped {
            self.settle_dropped(pending);
        }
        if let Some(change) = change {
            self.emit_change(change);
        }
    }

    /// The shared tail of `submit` and `submit_voice`, once the command owns the state.
    /// `dropped_question`: starting this command dropped an open question.
    fn process(
        &self,
        text: &str,
        began: Change,
        generation: u64,
        voice: bool,
        dropped_question: bool,
    ) -> ActionResult {
        (self.emit)(AssistantEvent::CommandReceived {
            text: text.to_string(),
        });
        self.emit_change(began);

        let intent = router::parse(text);
        // A typed "yes" does not answer the question it dropped, and is never sent.
        if dropped_question && is_lone_reply(text) {
            let result = ActionResult::Failed {
                reason: USE_BUTTONS_MESSAGE.into(),
            };
            self.record_audit(text, &intent, &result);
            return self.finish(generation, &intent, result, voice);
        }
        // A newly installed app works without a restart. Before the cloud is considered, so
        // an app on this PC is never sent.
        self.reread_if_unknown(&intent);
        let result = match self.model_for(&intent) {
            Some(Ok(model)) => return self.ask_model(model, text, &intent, generation, voice),
            // The model would have been asked, but no usable key is saved: nothing is sent.
            Some(Err(reason)) => ActionResult::Failed { reason },
            None => return self.run(text, &intent, generation, voice),
        };
        self.record_audit(text, &intent, &result);
        self.finish(generation, &intent, result, voice)
    }

    /// Read the installed-app list once more if `intent` names an app found nowhere.
    fn reread_if_unknown(&self, intent: &Intent) {
        if self.app_lister.is_none() || !matches!(intent, Intent::OpenApp { .. }) {
            return;
        }
        if let Err(SafetyError::UnknownApp(_)) = safety::validate(intent, &self.current_config()) {
            self.refresh_apps();
        }
    }

    /// What to tell the user about a refusal. An unknown app is not called missing when the
    /// installed-app list could not be read.
    pub(crate) fn refusal(&self, err: SafetyError) -> String {
        match err {
            SafetyError::UnknownApp(name) if self.apps_unreadable() => {
                format!("I couldn't read your installed apps, so I can't open \"{name}\".")
            }
            err => err.to_string(),
        }
    }

    fn apps_unreadable(&self) -> bool {
        self.apps
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .unreadable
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
            // A question never finishes its command; if one did, nothing ran, so not success.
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

    /// The speaker, if one exists and spoken replies are on.
    pub(crate) fn voice_out(&self) -> Option<&dyn TtsEngine> {
        if !self.speak_replies.load(Ordering::SeqCst) {
            return None;
        }
        self.speaker.as_deref()
    }

    /// Read the reply aloud if spoken replies are on, a speaker exists and the command still
    /// owns the state. No lock is held while speaking. Speech errors never change the result.
    fn speak_reply(&self, generation: u64, result: &ActionResult) {
        let reply = match result {
            ActionResult::Ok { message } => message,
            ActionResult::Failed { reason } => reason,
            ActionResult::Answer { text } => text,
            ActionResult::NeedsConfirmation => return,
        };
        let Some(speaker) = self.voice_out() else {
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
            eprintln!("milo: could not speak the reply: {err}");
        }
    }

    pub(crate) fn stop_speech(&self) {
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

    /// The Settings config with the installed-app list last read.
    pub(crate) fn current_config(&self) -> SafetyConfig {
        let mut config = self
            .config
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        config.installed = Arc::clone(
            &self
                .apps
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .list,
        );
        config
    }

    /// Handle a command the rules understood (or could not) without the model: run it at
    /// once, ask about it, or say why not. No lock is held while the action runs.
    fn run(&self, text: &str, intent: &Intent, generation: u64, voice: bool) -> ActionResult {
        let refused = |reason: String, audited: Option<String>| {
            let result = ActionResult::Failed { reason };
            let logged =
                audited.map_or_else(|| result.clone(), |reason| ActionResult::Failed { reason });
            self.record_audit(text, intent, &logged);
            self.finish(generation, intent, result, voice)
        };
        let action = match intent {
            Intent::Cancel => {
                let result = ActionResult::Ok {
                    message: "Cancelled.".into(),
                };
                self.record_audit(text, intent, &result);
                return self.finish(generation, intent, result, voice);
            }
            Intent::Unknown { .. } => return refused(NOT_UNDERSTOOD_MESSAGE.into(), None),
            _ => match safety::validate(intent, &self.current_config()) {
                Ok(action) => action,
                Err(err) => {
                    let audited = audited_refusal(&err);
                    return refused(self.refusal(err), audited);
                }
            },
        };
        if safety::needs_confirmation(&action) {
            return self.ask_about(text, intent, action, generation, voice);
        }
        // Cancelled before the launch started: nothing runs. A cancel from here on disowns
        // the command but cannot stop the launch. No lock is held while it runs.
        if !self.owns(generation) {
            let dropped = ActionResult::Failed {
                reason: CANCELLED_MESSAGE.into(),
            };
            self.record_audit_from(text, intent, &dropped, Source::Rules, Some("dropped"));
            return dropped;
        }
        let result = actions::execute(&action, self.os.as_ref());
        self.record_audit_from(text, intent, &result, Source::Rules, Some(RUN_AT_ONCE));
        self.finish(generation, intent, result, voice)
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
            eprintln!("milo: could not write audit log: {err}");
        }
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
    pub(crate) fn transition_if_owner(&self, generation: u64, input: StateInput) -> Option<Change> {
        let mut inner = self.lock();
        if inner.generation != generation {
            return None;
        }
        step(&mut inner.machine, input).ok()
    }

    pub(crate) fn owns(&self, generation: u64) -> bool {
        self.lock().generation == generation
    }

    pub(crate) fn emit_change(&self, change: Change) {
        if change.from != change.to {
            (self.emit)(AssistantEvent::StateChanged { state: change.to });
        }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What the audit log records instead of a refusal's text, when that text would name
/// installed apps: only how many matched. `None`: record the text shown.
pub(crate) fn audited_refusal(err: &SafetyError) -> Option<String> {
    match err {
        SafetyError::AmbiguousApp { count, .. } => {
            Some(format!("Several apps matched ({count}); nothing opened."))
        }
        _ => None,
    }
}

/// Start a typed command and return the generation that owns it.
fn begin(inner: &mut Inner) -> Result<(Change, u64), TransitionError> {
    // A typed command never runs over an open microphone: the listen belongs to the
    // voice command (or its cancel). Voice commands use `begin_from_listening`. Nor does it
    // run over an open question: the caller drops that first.
    let state = inner.machine.state();
    if matches!(
        state,
        AssistantState::Listening | AssistantState::Confirming
    ) {
        return Err(TransitionError {
            state,
            input: StateInput::BeginProcessing,
        });
    }
    let change = step(&mut inner.machine, StateInput::BeginProcessing)?;
    Ok((change, inner.generation))
}

pub(crate) fn step(
    machine: &mut StateMachine,
    input: StateInput,
) -> Result<Change, TransitionError> {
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
