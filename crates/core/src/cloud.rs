//! The part of the pipeline that asks the cloud model about sentences the rules don't handle.
//!
//! No lock is held while the provider is called, so `cancel` and later commands run as usual;
//! a reply to a command that was disowned meanwhile is ignored. Answer text is never audited,
//! and the history lives in memory only.
//!
//! A suggested action never runs on the model's word. It becomes an `Intent` and passes
//! `safety::validate` (a refusal is shown and nothing runs). The validated `Action` then runs
//! at once, but only if the command was not cancelled, cloud use is still on and the window
//! can be seen, all checked again right before it runs. A system tool or installer
//! (`safety::needs_confirmation`) is put to the user as a question instead, as it is when
//! typed or spoken.
//!
//! Only `confirm` with a question's id runs it, at most once, after validating again. Every
//! other way out of `Confirming` drops it. The questions live here whatever their source.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use contracts::{Action, ActionResult, AssistantEvent, Confirmation, Intent};
use llm::{
    Exchange, KeyStatus, LlmError, LlmProvider, LlmReply, LlmRequest, ReplyKind, MAX_HISTORY,
    MAX_SENTENCE_CHARS,
};
use safety::Source;

use crate::fallback::{needs_model, suggested_intent};
use crate::known_folders::KnownFolders;
use crate::pipeline::{audited_refusal, step, Assistant, CANCELLED_MESSAGE, RUN_AT_ONCE};
use crate::state::StateInput;

/// How long a question stays open.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);

const ANSWERED_MESSAGE: &str = "Answered.";
const DROPPED_MESSAGE: &str = "Cancelled, so I ignored Groq's reply.";
const CLOUD_OFF_MESSAGE: &str = "Cloud use was turned off, so I ignored Groq's reply.";
const NO_LONGER_OPEN_MESSAGE: &str = "That question is no longer open.";
const CHANGED_MESSAGE: &str = "That changed since I asked, so I didn't run it.";
const HIDDEN_MESSAGE: &str = "I dropped a suggestion because the window was hidden.";
/// A question about a typed or spoken command, dropped because the window was hidden.
const HIDDEN_QUESTION_MESSAGE: &str = "I dropped the question because the window was hidden.";
/// A sentence whose command was cancelled before it was sent.
const NOT_SENT_MESSAGE: &str = "Cancelled, so nothing was sent to Groq.";
/// Added to what a suggestion run at once opened.
const SUGGESTED_BY: &str = "(suggested by Groq)";
const EXPIRED_MESSAGE: &str = "I stopped waiting, so nothing was opened.";
const DECLINED_MESSAGE: &str = "Okay, I didn't open it.";
/// The audited outcome of a question dropped by cancel, a new command, push-to-talk or
/// turning cloud use off.
const QUESTION_DROPPED_MESSAGE: &str = "I dropped the question, so nothing was opened.";
const OUT_OF_IDS_MESSAGE: &str = "I can't ask any more questions until Milo restarts.";
const NO_KEY_MESSAGE: &str = "Cloud use is on, but no Groq API key is saved. Add it in Settings.";

pub(crate) struct Cloud {
    provider: Box<dyn LlmProvider>,
    folders: KnownFolders,
    enabled: AtomicBool,
    /// Bumped by every `set_cloud_enabled(false)`, so a reply asked for before cloud use was
    /// turned off is dropped even if it was turned on again meanwhile.
    switched_off: AtomicU64,
    history: Mutex<History>,
}

/// Why a validated suggestion was not asked.
enum NotAsked {
    Cancelled,
    CloudOff,
    OutOfIds,
}

#[derive(Default)]
struct History {
    /// Bumped by every clear, so an exchange asked before it is not stored after it.
    epoch: u64,
    /// Oldest first, at most `MAX_HISTORY`.
    exchanges: VecDeque<Exchange>,
}

/// A validated action waiting for the user's answer (or, for a suggestion run at once, for
/// its last checks).
pub(crate) struct Pending {
    pub(crate) id: u32,
    /// The typed, spoken or suggested intent, validated again on Yes.
    intent: Intent,
    /// What was shown, and the only thing Yes may run.
    action: Action,
    /// For a cloud suggestion: the exchange, remembered with its outcome word once settled,
    /// and the history epoch it belongs to. `None` for a typed or spoken command.
    exchange: Option<(Exchange, u64)>,
    /// The user's sentence, for the audit log.
    input: String,
    asked_at: Instant,
}

impl Pending {
    pub(crate) fn is_suggestion(&self) -> bool {
        self.exchange.is_some()
    }

    fn source(&self) -> Source {
        if self.is_suggestion() {
            Source::Cloud
        } else {
            Source::Rules
        }
    }

    /// Why it was dropped when the window was hidden.
    fn hidden_message(&self) -> &'static str {
        if self.is_suggestion() {
            HIDDEN_MESSAGE
        } else {
            HIDDEN_QUESTION_MESSAGE
        }
    }

    /// Why it was dropped when its command was cancelled before the question was shown.
    fn cancelled_message(&self) -> &'static str {
        if self.is_suggestion() {
            DROPPED_MESSAGE
        } else {
            CANCELLED_MESSAGE
        }
    }
}

/// The command a reply belongs to.
#[derive(Clone, Copy)]
struct Command<'a> {
    text: &'a str,
    intent: &'a Intent,
    generation: u64,
    voice: bool,
}

impl Cloud {
    /// A mark to pass to `still_on` later.
    fn on_mark(&self) -> u64 {
        self.switched_off.load(Ordering::SeqCst)
    }

    /// Whether cloud use is on and has not been turned off since `mark` was taken.
    fn still_on(&self, mark: u64) -> bool {
        self.enabled.load(Ordering::SeqCst) && self.switched_off.load(Ordering::SeqCst) == mark
    }

    fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn clear(&self) {
        let mut history = self.history();
        history.epoch += 1;
        history.exchanges.clear();
    }

    fn remember(&self, epoch: u64, exchange: Exchange) {
        let mut history = self.history();
        if history.epoch != epoch {
            return;
        }
        history.exchanges.push_back(exchange);
        while history.exchanges.len() > MAX_HISTORY {
            history.exchanges.pop_front();
        }
    }
}

impl Assistant {
    /// Give the assistant a cloud model. It stays unused until `set_cloud_enabled(true)`.
    pub fn with_cloud(mut self, provider: Box<dyn LlmProvider>, folders: KnownFolders) -> Self {
        self.cloud = Some(Cloud {
            provider,
            folders,
            enabled: AtomicBool::new(false),
            switched_off: AtomicU64::new(0),
            history: Mutex::default(),
        });
        self
    }

    /// How to tell whether the window can be seen. A suggestion that arrives while it cannot
    /// is dropped, not asked. Called with no lock held. By default the window counts as seen.
    pub fn with_window_visible(mut self, visible: Box<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.window_visible = visible;
        self
    }

    /// How long a question can still be confirmed. By default `CONFIRM_TIMEOUT`.
    pub fn with_confirm_timeout(mut self, timeout: Duration) -> Self {
        self.confirm_timeout = timeout;
        self
    }

    /// Turn cloud use on or off. Turning it off also drops an open question about a cloud
    /// suggestion and forgets the conversation. A question about a typed or spoken command
    /// stays open.
    pub fn set_cloud_enabled(&self, on: bool) {
        let Some(cloud) = &self.cloud else {
            return;
        };
        cloud.enabled.store(on, Ordering::SeqCst);
        if on {
            return;
        }
        // Before the question is dropped: a suggestion checks this under the state lock.
        cloud.switched_off.fetch_add(1, Ordering::SeqCst);
        let dropped = self.lock().drop_cloud_question();
        if let Some((pending, change)) = dropped {
            self.stop_speech();
            self.settle_dropped(pending);
            self.emit_change(change);
        }
        cloud.clear();
    }

    /// Forget the conversation with the model.
    pub fn clear_chat(&self) {
        if let Some(cloud) = &self.cloud {
            cloud.clear();
        }
    }

    /// The user said Yes to question `id`. It runs only if that question is still open, has
    /// not timed out, and validates to exactly the action that was shown.
    pub fn confirm(&self, id: u32) -> ActionResult {
        // Take-and-check under one lock, so two Yes clicks cannot both run it.
        let taken = {
            let mut inner = self.lock();
            match inner.take_pending(Some(id)) {
                None => None,
                Some(pending) if pending.asked_at.elapsed() >= self.confirm_timeout => {
                    let change = step(&mut inner.machine, StateInput::Cancel).ok();
                    Some(Err((pending, change)))
                }
                Some(pending) => {
                    let began = step(&mut inner.machine, StateInput::BeginProcessing).ok();
                    Some(Ok((pending, began, inner.generation)))
                }
            }
        };
        let no_longer_open = failed(NO_LONGER_OPEN_MESSAGE);
        match taken {
            None => no_longer_open,
            Some(Err((pending, change))) => {
                self.stop_speech();
                self.settle(pending, "dropped", &no_longer_open, "dropped");
                self.end_with(change, &no_longer_open);
                no_longer_open
            }
            // `pending` exists only while `Confirming`, which can always begin processing.
            // If it ever fails, leave `Confirming` anyway so it is not stranded.
            Some(Ok((pending, None, _))) => {
                let change = self.lock_step(StateInput::Cancel);
                self.settle(pending, "dropped", &no_longer_open, "dropped");
                self.end_with(change, &no_longer_open);
                no_longer_open
            }
            Some(Ok((pending, Some(began), generation))) => {
                self.stop_speech();
                self.emit_change(began);
                let (result, word, decision) =
                    match safety::validate(&pending.intent, &self.current_config()) {
                        Ok(action) if action == pending.action => {
                            let result = actions::execute(&action, self.os.as_ref());
                            let word = match result {
                                ActionResult::Ok { .. } => "confirmed",
                                _ => "failed",
                            };
                            (result, word, "confirmed")
                        }
                        _ => (failed(CHANGED_MESSAGE), "refused", "refused"),
                    };
                let intent = pending.intent.clone();
                self.settle(pending, word, &result, decision);
                self.finish(generation, &intent, result, false)
            }
        }
    }

    /// The user said No to question `id`. Nothing runs.
    pub fn decline(&self, id: u32) -> ActionResult {
        let taken = {
            let mut inner = self.lock();
            inner.take_pending(Some(id)).map(|pending| {
                (
                    pending,
                    step(&mut inner.machine, StateInput::ActionSucceeded),
                )
            })
        };
        let Some((pending, change)) = taken else {
            return failed(NO_LONGER_OPEN_MESSAGE);
        };
        self.stop_speech();
        let declined = ActionResult::Ok {
            message: DECLINED_MESSAGE.into(),
        };
        self.settle(pending, "declined", &declined, "declined");
        self.end_with(change.ok(), &declined);
        declined
    }

    /// Question `id` timed out. Nothing runs; a different or settled question is left alone.
    pub fn expire(&self, id: u32) {
        self.end_question(Some(id), |_| EXPIRED_MESSAGE);
    }

    /// The window was hidden: drop whatever question is open. Nothing runs.
    pub fn drop_pending(&self) {
        self.end_question(None, Pending::hidden_message);
    }

    /// `Some` if this intent should go to the model. `Ok`: the model to ask and the message
    /// the user would get without it. `Err`: no usable key is saved, so nothing is sent; the
    /// failure reason says so. The key store is only read for such a sentence.
    pub(crate) fn model_for(&self, intent: &Intent) -> Option<Result<(&Cloud, String), String>> {
        let cloud = self.cloud.as_ref()?;
        if !cloud.enabled.load(Ordering::SeqCst) {
            return None;
        }
        let config = self.current_config();
        let mut reason = needs_model(intent, &config)?;
        // An app not found because the list could not be read is not called unknown.
        if let (Intent::OpenApp { .. }, Err(err)) = (intent, safety::validate(intent, &config)) {
            reason = self.refusal(err);
        }
        Some(match cloud.provider.key_status() {
            KeyStatus::Ready => Ok((cloud, reason)),
            KeyStatus::Missing => Err(format!("{reason} {NO_KEY_MESSAGE}")),
            KeyStatus::Unreadable => Err(format!("{reason} {}", LlmError::KeyUnreadable)),
        })
    }

    /// Ask the model about `text` and finish the command with whatever it says. A suggestion
    /// does not finish it: it becomes a question (`NeedsConfirmation`) or is refused.
    pub(crate) fn ask_model(
        &self,
        (cloud, local_reason): (&Cloud, String),
        text: &str,
        intent: &Intent,
        generation: u64,
        voice: bool,
    ) -> ActionResult {
        let sentence: String = text.chars().take(MAX_SENTENCE_CHARS).collect();
        let mark = cloud.on_mark();
        // Turned off since the model was chosen: nothing is sent.
        if !cloud.still_on(mark) {
            return self.drop_after_off(text, intent, generation);
        }
        let audit = |outcome: &ActionResult, decision: &str| {
            self.record_audit_from(text, intent, outcome, Source::Cloud, Some(decision));
        };
        // Cancelled before the request was built (while the app list was read, say):
        // nothing is sent.
        if !self.owns(generation) {
            let dropped = failed(NOT_SENT_MESSAGE);
            audit(&dropped, "dropped");
            return dropped;
        }
        let (request, epoch) = self.request_for(cloud, sentence);
        let reply = cloud.provider.ask(&request);

        // Cancelled while we waited: the reply is not shown, spoken, run or remembered. The
        // caller gets a result too, so it must not carry the reply either.
        if !self.owns(generation) {
            let dropped = failed(DROPPED_MESSAGE);
            audit(&dropped, "dropped");
            return dropped;
        }
        // Turned off while we waited: neither the reply nor a cloud error is shown, spoken,
        // asked or remembered, but this command still ends.
        if !cloud.still_on(mark) {
            return self.drop_after_off(text, intent, generation);
        }

        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                let reason = match intent {
                    Intent::Unknown { .. } => error.to_string(),
                    _ => format!("{local_reason} {error}"),
                };
                let failed = failed(reason);
                audit(&failed, "failed");
                return self.finish(generation, intent, failed, voice);
            }
        };
        let exchange = Exchange {
            user: request.sentence,
            reply: reply.history_text(),
            outcome: "shown",
        };
        let command = Command {
            text,
            intent,
            generation,
            voice,
        };
        if !matches!(reply.kind, ReplyKind::Answer) {
            return self.suggest(cloud, &reply, exchange, (epoch, mark), command);
        }

        audit(
            &ActionResult::Ok {
                message: ANSWERED_MESSAGE.into(),
            },
            "answered",
        );
        cloud.remember(epoch, exchange);
        self.finish(
            generation,
            intent,
            ActionResult::Answer { text: reply.value },
            voice,
        )
    }

    /// Validate a suggestion and, if it passes, run it at once or ask the user about it.
    fn suggest(
        &self,
        cloud: &Cloud,
        reply: &LlmReply,
        exchange: Exchange,
        (epoch, mark): (u64, u64),
        command: Command<'_>,
    ) -> ActionResult {
        // `audited`: what the audit log records instead of `reason`, if anything.
        let refuse =
            |intent: &Intent, reason: String, audited: Option<String>, exchange: Exchange| {
                let refused = failed(reason);
                self.record_audit_from(
                    command.text,
                    intent,
                    &audited.map_or_else(|| refused.clone(), failed),
                    Source::Cloud,
                    Some("refused"),
                );
                cloud.remember(
                    epoch,
                    Exchange {
                        outcome: "refused",
                        ..exchange
                    },
                );
                self.finish(command.generation, command.intent, refused, command.voice)
            };
        let suggested = match suggested_intent(reply, &cloud.folders) {
            Ok(suggested) => suggested,
            Err(reason) => return refuse(command.intent, reason, None, exchange),
        };
        let action = match safety::validate(&suggested, &self.current_config()) {
            Ok(action) => action,
            // Named apps are matched on this PC, as typed ones are, and refused the same way.
            Err(err) => {
                let audited = audited_refusal(&err);
                return refuse(&suggested, self.refusal(err), audited, exchange);
            }
        };
        let pending = Pending {
            id: 0,
            intent: suggested,
            action,
            exchange: Some((exchange, epoch)),
            input: command.text.to_string(),
            asked_at: Instant::now(),
        };
        if safety::needs_confirmation(&pending.action) {
            self.ask_user(pending, command, Some((cloud, mark)))
        } else {
            self.run_suggestion(pending, cloud, mark, command)
        }
    }

    /// Run a validated suggestion that needs no Yes, after checking again, right before it
    /// runs, that its command still owns the state, cloud use is still on and the window can
    /// be seen. Once those pass the launch is committed: a cancel from then on disowns the
    /// command (no state change or result is announced) but does not stop the launch. No
    /// lock is held while it runs.
    fn run_suggestion(
        &self,
        pending: Pending,
        cloud: &Cloud,
        mark: u64,
        command: Command<'_>,
    ) -> ActionResult {
        // First, as it takes no lock and may take a moment.
        if !(self.window_visible)() {
            return self.drop_unasked(pending, command.generation, HIDDEN_MESSAGE);
        }
        let (owner, on) = {
            let inner = self.lock();
            (inner.generation == command.generation, cloud.still_on(mark))
        };
        if !owner {
            let dropped = failed(DROPPED_MESSAGE);
            self.settle(pending, "dropped", &dropped, "dropped");
            return dropped;
        }
        if !on {
            return self.drop_after_off(&pending.input, &pending.intent, command.generation);
        }
        let (result, word) = match actions::execute(&pending.action, self.os.as_ref()) {
            ActionResult::Ok { message } => (
                ActionResult::Ok {
                    message: format!("{message} {SUGGESTED_BY}"),
                },
                "opened",
            ),
            other => (other, "failed"),
        };
        self.settle(pending, word, &result, RUN_AT_ONCE);
        self.finish(command.generation, command.intent, result, command.voice)
    }

    /// Ask about a typed or spoken command whose action needs a Yes. Ends like a suggestion
    /// put as a question: `NeedsConfirmation`, or dropped if it cannot be shown.
    pub(crate) fn ask_about(
        &self,
        text: &str,
        intent: &Intent,
        action: Action,
        generation: u64,
        voice: bool,
    ) -> ActionResult {
        let pending = Pending {
            id: 0,
            intent: intent.clone(),
            action,
            exchange: None,
            input: text.to_string(),
            asked_at: Instant::now(),
        };
        let command = Command {
            text,
            intent,
            generation,
            voice,
        };
        self.ask_user(pending, command, None)
    }

    /// Put `pending` to the user, if its command still owns the state and, for a
    /// suggestion, cloud use is still on (`cloud`: the cloud and the mark taken before
    /// asking the model).
    fn ask_user(
        &self,
        mut pending: Pending,
        command: Command<'_>,
        cloud: Option<(&Cloud, u64)>,
    ) -> ActionResult {
        let shown = Shown::of(&pending.intent, &pending.action);
        let hidden = pending.hidden_message();
        if !(self.window_visible)() {
            return self.drop_unasked(pending, command.generation, hidden);
        }

        let asked = {
            let mut inner = self.lock();
            let next = inner.next_id.checked_add(1);
            if inner.generation != command.generation {
                Err((pending, NotAsked::Cancelled))
            } else if cloud.is_some_and(|(cloud, mark)| !cloud.still_on(mark)) {
                // Checked under the lock `set_cloud_enabled(false)` takes to drop a question,
                // after it bumps the mark: either it sees this question or we see the mark.
                Err((pending, NotAsked::CloudOff))
            } else if let Some(next) = next {
                match step(&mut inner.machine, StateInput::AwaitConfirmation) {
                    Ok(change) => {
                        pending.id = inner.next_id;
                        inner.next_id = next;
                        let id = pending.id;
                        pending.asked_at = Instant::now();
                        inner.pending = Some(pending);
                        Ok((id, change))
                    }
                    Err(_) => Err((pending, NotAsked::OutOfIds)),
                }
            } else {
                Err((pending, NotAsked::OutOfIds))
            }
        };
        let (id, change) = match asked {
            Ok(asked) => asked,
            // Cancelled since the ownership check above: as for any late reply.
            Err((pending, NotAsked::Cancelled)) => {
                let dropped = failed(pending.cancelled_message());
                self.settle(pending, "dropped", &dropped, "dropped");
                return dropped;
            }
            Err((pending, NotAsked::CloudOff)) => {
                return self.drop_after_off(&pending.input, &pending.intent, command.generation);
            }
            Err((pending, NotAsked::OutOfIds)) => {
                return self.drop_unasked(pending, command.generation, OUT_OF_IDS_MESSAGE);
            }
        };
        self.emit_change(change);
        (self.emit)(AssistantEvent::ConfirmRequested {
            confirmation: Confirmation {
                id,
                question: shown.question.into(),
                detail: shown.detail,
            },
        });

        // Hidden while we were asking: drop it rather than wait unseen.
        if !(self.window_visible)() && self.end_question(Some(id), |_| hidden) {
            return failed(hidden);
        }
        if command.voice {
            self.speak_question(id, &shown.name);
        }
        ActionResult::NeedsConfirmation
    }

    /// A reply that arrived after cloud use was turned off: audited as dropped, nothing else
    /// kept, and the command ends in `Idle` with the UI told.
    fn drop_after_off(&self, text: &str, intent: &Intent, generation: u64) -> ActionResult {
        let dropped = failed(CLOUD_OFF_MESSAGE);
        self.record_audit_from(text, intent, &dropped, Source::Cloud, Some("dropped"));
        if let Some(change) = self.transition_if_owner(generation, StateInput::Cancel) {
            self.end_with(Some(change), &dropped);
        }
        dropped
    }

    /// Apply `input` to the state machine, if it is allowed now.
    fn lock_step(&self, input: StateInput) -> Option<crate::pipeline::Change> {
        step(&mut self.lock().machine, input).ok()
    }

    /// Drop a validated action before it ran or was asked about, and finish the command.
    fn drop_unasked(&self, pending: Pending, generation: u64, reason: &str) -> ActionResult {
        let dropped = failed(reason);
        self.settle(pending, "dropped", &dropped, "dropped");
        if let Some(change) = self.transition_if_owner(generation, StateInput::Cancel) {
            self.end_with(Some(change), &dropped);
        }
        dropped
    }

    /// For a spoken command, read the question's short form aloud, without changing the
    /// state, if the question is still open. The screen stays the exact record.
    fn speak_question(&self, id: u32, name: &str) {
        let Some(speaker) = self.voice_out() else {
            return;
        };
        if self.lock().pending.as_ref().map(|p| p.id) != Some(id) {
            return;
        }
        let text = voice::speakable(&format!("Open {name}? Check the window."));
        if let Err(err) = speaker.speak(&text) {
            eprintln!("milo: could not speak the question: {err}");
        }
    }

    /// Drop question `id` (any question for `None`), return to `Idle` and announce the
    /// `reason` for it. False if there was no such question.
    fn end_question(&self, id: Option<u32>, reason: impl Fn(&Pending) -> &'static str) -> bool {
        let taken = {
            let mut inner = self.lock();
            inner
                .take_pending(id)
                .map(|pending| (pending, step(&mut inner.machine, StateInput::Cancel).ok()))
        };
        let Some((pending, change)) = taken else {
            return false;
        };
        self.stop_speech();
        let dropped = failed(reason(&pending));
        self.settle(pending, "dropped", &dropped, "dropped");
        self.end_with(change, &dropped);
        true
    }

    /// Announce the state change, if any, and the result.
    fn end_with(&self, change: Option<crate::pipeline::Change>, result: &ActionResult) {
        if let Some(change) = change {
            self.emit_change(change);
        }
        (self.emit)(AssistantEvent::Finished {
            result: result.clone(),
        });
    }

    /// A question dropped by cancel, a new command, push-to-talk or turning cloud use off.
    pub(crate) fn settle_dropped(&self, pending: Pending) {
        let dropped = failed(QUESTION_DROPPED_MESSAGE);
        self.settle(pending, "dropped", &dropped, "dropped");
    }

    /// Audit what became of a question or suggestion and, for a suggestion, remember the
    /// exchange with its outcome word.
    fn settle(&self, pending: Pending, word: &'static str, outcome: &ActionResult, decision: &str) {
        self.record_audit_from(
            &pending.input,
            &pending.intent,
            outcome,
            pending.source(),
            Some(decision),
        );
        if let (Some(cloud), Some((exchange, epoch))) = (&self.cloud, pending.exchange) {
            cloud.remember(
                epoch,
                Exchange {
                    outcome: word,
                    ..exchange
                },
            );
        }
    }

    /// Everything that will be sent, and the history epoch it was taken from.
    fn request_for(&self, cloud: &Cloud, sentence: String) -> (LlmRequest, u64) {
        let config = self.current_config();
        let mut app_names: Vec<String> = config.apps.keys().cloned().collect();
        let mut site_names: Vec<String> = config.sites.keys().cloned().collect();
        app_names.sort();
        site_names.sort();
        let history = cloud.history();
        let request = LlmRequest {
            sentence,
            history: history.exchanges.iter().cloned().collect(),
            app_names,
            site_names,
        };
        (request, history.epoch)
    }
}

/// How a validated action is put to the user. Today only `LaunchInstalled` can need a Yes;
/// the other forms are kept so a question always shows exactly what would run.
struct Shown {
    question: &'static str,
    /// Exactly what will run: the app name and its exe, the full path or the full address.
    detail: String,
    /// The short form spoken aloud: app name, last path part or web host.
    name: String,
}

impl Shown {
    fn of(intent: &Intent, action: &Action) -> Self {
        match action {
            Action::LaunchApp { exe } => {
                let name = match intent {
                    Intent::OpenApp { name } => name.clone(),
                    _ => last_part(exe),
                };
                Self {
                    question: "Open this app?",
                    detail: format!("{name}: {}", exe.display()),
                    name,
                }
            }
            Action::OpenPath { path } => Self {
                question: match intent {
                    Intent::OpenFile { .. } => "Open this file?",
                    _ => "Open this folder?",
                },
                detail: path.display().to_string(),
                name: last_part(path),
            },
            Action::OpenUrl { url } => Self {
                question: "Open this website?",
                detail: url.clone(),
                name: host(url).to_string(),
            },
            Action::OpenThisPc => Self {
                question: "Open This PC?",
                detail: "This PC".into(),
                name: "This PC".into(),
            },
            // Never needs a Yes and no reply can become one; kept so every action has a form.
            Action::ShowVisualizer { .. } => Self {
                question: "Open the visualizer?",
                detail: "Milo Visualizer".into(),
                name: "the visualizer".into(),
            },
            // Only system tools and installers are asked about: the listed name, and the
            // program it starts when that is known.
            Action::LaunchInstalled { name, target, .. } => Self {
                question: "Open this system tool?",
                detail: match target {
                    Some(target) => format!("{name}: {}", target.display()),
                    None => name.clone(),
                },
                name: name.clone(),
            },
        }
    }
}

fn last_part(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The host of a validated `http(s)://host/...` address.
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

fn failed(reason: impl Into<String>) -> ActionResult {
    ActionResult::Failed {
        reason: reason.into(),
    }
}
