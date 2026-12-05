//! Voice input and output for AURION.

mod audio;
mod stt;

pub use audio::{to_whisper_samples, write_wav, Recording};
pub use stt::{clean_transcript, CancelToken, SttEngine, VoiceError, WhisperCli};
