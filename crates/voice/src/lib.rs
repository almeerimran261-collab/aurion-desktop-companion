//! Voice input and output for Milo.

mod audio;
mod kokoro;
mod lexicon;
mod numbers;
mod recorder;
mod stt;
pub mod testing;
mod tts;

pub use audio::{to_whisper_samples, write_wav, Recording};
pub use kokoro::{kokoro_files, KokoroFiles, KokoroTts, Player, Synthesizer};
pub use lexicon::{fill_lexicon_gaps, unknown_words};
pub use recorder::{CpalRecorder, Recorder, SampleBuffer, MAX_RECORDING_SECONDS};
pub use stt::{clean_transcript, CancelToken, SttEngine, VoiceError, WhisperCli};
pub use tts::{speakable, SystemTts, TtsEngine};
