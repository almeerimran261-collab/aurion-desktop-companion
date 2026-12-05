use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use voice::{CancelToken, SttEngine, VoiceError, WhisperCli};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-whisper");

fn setup(timeout: Duration) -> (tempfile::TempDir, WhisperCli) {
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("model.bin");
    std::fs::write(&model, b"dummy").unwrap();
    (dir, WhisperCli::new(PathBuf::from(FAKE), model, timeout))
}

fn wav(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, b"x").unwrap();
    p
}

#[test]
fn transcribe_returns_text_for_speech() {
    let (dir, w) = setup(Duration::from_secs(10));
    let out = w.transcribe(&wav(dir.path(), "speech.wav"), &CancelToken::new());
    assert_eq!(out.unwrap(), "open notepad");
}

#[test]
fn transcribe_reports_heard_nothing_for_blank_audio() {
    let (dir, w) = setup(Duration::from_secs(10));
    let err = w
        .transcribe(&wav(dir.path(), "silence.wav"), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(&err, VoiceError::Transcription(m) if m == "I didn't hear anything."));
}

#[test]
fn transcribe_caps_a_huge_transcript() {
    let (dir, w) = setup(Duration::from_secs(10));
    let out = w
        .transcribe(&wav(dir.path(), "long.wav"), &CancelToken::new())
        .unwrap();
    assert_eq!(out.chars().count(), 500);
}

#[test]
fn transcribe_maps_nonzero_exit_to_error() {
    let (dir, w) = setup(Duration::from_secs(10));
    let err = w
        .transcribe(&wav(dir.path(), "crash.wav"), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(err, VoiceError::Transcription(_)));
}

#[test]
fn transcribe_times_out_a_hung_recognizer() {
    let (dir, w) = setup(Duration::from_millis(300));
    let start = Instant::now();
    let err = w
        .transcribe(&wav(dir.path(), "hang.wav"), &CancelToken::new())
        .unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(
        matches!(&err, VoiceError::Transcription(m) if m == "Speech recognition took too long.")
    );
}

#[test]
fn transcribe_drops_whispers_trailing_full_stop() {
    let (dir, w) = setup(Duration::from_secs(10));
    let out = w.transcribe(&wav(dir.path(), "punct.wav"), &CancelToken::new());
    assert_eq!(out.unwrap(), "Open Notepad");
}

#[test]
fn transcribe_treats_a_junk_phrase_as_heard_nothing() {
    let (dir, w) = setup(Duration::from_secs(10));
    let err = w
        .transcribe(&wav(dir.path(), "noise.wav"), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(&err, VoiceError::Transcription(m) if m == "I didn't hear anything."));
}

#[test]
fn transcribe_can_be_cancelled_and_kills_the_process() {
    let (dir, w) = setup(Duration::from_secs(60));
    let token = CancelToken::new();
    let t2 = token.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        t2.cancel();
    });
    let start = Instant::now();
    let err = w
        .transcribe(&wav(dir.path(), "hang.wav"), &token)
        .unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(matches!(err, VoiceError::Cancelled));
}

#[test]
fn missing_exe_gives_not_set_up() {
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("model.bin");
    std::fs::write(&model, b"d").unwrap();
    let w = WhisperCli::new(dir.path().join("nope.exe"), model, Duration::from_secs(5));
    let err = w
        .transcribe(&wav(dir.path(), "speech.wav"), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(err, VoiceError::NotSetUp(_)));
}

#[test]
fn missing_model_gives_not_set_up() {
    let dir = tempfile::tempdir().unwrap();
    let w = WhisperCli::new(
        PathBuf::from(FAKE),
        dir.path().join("nope.bin"),
        Duration::from_secs(5),
    );
    let err = w
        .transcribe(&wav(dir.path(), "speech.wav"), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(err, VoiceError::NotSetUp(_)));
}

#[test]
fn already_cancelled_token_never_starts_the_recognizer() {
    // The "exe" is a plain text file: starting it would fail with a different error.
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("not-a-program.exe");
    std::fs::write(&exe, b"not a program").unwrap();
    let model = dir.path().join("model.bin");
    std::fs::write(&model, b"d").unwrap();
    let w = WhisperCli::new(exe, model, Duration::from_secs(5));
    let token = CancelToken::new();
    token.cancel();
    let err = w
        .transcribe(&wav(dir.path(), "speech.wav"), &token)
        .unwrap_err();
    assert!(matches!(err, VoiceError::Cancelled), "got {err:?}");
}
