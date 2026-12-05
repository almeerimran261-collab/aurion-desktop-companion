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
                return Err(VoiceError::Transcription("took too long".into()));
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
    if !collapsed
        .chars()
        .any(|c| !(c.is_ascii_punctuation() || c.is_whitespace()))
    {
        return None;
    }
    let capped: String = collapsed.chars().take(MAX_TRANSCRIPT_CHARS).collect();
    Some(capped.trim_end().to_string())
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
    fn clean_transcript_caps_at_500_chars_on_char_boundary() {
        let out = clean_transcript(&"😀".repeat(800)).unwrap();
        assert_eq!(out.chars().count(), 500);
    }
}
