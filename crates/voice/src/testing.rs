//! Test doubles for the voice crate. Nothing here touches real hardware.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::{Recorder, Recording, VoiceError};

/// TEST DOUBLE: a `Recorder` that never opens a microphone. `stop` returns the
/// canned recording it was built with.
pub struct FakeRecorder {
    canned: Recording,
    recording: Mutex<bool>,
    starts: AtomicUsize,
    cancels: AtomicUsize,
}

impl FakeRecorder {
    pub fn new(canned: Recording) -> Self {
        Self {
            canned,
            recording: Mutex::new(false),
            starts: AtomicUsize::new(0),
            cancels: AtomicUsize::new(0),
        }
    }

    /// How many times recording actually began (a repeated `start` while
    /// already recording is not counted).
    pub fn start_count(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    /// How many times `cancel` was called.
    pub fn cancel_count(&self) -> usize {
        self.cancels.load(Ordering::SeqCst)
    }
}

impl Recorder for FakeRecorder {
    fn start(&self) -> Result<(), VoiceError> {
        let mut recording = self.recording.lock().unwrap();
        if !*recording {
            *recording = true;
            self.starts.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    fn stop(&self) -> Result<Recording, VoiceError> {
        let mut recording = self.recording.lock().unwrap();
        if !*recording {
            return Err(VoiceError::Recording(
                "I wasn't recording, so there is nothing to stop.".into(),
            ));
        }
        *recording = false;
        Ok(Recording {
            samples: self.canned.samples.clone(),
            sample_rate: self.canned.sample_rate,
            channels: self.canned.channels,
        })
    }

    fn cancel(&self) {
        *self.recording.lock().unwrap() = false;
        self.cancels.fetch_add(1, Ordering::SeqCst);
    }

    fn is_recording(&self) -> bool {
        *self.recording.lock().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canned() -> Recording {
        Recording {
            samples: vec![0.1, 0.2],
            sample_rate: 16_000,
            channels: 1,
        }
    }

    #[test]
    fn fake_recorder_start_twice_is_ok_and_records_once() {
        let fake = FakeRecorder::new(canned());
        assert!(fake.start().is_ok());
        assert!(fake.start().is_ok());
        assert_eq!(fake.start_count(), 1);
        assert!(fake.is_recording());
        let recording = fake.stop().unwrap();
        assert_eq!(recording.samples, vec![0.1, 0.2]);
        assert!(!fake.is_recording());
    }

    #[test]
    fn fake_recorder_stop_without_start_is_an_error() {
        let fake = FakeRecorder::new(canned());
        assert!(matches!(fake.stop(), Err(VoiceError::Recording(_))));
    }

    #[test]
    fn fake_recorder_cancel_discards_audio() {
        let fake = FakeRecorder::new(canned());
        fake.start().unwrap();
        fake.cancel();
        assert_eq!(fake.cancel_count(), 1);
        assert!(!fake.is_recording());
        assert!(fake.stop().is_err());
    }
}
