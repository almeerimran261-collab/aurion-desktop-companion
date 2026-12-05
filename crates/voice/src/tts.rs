//! Spoken replies: the `TtsEngine` trait, the system implementation and the
//! pure `speakable` text helper.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::VoiceError;

/// Longest text (in characters) that is ever read aloud.
const MAX_SPOKEN_CHARS: usize = 300;

/// Safety net: an utterance that never reports its end must not hang a caller
/// forever.
const MAX_UTTERANCE_WAIT: Duration = Duration::from_secs(120);

/// Reads text aloud.
pub trait TtsEngine: Send + Sync {
    /// Speaks `text` and blocks until the utterance finishes, or until `stop`
    /// is called from another thread (then it returns `Ok(())`).
    fn speak(&self, text: &str) -> Result<(), VoiceError>;

    /// Stops any speech in progress. Safe to call from any thread, including
    /// when nothing is being spoken.
    fn stop(&self);
}

/// Turns a reply into something pleasant to hear: whitespace is collapsed,
/// backslashes (file paths) become spaces, links become "a link", and the
/// result is capped at 300 characters.
pub fn speakable(text: &str) -> String {
    let spaced = text.replace('\\', " ");
    let joined = spaced
        .split_whitespace()
        .map(|word| {
            if word.starts_with("http://") || word.starts_with("https://") {
                "a link"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let capped: String = joined.chars().take(MAX_SPOKEN_CHARS).collect();
    capped.trim_end().to_string()
}

/// Shared "the current utterance is over" flag, set by the platform callbacks
/// and by `stop`.
type Finished = Arc<(Mutex<bool>, Condvar)>;

fn mark_finished(finished: &Finished) {
    let (flag, signal) = &**finished;
    *flag.lock().unwrap() = true;
    signal.notify_all();
}

/// Text to speech through the operating system's voices.
pub struct SystemTts {
    // The platform handle is wrapped in a mutex so sharing it between threads
    // is sound without any `unsafe`.
    tts: Mutex<tts::Tts>,
    finished: Finished,
}

impl SystemTts {
    pub fn new() -> Result<Self, VoiceError> {
        let engine = tts::Tts::default().map_err(speech_error)?;
        let finished: Finished = Arc::new((Mutex::new(true), Condvar::new()));
        let on_end = Arc::clone(&finished);
        engine
            .on_utterance_end(Some(Box::new(move |_| mark_finished(&on_end))))
            .map_err(speech_error)?;
        let on_stop = Arc::clone(&finished);
        engine
            .on_utterance_stop(Some(Box::new(move |_| mark_finished(&on_stop))))
            .map_err(speech_error)?;
        Ok(Self {
            tts: Mutex::new(engine),
            finished,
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
        let (flag, signal) = &*self.finished;
        *flag.lock().unwrap() = false;
        {
            let mut engine = self.tts.lock().unwrap();
            if let Err(error) = engine.speak(text, true) {
                *flag.lock().unwrap() = true;
                return Err(speech_error(error));
            }
        }
        let guard = flag.lock().unwrap();
        let _ = signal
            .wait_timeout_while(guard, MAX_UTTERANCE_WAIT, |finished| !*finished)
            .unwrap();
        Ok(())
    }

    fn stop(&self) {
        if let Ok(mut engine) = self.tts.lock() {
            let _ = engine.stop();
        }
        mark_finished(&self.finished);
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
}
