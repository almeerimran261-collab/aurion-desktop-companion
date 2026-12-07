//! The part of the pipeline that asks the cloud model about sentences the rules don't handle.
//!
//! No lock is held while the provider is called, so `cancel` and later commands run as usual;
//! a reply to a command that was disowned meanwhile is ignored. Answer text is never audited,
//! and the history lives in memory only.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use contracts::{ActionResult, Intent};
use llm::{
    Exchange, LlmError, LlmProvider, LlmReply, LlmRequest, ReplyKind, MAX_HISTORY,
    MAX_SENTENCE_CHARS,
};
use safety::Source;

use crate::fallback::needs_model;
use crate::known_folders::KnownFolders;
use crate::pipeline::Assistant;

const ANSWERED_MESSAGE: &str = "Answered.";
const DROPPED_MESSAGE: &str = "Cancelled, so I ignored Groq's reply.";

pub(crate) struct Cloud {
    provider: Box<dyn LlmProvider>,
    #[expect(dead_code, reason = "used once suggested actions are accepted")]
    folders: KnownFolders,
    enabled: AtomicBool,
    history: Mutex<History>,
}

#[derive(Default)]
struct History {
    /// Bumped by every clear, so an exchange asked before it is not stored after it.
    epoch: u64,
    /// Oldest first, at most `MAX_HISTORY`.
    exchanges: VecDeque<Exchange>,
}

impl Cloud {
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
            history: Mutex::default(),
        });
        self
    }

    /// Turn cloud use on or off. Turning it off also forgets the conversation.
    pub fn set_cloud_enabled(&self, on: bool) {
        if let Some(cloud) = &self.cloud {
            cloud.enabled.store(on, Ordering::SeqCst);
            if !on {
                cloud.clear();
            }
        }
    }

    /// Forget the conversation with the model.
    pub fn clear_chat(&self) {
        if let Some(cloud) = &self.cloud {
            cloud.clear();
        }
    }

    /// `Some` if this intent should go to the model: the model to ask and the message the
    /// user would get without it. The provider is only consulted for such a sentence.
    pub(crate) fn model_for(&self, intent: &Intent) -> Option<(&Cloud, String)> {
        let cloud = self.cloud.as_ref()?;
        if !cloud.enabled.load(Ordering::SeqCst) {
            return None;
        }
        let reason = needs_model(intent, &self.current_config())?;
        cloud.provider.ready().then_some((cloud, reason))
    }

    /// Ask the model about `text` and finish the command with whatever it says.
    pub(crate) fn ask_model(
        &self,
        (cloud, local_reason): (&Cloud, String),
        text: &str,
        intent: &Intent,
        generation: u64,
        voice: bool,
    ) -> ActionResult {
        let sentence: String = text.chars().take(MAX_SENTENCE_CHARS).collect();
        let (request, epoch) = self.request_for(cloud, sentence);
        let reply = cloud.provider.ask(&request);
        let audit = |outcome: &ActionResult, decision: &str| {
            self.record_audit_from(text, intent, outcome, Source::Cloud, Some(decision));
        };

        // Cancelled while we waited: the reply is not shown, spoken or remembered. The
        // caller gets a result too, so it must not carry the reply either.
        if !self.owns(generation) {
            let dropped = ActionResult::Failed {
                reason: DROPPED_MESSAGE.into(),
            };
            audit(&dropped, "dropped");
            return dropped;
        }

        let result = match reply.and_then(answer_only) {
            Ok(reply) => {
                audit(
                    &ActionResult::Ok {
                        message: ANSWERED_MESSAGE.into(),
                    },
                    "answered",
                );
                cloud.remember(
                    epoch,
                    Exchange {
                        user: request.sentence,
                        reply: reply.raw,
                        outcome: "shown",
                    },
                );
                ActionResult::Answer { text: reply.value }
            }
            Err(error) => {
                let reason = match intent {
                    Intent::Unknown { .. } => error.to_string(),
                    _ => format!("{local_reason} {error}"),
                };
                let failed = ActionResult::Failed { reason };
                audit(&failed, "failed");
                failed
            }
        };
        self.finish(generation, intent, result, voice)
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

/// Suggested actions are not accepted yet, so anything but an answer is unusable.
fn answer_only(reply: LlmReply) -> Result<LlmReply, LlmError> {
    match reply.kind {
        ReplyKind::Answer => Ok(reply),
        ReplyKind::OpenApp | ReplyKind::OpenSite | ReplyKind::OpenFolder | ReplyKind::OpenFile => {
            Err(LlmError::BadReply)
        }
    }
}
