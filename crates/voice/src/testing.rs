//! Test doubles for the voice crate. Nothing here touches real hardware.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use crate::{Recorder, Recording, TtsEngine, VoiceError};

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

/// TEST DOUBLE: a `TtsEngine` that never makes a sound. It records what it was
/// asked to say. Built with `gated`, `speak` blocks until `release` or `stop`.
pub struct FakeTts {
    spoken: Mutex<Vec<String>>,
    gated: bool,
    /// `true` once `release` or `stop` has opened the gate (it stays open).
    open: Mutex<bool>,
    gate: Condvar,
    stops: AtomicUsize,
}

impl FakeTts {
    /// Speaks instantly.
    pub fn new() -> Self {
        Self::build(false)
    }

    /// `speak` blocks until `release()` or `stop()` is called.
    pub fn gated() -> Self {
        Self::build(true)
    }

    fn build(gated: bool) -> Self {
        Self {
            spoken: Mutex::new(Vec::new()),
            gated,
            open: Mutex::new(false),
            gate: Condvar::new(),
            stops: AtomicUsize::new(0),
        }
    }

    /// Everything passed to `speak`, in order.
    pub fn spoken(&self) -> Vec<String> {
        self.spoken.lock().unwrap().clone()
    }

    /// How many times `stop` was called.
    pub fn stop_count(&self) -> usize {
        self.stops.load(Ordering::SeqCst)
    }

    /// Lets a blocked gated `speak` finish normally.
    pub fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.gate.notify_all();
    }
}

impl Default for FakeTts {
    fn default() -> Self {
        Self::new()
    }
}

impl TtsEngine for FakeTts {
    fn speak(&self, text: &str) -> Result<(), VoiceError> {
        self.spoken.lock().unwrap().push(text.to_string());
        if self.gated {
            let mut open = self.open.lock().unwrap();
            while !*open {
                open = self.gate.wait(open).unwrap();
            }
        }
        Ok(())
    }

    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.release();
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
    fn fake_tts_records_what_was_spoken() {
        let fake = FakeTts::new();
        fake.speak("Opened notepad").unwrap();
        fake.speak("Done").unwrap();
        assert_eq!(fake.spoken(), vec!["Opened notepad", "Done"]);
        assert_eq!(fake.stop_count(), 0);
    }

    #[test]
    fn fake_tts_stop_unblocks_a_gated_speak() {
        let fake = std::sync::Arc::new(FakeTts::gated());
        let (tx, rx) = std::sync::mpsc::channel();
        let speaker = std::sync::Arc::clone(&fake);
        std::thread::spawn(move || {
            tx.send(speaker.speak("hello")).unwrap();
        });
        assert!(rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_err());
        fake.stop();
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("stop should unblock speak within a second");
        assert!(result.is_ok());
        assert_eq!(fake.stop_count(), 1);
    }

    #[test]
    fn fake_tts_release_unblocks_a_gated_speak() {
        let fake = std::sync::Arc::new(FakeTts::gated());
        let (tx, rx) = std::sync::mpsc::channel();
        let speaker = std::sync::Arc::clone(&fake);
        std::thread::spawn(move || {
            tx.send(speaker.speak("hello")).unwrap();
        });
        fake.release();
        let result = rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
        assert!(result.is_ok());
        assert_eq!(fake.stop_count(), 0);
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
