use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("{0}")]
    NotSetUp(String),
    #[error("I can't find a microphone.")]
    NoMicrophone,
    #[error("{0}")]
    Recording(String),
    #[error("{0}")]
    Transcription(String),
    #[error("Cancelled.")]
    Cancelled,
    #[error("{0}")]
    Speech(String),
}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub trait SttEngine: Send + Sync {
    fn transcribe(&self, wav: &Path, cancel: &CancelToken) -> Result<String, VoiceError>;
}

/// Most recognizer output we keep; anything beyond is read and discarded.
const MAX_OUTPUT_BYTES: u64 = 64 * 1024;
const MAX_TRANSCRIPT_CHARS: usize = 500;
const POLL: Duration = Duration::from_millis(50);

/// Runs whisper.cpp (`whisper-cli`) as a separate process.
pub struct WhisperCli {
    exe: PathBuf,
    model: PathBuf,
    timeout: Duration,
}

impl WhisperCli {
    pub fn new(exe: PathBuf, model: PathBuf, timeout: Duration) -> Self {
        Self {
            exe,
            model,
            timeout,
        }
    }
}

fn not_set_up() -> VoiceError {
    VoiceError::NotSetUp(
        "Speech recognition isn't set up yet. Run tools\\fetch-whisper.ps1 to download it.".into(),
    )
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

impl SttEngine for WhisperCli {
    fn transcribe(&self, wav: &Path, cancel: &CancelToken) -> Result<String, VoiceError> {
        if !self.exe.is_file() || !self.model.is_file() {
            return Err(not_set_up());
        }
        if cancel.is_cancelled() {
            return Err(VoiceError::Cancelled);
        }
        // No shell, and only fixed flags: the paths are passed as single arguments.
        let mut command = Command::new(&self.exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Don't flash a console window over the user's screen.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .arg("-m")
            .arg(&self.model)
            .arg("-f")
            .arg(wav)
            .args(["-l", "en", "-nt", "-np"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| {
                VoiceError::Transcription("I couldn't start speech recognition.".into())
            })?;

        let mut stdout = child.stdout.take().expect("stdout is piped");
        let reader = std::thread::spawn(move || {
            let mut kept = Vec::new();
            let _ = (&mut stdout).take(MAX_OUTPUT_BYTES).read_to_end(&mut kept);
            // Keep draining so the child never blocks on a full pipe.
            let _ = std::io::copy(&mut stdout, &mut std::io::sink());
            kept
        });

        let deadline = Instant::now() + self.timeout;
        let status = loop {
            if cancel.is_cancelled() {
                stop(&mut child);
                let _ = reader.join();
                return Err(VoiceError::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(_) => {
                    stop(&mut child);
                    let _ = reader.join();
                    return Err(VoiceError::Transcription(
                        "Speech recognition stopped unexpectedly.".into(),
                    ));
                }
            }
            if Instant::now() >= deadline {
                stop(&mut child);
                let _ = reader.join();
                return Err(VoiceError::Transcription(
                    "Speech recognition took too long.".into(),
                ));
            }
            std::thread::sleep(POLL);
        };

        let bytes = reader.join().unwrap_or_default();
        if !status.success() {
            return Err(VoiceError::Transcription(
                "Speech recognition failed.".into(),
            ));
        }
        clean_transcript(&String::from_utf8_lossy(&bytes))
            .ok_or_else(|| VoiceError::Transcription("I didn't hear anything.".into()))
    }
}

/// Removes `[...]` and `(...)` tag spans, tidies whitespace and caps the length.
pub fn clean_transcript(raw: &str) -> Option<String> {
    let mut text = String::with_capacity(raw.len());
    let mut closer: Option<char> = None;
    for c in raw.chars() {
        match closer {
            Some(end) => {
                if c == end {
                    closer = None;
                    text.push(' ');
                }
            }
            None => match c {
                '[' => closer = Some(']'),
                '(' => closer = Some(')'),
                _ => text.push(c),
            },
        }
    }
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // Whisper writes short phrases like " Open Notepad." Only the edges are trimmed, so a
    // dot inside "github.com" or a "?v=" inside a link stays.
    let trimmed = collapsed.trim_matches(is_edge_noise);
    // Symbols such as music notes or an ellipsis are not speech.
    if !trimmed.chars().any(char::is_alphanumeric) {
        return None;
    }
    let lowered = trimmed.to_lowercase();
    if JUNK_PHRASES.contains(&lowered.as_str()) {
        return None;
    }
    let capped: String = trimmed.chars().take(MAX_TRANSCRIPT_CHARS).collect();
    let mut cleaned = capped.trim_end_matches(is_edge_noise).to_string();
    // "Open D:" names a drive: keep a colon right after a lone letter at the very end.
    let after = &collapsed.trim_start_matches(is_edge_noise)[trimmed.len()..];
    if cleaned == trimmed && after.starts_with(':') && ends_with_lone_letter(trimmed) {
        cleaned.push(':');
    }
    Some(cleaned)
}

/// The last word is a single ASCII letter, such as the "D" of "open D".
fn ends_with_lone_letter(text: &str) -> bool {
    let last = text.rsplit(' ').next().unwrap_or(text);
    last.len() == 1 && last.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Whole transcripts the recognizer tends to invent on silence or noise.
const JUNK_PHRASES: [&str; 5] = ["thank you", "thanks for watching", "thanks", "you", "bye"];

fn is_edge_noise(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | ','
                | '!'
                | '?'
                | ';'
                | ':'
                | '"'
                | '\''
                | '\u{3002}'
                | '\u{2026}'
                | '\u{FF01}'
                | '\u{FF1F}'
                | '\u{FF0C}'
                | '\u{FF1B}'
                | '\u{FF1A}'
                | '\u{201C}'
                | '\u{201D}'
                | '\u{2018}'
                | '\u{2019}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_transcript_removes_blank_audio_and_music_tags() {
        assert_eq!(
            clean_transcript(" [BLANK_AUDIO] open notepad (music) "),
            Some("open notepad".into())
        );
    }

    #[test]
    fn clean_transcript_returns_none_for_only_tags_or_punctuation() {
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), None);
        assert_eq!(clean_transcript("(silence) [music]"), None);
        assert_eq!(clean_transcript(" ... ?! "), None);
        assert_eq!(clean_transcript(""), None);
    }

    #[test]
    fn clean_transcript_collapses_whitespace() {
        assert_eq!(
            clean_transcript("open \n\t  notepad\r\n now"),
            Some("open notepad now".into())
        );
    }

    #[test]
    fn clean_transcript_trims_whispers_edge_punctuation() {
        assert_eq!(
            clean_transcript(" Open Notepad."),
            Some("Open Notepad".into())
        );
        assert_eq!(
            clean_transcript(" Open GitHub."),
            Some("Open GitHub".into())
        );
        assert_eq!(
            clean_transcript(" Go to YouTube."),
            Some("Go to YouTube".into())
        );
        assert_eq!(clean_transcript(" Cancel."), Some("Cancel".into()));
        assert_eq!(
            clean_transcript("\"Open Notepad!\""),
            Some("Open Notepad".into())
        );
        assert_eq!(
            clean_transcript("\u{2026}open notepad\u{3002}"),
            Some("open notepad".into())
        );
        assert_eq!(
            clean_transcript("\u{FF1F}open notepad\u{FF01}"),
            Some("open notepad".into())
        );
    }

    #[test]
    fn clean_transcript_keeps_inner_punctuation() {
        assert_eq!(
            clean_transcript("open github.com."),
            Some("open github.com".into())
        );
        assert_eq!(
            clean_transcript("go to youtube.com/watch?v=x."),
            Some("go to youtube.com/watch?v=x".into())
        );
    }

    #[test]
    fn clean_transcript_keeps_the_colon_of_a_spoken_drive() {
        assert_eq!(clean_transcript(" Open D:"), Some("Open D:".into()));
        assert_eq!(clean_transcript(" open d:."), Some("open d:".into()));
        assert_eq!(clean_transcript("Go to E:!"), Some("Go to E:".into()));
        // Only after a lone letter at the very end.
        assert_eq!(
            clean_transcript("open notepad:"),
            Some("open notepad".into())
        );
        assert_eq!(clean_transcript("open D."), Some("open D".into()));
        assert_eq!(clean_transcript("open D"), Some("open D".into()));
        assert_eq!(clean_transcript(":open D:"), Some("open D:".into()));
    }

    #[test]
    fn clean_transcript_treats_symbols_and_junk_phrases_as_nothing() {
        assert_eq!(clean_transcript("\u{266A}"), None);
        assert_eq!(clean_transcript("\u{2026}"), None);
        assert_eq!(clean_transcript(" \u{266A} \u{266A} "), None);
        for junk in [
            "Thank you.",
            " you",
            "Thanks for watching!",
            "THANKS.",
            "Bye.",
            "thank you",
        ] {
            assert_eq!(clean_transcript(junk), None, "{junk}");
        }
        // Real commands that merely contain those words survive.
        assert_eq!(
            clean_transcript("open you tube"),
            Some("open you tube".into())
        );
    }

    #[test]
    fn clean_transcript_caps_at_500_chars_on_char_boundary() {
        let out = clean_transcript(&"\u{e9}".repeat(800)).unwrap();
        assert_eq!(out.chars().count(), 500);
    }
}
