//! Spoken replies: the `TtsEngine` trait, the system implementation and the
//! pure `speakable` text helper.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

use crate::VoiceError;

/// Longest text (in characters) that is ever read aloud.
const MAX_SPOKEN_CHARS: usize = 300;

/// Safety net: an utterance that never reports its end must not hang a caller
/// forever.
const MAX_UTTERANCE_WAIT: Duration = Duration::from_secs(120);

/// Reads text aloud.
///
/// Ordering contract for callers: `speak` snapshots a stop generation when it
/// is entered, so a `stop` issued strictly before `speak` was entered is NOT
/// remembered and does not cancel it. A `stop` issued after `speak` was
/// entered always wins, even if the engine has not started yet. Callers that
/// cancel work should therefore check their own cancellation right before
/// calling `speak`, and call `stop` after cancelling.
pub trait TtsEngine: Send + Sync {
    /// Speaks `text` and blocks until the utterance finishes, or until `stop`
    /// is called from another thread (then it returns `Ok(())`).
    fn speak(&self, text: &str) -> Result<(), VoiceError>;

    /// Stops any speech in progress or about to start. Safe to call from any
    /// thread, including when nothing is being spoken.
    fn stop(&self);
}

/// Turns a reply into something pleasant to hear: whitespace is collapsed,
/// backslashes (file paths) become spaces, links become "a link", and the
/// result is capped at 300 characters.
pub fn speakable(text: &str) -> String {
    let spaced = text.replace('\\', " ");
    let joined = spaced
        .split_whitespace()
        .map(spoken_word)
        .collect::<Vec<_>>()
        .join(" ");
    let capped: String = joined.chars().take(MAX_SPOKEN_CHARS).collect();
    capped.trim_end().to_string()
}

/// One word of a reply, with a link replaced by "a link". Leading punctuation
/// before the link is dropped; trailing punctuation is kept.
fn spoken_word(word: &str) -> String {
    let core = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    let is_link =
        core.starts_with("http://") || core.starts_with("https://") || core.starts_with("www.");
    if !is_link {
        return word.to_string();
    }
    let trailing_len = core
        .chars()
        .rev()
        .take_while(|c| !c.is_alphanumeric() && *c != '/')
        .map(char::len_utf8)
        .sum::<usize>();
    format!("a link{}", &core[core.len() - trailing_len..])
}

/// Result of waiting for an utterance.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Wait {
    Finished,
    Stopped,
    TimedOut,
}

struct GateState<Id> {
    /// Bumped by every `stop`.
    generation: u64,
    /// Utterances the platform reported finished or stopped.
    ended: Vec<Id>,
    /// Total end events seen (for engines that give no utterance id).
    events: u64,
}

/// The stop/finish state machine behind `SystemTts`, kept separate from the
/// platform so it can be tested without a speech engine.
struct Gate<Id> {
    state: Mutex<GateState<Id>>,
    signal: Condvar,
}

impl<Id> Default for Gate<Id> {
    fn default() -> Self {
        Self {
            state: Mutex::new(GateState {
                generation: 0,
                ended: Vec::new(),
                events: 0,
            }),
            signal: Condvar::new(),
        }
    }
}

/// What `snapshot` captured when `speak` was entered.
#[derive(Clone, Copy)]
struct Snapshot {
    generation: u64,
    events: u64,
}

impl<Id: PartialEq> Gate<Id> {
    fn snapshot(&self) -> Snapshot {
        let mut state = self.state.lock().unwrap();
        state.ended.clear();
        Snapshot {
            generation: state.generation,
            events: state.events,
        }
    }

    fn stop(&self) {
        self.state.lock().unwrap().generation += 1;
        self.signal.notify_all();
    }

    fn is_current(&self, snapshot: Snapshot) -> bool {
        self.state.lock().unwrap().generation == snapshot.generation
    }

    fn record_end(&self, id: Id) {
        let mut state = self.state.lock().unwrap();
        state.ended.push(id);
        state.events += 1;
        self.signal.notify_all();
    }

    /// Waits until a stop lands after `snapshot`, or the utterance `id` ends
    /// (any end event when the engine gave no id), or `timeout` passes.
    fn wait(&self, snapshot: Snapshot, id: Option<Id>, timeout: Duration) -> Wait {
        let state = self.state.lock().unwrap();
        let (state, _) = self
            .signal
            .wait_timeout_while(state, timeout, |s| {
                s.generation == snapshot.generation && !Self::ended(s, snapshot, id.as_ref())
            })
            .unwrap();
        if state.generation != snapshot.generation {
            Wait::Stopped
        } else if Self::ended(&state, snapshot, id.as_ref()) {
            Wait::Finished
        } else {
            Wait::TimedOut
        }
    }

    fn ended(state: &GateState<Id>, snapshot: Snapshot, id: Option<&Id>) -> bool {
        match id {
            Some(id) => state.ended.contains(id),
            None => state.events > snapshot.events,
        }
    }
}

/// Text to speech through the operating system's voices.
pub struct SystemTts {
    // The platform handle is wrapped in a mutex so sharing it between threads
    // is sound without any `unsafe`.
    tts: Mutex<tts::Tts>,
    gate: std::sync::Arc<Gate<tts::UtteranceId>>,
}

impl SystemTts {
    pub fn new() -> Result<Self, VoiceError> {
        let engine = tts::Tts::default().map_err(speech_error)?;
        let gate = std::sync::Arc::new(Gate::default());
        let on_end = std::sync::Arc::clone(&gate);
        engine
            .on_utterance_end(Some(Box::new(move |id| on_end.record_end(id))))
            .map_err(speech_error)?;
        let on_stop = std::sync::Arc::clone(&gate);
        engine
            .on_utterance_stop(Some(Box::new(move |id| on_stop.record_end(id))))
            .map_err(speech_error)?;
        Ok(Self {
            tts: Mutex::new(engine),
            gate,
        })
    }
}

fn speech_error(error: tts::Error) -> VoiceError {
    VoiceError::Speech(format!("I couldn't use the computer's voice: {error}"))
}

impl TtsEngine for SystemTts {
    fn speak(&self, text: &str) -> Result<(), VoiceError> {
        if text.trim().is_empty() {
            return Ok(());
        }
        let snapshot = self.gate.snapshot();
        let id = {
            let mut engine = self.tts.lock().unwrap();
            // `stop` bumps the generation before it takes this lock, so a stop
            // that lands after this check still stops the engine afterwards.
            if !self.gate.is_current(snapshot) {
                return Ok(());
            }
            engine.speak(text, true).map_err(speech_error)?
        };
        match self.gate.wait(snapshot, id, MAX_UTTERANCE_WAIT) {
            Wait::Finished | Wait::Stopped => Ok(()),
            Wait::TimedOut => {
                eprintln!("voice: the spoken reply never reported that it finished");
                Err(VoiceError::Speech("voice never finished".into()))
            }
        }
    }

    fn stop(&self) {
        self.gate.stop();
        if let Ok(mut engine) = self.tts.lock() {
            let _ = engine.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speakable_collapses_whitespace_and_caps_length() {
        assert_eq!(speakable("  hello \n\t  world  "), "hello world");
        let long = "word ".repeat(200);
        let out = speakable(&long);
        assert!(out.chars().count() <= 300);
        assert!(out.starts_with("word word"));
    }

    #[test]
    fn speakable_replaces_urls_with_a_link() {
        assert_eq!(
            speakable("See https://example.com/a?b=c&d=e for details"),
            "See a link for details"
        );
        assert_eq!(speakable("http://x.io"), "a link");
    }

    #[test]
    fn speakable_replaces_path_backslashes_with_spaces() {
        assert_eq!(
            speakable("Opened C:\\Users\\Me\\notes.txt"),
            "Opened C: Users Me notes.txt"
        );
        assert_eq!(speakable("a\\\\b"), "a b");
    }

    #[test]
    fn speakable_handles_emoji_without_panicking() {
        let text = "😀".repeat(400);
        let out = speakable(&text);
        assert_eq!(out.chars().count(), 300);
    }

    #[test]
    fn speakable_empty_stays_empty() {
        assert_eq!(speakable(""), "");
        assert_eq!(speakable("   \n "), "");
    }

    #[test]
    fn speakable_finds_urls_behind_leading_punctuation_and_keeps_trailing() {
        assert_eq!(speakable("(https://example.com/a)."), "a link).");
        assert_eq!(speakable("see <https://x.io>, ok"), "see a link>, ok");
        assert_eq!(speakable("go to www.example.com now"), "go to a link now");
        assert_eq!(speakable("wwwhat is this"), "wwwhat is this");
    }

    #[test]
    fn stop_before_speak_is_entered_is_not_remembered() {
        let gate = Gate::<u32>::default();
        gate.stop();
        let snapshot = gate.snapshot();
        assert!(gate.is_current(snapshot));
    }

    #[test]
    fn stop_after_snapshot_wins_before_the_engine_starts() {
        let gate = Gate::<u32>::default();
        let snapshot = gate.snapshot();
        gate.stop();
        assert!(!gate.is_current(snapshot));
        assert_eq!(
            gate.wait(snapshot, Some(1), Duration::from_secs(1)),
            Wait::Stopped
        );
    }

    #[test]
    fn wait_finishes_only_for_its_own_utterance() {
        let gate = Gate::<u32>::default();
        let snapshot = gate.snapshot();
        // A stale event for an earlier utterance must not end this wait.
        gate.record_end(7);
        assert_eq!(
            gate.wait(snapshot, Some(8), Duration::from_millis(50)),
            Wait::TimedOut
        );
        gate.record_end(8);
        assert_eq!(
            gate.wait(snapshot, Some(8), Duration::from_secs(1)),
            Wait::Finished
        );
    }

    #[test]
    fn end_event_arriving_before_the_id_is_known_is_not_lost() {
        let gate = Gate::<u32>::default();
        let snapshot = gate.snapshot();
        gate.record_end(5);
        assert_eq!(
            gate.wait(snapshot, Some(5), Duration::from_secs(1)),
            Wait::Finished
        );
    }

    #[test]
    fn wait_without_an_id_finishes_on_any_new_event() {
        let gate = Gate::<u32>::default();
        gate.record_end(1);
        let snapshot = gate.snapshot();
        assert_eq!(
            gate.wait(snapshot, None, Duration::from_millis(50)),
            Wait::TimedOut
        );
        gate.record_end(2);
        assert_eq!(
            gate.wait(snapshot, None, Duration::from_secs(1)),
            Wait::Finished
        );
    }

    #[test]
    fn stop_from_another_thread_wakes_a_waiter() {
        let gate = std::sync::Arc::new(Gate::<u32>::default());
        let snapshot = gate.snapshot();
        let other = std::sync::Arc::clone(&gate);
        let handle =
            std::thread::spawn(move || other.wait(snapshot, Some(1), Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(50));
        gate.stop();
        assert_eq!(handle.join().unwrap(), Wait::Stopped);
    }
}
