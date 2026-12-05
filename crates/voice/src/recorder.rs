//! Microphone recording. The microphone is only open between `start` and
//! `stop`/`cancel` (or until the recording cap is reached). Audio is kept in
//! memory only and is never written to disk by this crate.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, Stream};

use crate::{Recording, VoiceError};

/// The longest recording that is ever kept, in seconds.
pub const MAX_RECORDING_SECONDS: u32 = 30;

/// Records from the microphone.
pub trait Recorder: Send + Sync {
    /// Opens the microphone and starts capturing. Calling it while already
    /// recording does nothing and succeeds (key auto-repeat).
    fn start(&self) -> Result<(), VoiceError>;
    /// Stops capturing, releases the microphone and returns what was captured.
    fn stop(&self) -> Result<Recording, VoiceError>;
    /// Stops capturing, releases the microphone and throws the audio away.
    fn cancel(&self);
    /// True while the microphone is open and capturing.
    fn is_recording(&self) -> bool;
}

/// In-memory sample store with a hard cap on how much audio it keeps.
pub struct SampleBuffer {
    samples: Vec<f32>,
    sample_rate: u32,
    channels: u16,
    max_samples: usize,
}

impl SampleBuffer {
    pub fn new(sample_rate: u32, channels: u16, max_seconds: u32) -> Self {
        let max_samples = max_seconds as usize * sample_rate as usize * channels as usize;
        Self {
            samples: Vec::new(),
            sample_rate,
            channels,
            max_samples,
        }
    }

    /// Appends samples until the cap is reached; the rest are dropped.
    pub fn push(&mut self, samples: &[f32]) {
        let room = self.max_samples.saturating_sub(self.samples.len());
        self.samples
            .extend_from_slice(&samples[..samples.len().min(room)]);
    }

    pub fn is_full(&self) -> bool {
        self.samples.len() >= self.max_samples
    }

    pub fn into_recording(self) -> Recording {
        Recording {
            samples: self.samples,
            sample_rate: self.sample_rate,
            channels: self.channels,
        }
    }
}

const PRIVACY_HINT: &str =
    "Please check that microphone access is allowed in the Windows microphone privacy settings.";

fn recording_error(what: &str, err: &cpal::Error) -> VoiceError {
    VoiceError::Recording(error_message(what, err))
}

fn error_message(what: &str, err: &cpal::Error) -> String {
    let denied = err.kind() == cpal::ErrorKind::PermissionDenied;
    let lead = if denied {
        "Windows isn't letting me use the microphone."
    } else {
        what
    };
    format!("{lead} {PRIVACY_HINT}")
}

/// Turns a finished session into the stop result: a stream error that was
/// reported while recording wins over any partial audio.
fn finish_session(buffer: SampleBuffer, error: Option<String>) -> Result<Recording, VoiceError> {
    match error {
        Some(message) => Err(VoiceError::Recording(message)),
        None => Ok(buffer.into_recording()),
    }
}

/// One recording session: the open stream (until released) and its audio.
struct Active {
    stream: Option<Stream>,
    buffer: Arc<Mutex<SampleBuffer>>,
    /// The first stream error reported while recording, in plain language.
    error: Arc<Mutex<Option<String>>>,
}

/// Closes the microphone of the session that owns `buffer`, from another thread
/// (a stream can't be dropped inside its own callback).
fn release_stream_later(slot: Arc<Mutex<Option<Active>>>, buffer: Arc<Mutex<SampleBuffer>>) {
    std::thread::spawn(move || {
        let stream = {
            let mut guard = lock(&slot);
            match guard.as_mut() {
                Some(active) if Arc::ptr_eq(&active.buffer, &buffer) => active.stream.take(),
                _ => None,
            }
        };
        drop(stream);
    });
}

/// The real recorder, on the default input device.
pub struct CpalRecorder {
    active: Arc<Mutex<Option<Active>>>,
}

impl CpalRecorder {
    pub fn new() -> Self {
        Self {
            active: Arc::new(Mutex::new(None)),
        }
    }

    fn build_stream<T>(
        &self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
        buffer: Arc<Mutex<SampleBuffer>>,
        error: Arc<Mutex<Option<String>>>,
    ) -> Result<Stream, cpal::Error>
    where
        T: cpal::SizedSample,
        f32: cpal::FromSample<T>,
    {
        let slot = Arc::clone(&self.active);
        let err_slot = Arc::clone(&slot);
        let err_buffer = Arc::clone(&buffer);
        let released = Arc::new(AtomicBool::new(false));
        device.build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let full = {
                    let mut guard = lock(&buffer);
                    if guard.is_full() {
                        true
                    } else {
                        let converted: Vec<f32> =
                            data.iter().map(|s| f32::from_sample_(*s)).collect();
                        guard.push(&converted);
                        guard.is_full()
                    }
                };
                // The cap is reached: close the microphone. The stream can't be
                // dropped from inside its own callback, so another thread does it.
                if full && !released.swap(true, Ordering::SeqCst) {
                    release_stream_later(Arc::clone(&slot), Arc::clone(&buffer));
                }
            },
            move |err: cpal::Error| {
                // Keep the first error; the microphone is released right away and
                // `stop` reports the failure instead of partial audio.
                let first = {
                    let mut guard = lock(&error);
                    if guard.is_none() {
                        *guard = Some(error_message("The microphone stopped working.", &err));
                        true
                    } else {
                        false
                    }
                };
                if first {
                    release_stream_later(Arc::clone(&err_slot), Arc::clone(&err_buffer));
                }
            },
            None,
        )
    }
}

impl Default for CpalRecorder {
    fn default() -> Self {
        Self::new()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Recorder for CpalRecorder {
    fn start(&self) -> Result<(), VoiceError> {
        let mut active = lock(&self.active);
        if let Some(current) = active.as_ref() {
            if current.stream.is_some() {
                return Ok(());
            }
        }
        // Any finished (capped) session is replaced.
        *active = None;

        let device = cpal::default_host()
            .default_input_device()
            .ok_or(VoiceError::NoMicrophone)?;
        let supported = device
            .default_input_config()
            .map_err(|e| recording_error("I couldn't read the microphone's settings.", &e))?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let buffer = Arc::new(Mutex::new(SampleBuffer::new(
            sample_rate,
            channels,
            MAX_RECORDING_SECONDS,
        )));

        let error = Arc::new(Mutex::new(None));
        let built = match format {
            SampleFormat::F32 => {
                self.build_stream::<f32>(&device, config, Arc::clone(&buffer), Arc::clone(&error))
            }
            SampleFormat::I16 => {
                self.build_stream::<i16>(&device, config, Arc::clone(&buffer), Arc::clone(&error))
            }
            SampleFormat::U16 => {
                self.build_stream::<u16>(&device, config, Arc::clone(&buffer), Arc::clone(&error))
            }
            _ => {
                return Err(VoiceError::Recording(
                    "This microphone uses an audio format I can't record from.".into(),
                ))
            }
        };
        let stream = built.map_err(|e| recording_error("I couldn't open the microphone.", &e))?;
        stream
            .play()
            .map_err(|e| recording_error("I couldn't start the microphone.", &e))?;

        *active = Some(Active {
            stream: Some(stream),
            buffer,
            error,
        });
        Ok(())
    }

    fn stop(&self) -> Result<Recording, VoiceError> {
        let session = lock(&self.active).take().ok_or_else(|| {
            VoiceError::Recording("I wasn't recording, so there is nothing to stop.".into())
        })?;
        let Active {
            stream,
            buffer,
            error,
        } = session;
        // Release the microphone before touching the audio.
        drop(stream);
        let mut guard = lock(&buffer);
        let empty = SampleBuffer::new(1, 1, 0);
        let audio = std::mem::replace(&mut *guard, empty);
        let error = lock(&error).take();
        finish_session(audio, error)
    }

    fn cancel(&self) {
        // Dropping the session closes the microphone and frees the audio.
        let session = lock(&self.active).take();
        drop(session);
    }

    fn is_recording(&self) -> bool {
        lock(&self.active)
            .as_ref()
            .is_some_and(|active| active.stream.is_some())
    }
}

impl Drop for CpalRecorder {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_stops_accepting_after_the_cap() {
        let mut buffer = SampleBuffer::new(1000, 1, 2);
        for _ in 0..5 {
            buffer.push(&[0.5; 1000]);
        }
        assert!(buffer.is_full());
        assert_eq!(buffer.into_recording().samples.len(), 2000);
    }

    #[test]
    fn buffer_cap_counts_all_channels() {
        let mut buffer = SampleBuffer::new(1000, 2, 2);
        buffer.push(&vec![0.1; 10_000]);
        assert_eq!(buffer.into_recording().samples.len(), 4000);
    }

    #[test]
    fn into_recording_keeps_rate_and_channels() {
        let mut buffer = SampleBuffer::new(44_100, 2, 30);
        buffer.push(&[0.25, -0.25]);
        let recording = buffer.into_recording();
        assert_eq!(recording.sample_rate, 44_100);
        assert_eq!(recording.channels, 2);
        assert_eq!(recording.samples, vec![0.25, -0.25]);
    }

    #[test]
    fn push_after_full_is_a_noop_and_is_full_stays_true() {
        let mut buffer = SampleBuffer::new(10, 1, 1);
        buffer.push(&[1.0; 10]);
        assert!(buffer.is_full());
        buffer.push(&[2.0; 5]);
        assert!(buffer.is_full());
        let recording = buffer.into_recording();
        assert_eq!(recording.samples.len(), 10);
        assert!(recording.samples.iter().all(|s| *s == 1.0));
    }

    #[test]
    fn finish_session_without_error_returns_the_audio() {
        let mut buffer = SampleBuffer::new(10, 1, 1);
        buffer.push(&[0.5, 0.5]);
        let recording = finish_session(buffer, None).unwrap();
        assert_eq!(recording.samples.len(), 2);
    }

    #[test]
    fn finish_session_with_error_discards_audio_and_reports_it() {
        let mut buffer = SampleBuffer::new(10, 1, 1);
        buffer.push(&[0.5, 0.5]);
        let result = finish_session(buffer, Some("The microphone stopped working.".into()));
        match result {
            Err(VoiceError::Recording(message)) => assert!(message.contains("stopped working")),
            _ => panic!("expected a recording error"),
        }
    }
}
