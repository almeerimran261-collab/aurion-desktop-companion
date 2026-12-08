//! The part of the pipeline that asks the cloud model about sentences the rules don't handle.
//!
//! No lock is held while the provider is called, so `cancel` and later commands run as usual;
//! a reply to a command that was disowned meanwhile is ignored. Answer text is never audited,
//! and the history lives in memory only.
//!
//! A suggested action never runs on the model's word. It becomes an `Intent`, passes
//! `safety::validate` (a refusal is shown and nothing is asked), and the validated `Action` is
//! put to the user as a question. Only `confirm` with that question's id runs it, at most once,
//! after validating again. Every other way out of `Confirming` drops it.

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
use crate::pipeline::{step, Assistant};
use crate::state::StateInput;

/// How long a question stays open.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);

const ANSWERED_MESSAGE: &str = "Answered.";
const DROPPED_MESSAGE: &str = "Cancelled, so I ignored Groq's reply.";
const CLOUD_OFF_MESSAGE: &str = "Cloud use was turned off, so I ignored Groq's reply.";
const NO_LONGER_OPEN_MESSAGE: &str = "That question is no longer open.";
const CHANGED_MESSAGE: &str = "That changed since I asked, so I didn't run it.";
const HIDDEN_MESSAGE: &str = "I dropped a suggestion because the window was hidden.";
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

/// A validated suggestion waiting for the user's answer.
pub(crate) struct Pending {
    pub(crate) id: u32,
    /// The suggested intent, validated again on Yes.
    intent: Intent,
    /// What was shown, and the only thing Yes may run.
    action: Action,
    /// Remembered with its outcome word once the question is settled.
    exchange: Exchange,
    /// The history epoch the exchange belongs to.
    epoch: u64,
    /// The user's sentence, for the audit log.
    input: String,
    asked_at: Instant,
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

    /// Turn cloud use on or off. Turning it off also drops an open question and forgets the
    /// conversation.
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
        let dropped = self.lock().drop_question();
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
        self.end_question(Some(id), EXPIRED_MESSAGE);
    }

    /// The window was hidden: drop whatever question is open. Nothing runs.
    pub fn drop_pending(&self) {
        self.end_question(None, HIDDEN_MESSAGE);
    }

    /// `Some` if this intent should go to the model. `Ok`: the model to ask and the message
    /// the user would get without it. `Err`: no usable key is saved, so nothing is sent; the
    /// failure reason says so. The key store is only read for such a sentence.
    pub(crate) fn model_for(&self, intent: &Intent) -> Option<Result<(&Cloud, String), String>> {
        let cloud = self.cloud.as_ref()?;
        if !cloud.enabled.load(Ordering::SeqCst) {
            return None;
        }
        let reason = needs_model(intent, &self.current_config())?;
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
        let (request, epoch) = self.request_for(cloud, sentence);
        let reply = cloud.provider.ask(&request);
        let audit = |outcome: &ActionResult, decision: &str| {
            self.record_audit_from(text, intent, outcome, Source::Cloud, Some(decision));
        };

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

    /// Validate a suggestion and, if it passes, ask the user about it.
    fn suggest(
        &self,
        cloud: &Cloud,
        reply: &LlmReply,
        exchange: Exchange,
        (epoch, mark): (u64, u64),
        command: Command<'_>,
    ) -> ActionResult {
        let refuse = |intent: &Intent, reason: String, exchange: Exchange| {
            let refused = failed(reason);
            self.record_audit_from(
                command.text,
                intent,
                &refused,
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
            Err(reason) => return refuse(command.intent, reason, exchange),
        };
        let action = match safety::validate(&suggested, &self.current_config()) {
            Ok(action) => action,
            Err(err) => return refuse(&suggested, err.to_string(), exchange),
        };
        let shown = Shown::of(&suggested, &action);
        let mut pending = Pending {
            id: 0,
            intent: suggested,
            action,
            exchange,
            epoch,
            input: command.text.to_string(),
            asked_at: Instant::now(),
        };

        if !(self.window_visible)() {
            return self.drop_unasked(pending, command.generation, HIDDEN_MESSAGE);
        }

        let asked = {
            let mut inner = self.lock();
            let next = inner.next_id.checked_add(1);
            if inner.generation != command.generation {
                Err((pending, NotAsked::Cancelled))
            } else if !cloud.still_on(mark) {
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
                let dropped = failed(DROPPED_MESSAGE);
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
        if !(self.window_visible)() && self.end_question(Some(id), HIDDEN_MESSAGE) {
            return failed(HIDDEN_MESSAGE);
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

    /// Drop a validated suggestion before any question was shown, and finish the command.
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

    /// Drop question `id` (any question for `None`), return to `Idle` and announce `reason`.
    /// False if there was no such question.
    fn end_question(&self, id: Option<u32>, reason: &str) -> bool {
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
        let dropped = failed(reason);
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

    /// Audit what became of a suggestion and remember the exchange with its outcome word.
    fn settle(&self, pending: Pending, word: &'static str, outcome: &ActionResult, decision: &str) {
        self.record_audit_from(
            &pending.input,
            &pending.intent,
            outcome,
            Source::Cloud,
            Some(decision),
        );
        if let Some(cloud) = &self.cloud {
            cloud.remember(
                pending.epoch,
                Exchange {
                    outcome: word,
                    ..pending.exchange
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

/// How a validated suggestion is put to the user.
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
            // Placeholder: no model reply becomes this action, and running it fails.
            Action::OpenThisPc => Self {
                question: "Open This PC?",
                detail: "not supported yet".into(),
                name: "This PC".into(),
            },
            // Placeholder: no installed list is loaded yet, and running it fails.
            Action::LaunchInstalled { name, .. } => Self {
                question: "Open this app?",
                detail: format!("{name}: not supported yet"),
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
