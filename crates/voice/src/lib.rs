//! Voice input and output for AURION.

mod audio;
mod recorder;
mod stt;
pub mod testing;
mod tts;

pub use audio::{to_whisper_samples, write_wav, Recording};
pub use recorder::{CpalRecorder, Recorder, SampleBuffer, MAX_RECORDING_SECONDS};
pub use stt::{clean_transcript, CancelToken, SttEngine, VoiceError, WhisperCli};
pub use tts::{speakable, SystemTts, TtsEngine};
