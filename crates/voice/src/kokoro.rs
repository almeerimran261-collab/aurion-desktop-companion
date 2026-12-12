//! The natural offline voice: Kokoro-82M run by sherpa-onnx, played through
//! the default output device with cpal.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat};
use sherpa_onnx::{GenerationConfig, OfflineTts, OfflineTtsConfig};

use crate::lexicon::fill_lexicon_gaps;
use crate::numbers::speak_numbers;
use crate::{TtsEngine, VoiceError};

const MODEL_FILE: &str = "model.int8.onnx";
const VOICES_FILE: &str = "voices.bin";
const TOKENS_FILE: &str = "tokens.txt";
const LEXICON_FILES: [&str; 2] = ["lexicon-us-en.txt", "lexicon-gb-en.txt"];

/// Exact sizes of every file the engine reads (the same values as the pins in
/// tools\fetch-voice.ps1): a truncated, damaged or edited file is refused
/// before the native engine ever reads it.
const PINNED_SIZES: [(&str, u64); 5] = [
    (MODEL_FILE, 114_202_993),
    (VOICES_FILE, 28_200_960),
    (TOKENS_FILE, 687),
    (LEXICON_FILES[0], 5_956_885),
    (LEXICON_FILES[1], 6_366_635),
];

/// The speaker ids Milo offers: Heart 3, Adam 11, Emma 21.
const VOICES: [i32; 3] = [3, 11, 21];

/// Threads the model may use while speaking.
const NUM_THREADS: i32 = 4;

/// Extra time a playback may take beyond the audio's own length before it is
/// treated as stuck.
const PLAYBACK_GRACE: Duration = Duration::from_secs(5);

/// How often the player looks at the stop flag and the playback state.
const POLL: Duration = Duration::from_millis(10);

/// Time left for the device to play the last buffer before the stream closes.
const TAIL: Duration = Duration::from_millis(150);

/// The model files Milo needs from the Kokoro folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KokoroFiles {
    pub model: PathBuf,
    pub voices: PathBuf,
    pub tokens: PathBuf,
    pub lexicons: Vec<PathBuf>,
}

/// Finds the Kokoro files in `dir` (made absolute). The error names every
/// missing or wrongly sized file. A folder whose path has a comma is
/// refused, because the engine takes the word lists as one comma-joined list.
pub fn kokoro_files(dir: &Path) -> Result<KokoroFiles, String> {
    let dir = std::path::absolute(dir).map_err(|e| {
        format!(
            "I couldn't find the natural voice folder {}: {e}",
            dir.display()
        )
    })?;
    if dir.to_string_lossy().contains(',') {
        return Err(format!(
            "The natural voice folder {} has a comma in its path, which the voice engine can't use. Please move it to a folder without commas.",
            dir.display()
        ));
    }
    let names = [MODEL_FILE, VOICES_FILE, TOKENS_FILE]
        .into_iter()
        .chain(LEXICON_FILES);
    let missing: Vec<&str> = names.filter(|name| !dir.join(name).is_file()).collect();
    if !missing.is_empty() {
        return Err(format!(
            "The natural voice files are missing from {}: {}.",
            dir.display(),
            missing.join(", ")
        ));
    }
    let size = |name: &str| std::fs::metadata(dir.join(name)).map(|m| m.len()).ok();
    let problems: Vec<String> = PINNED_SIZES
        .iter()
        .filter(|(name, expected)| size(name) != Some(*expected))
        .map(|(name, _)| format!("{name} has the wrong size (damaged or incomplete download)"))
        .collect();
    if !problems.is_empty() {
        return Err(format!(
            "The natural voice files in {} can't be used: {}. Please run tools\\fetch-voice.ps1 again.",
            dir.display(),
            problems.join("; ")
        ));
    }
    Ok(KokoroFiles {
        model: dir.join(MODEL_FILE),
        voices: dir.join(VOICES_FILE),
        tokens: dir.join(TOKENS_FILE),
        lexicons: LEXICON_FILES.iter().map(|name| dir.join(name)).collect(),
    })
}

/// Checks that `speaker` is one of Milo's voices.
fn check_voice(speaker: i32) -> Result<(), VoiceError> {
    if VOICES.contains(&speaker) {
        Ok(())
    } else {
        Err(VoiceError::Speech(format!(
            "Voice {speaker} isn't one of Milo's voices (Heart 3, Adam 11, Emma 21)."
        )))
    }
}

/// Turns text into mono samples.
pub trait Synthesizer: Send + Sync {
    /// Returns mono samples and their sample rate. Should give up soon after
    /// `cancel` becomes true (what it returns then is thrown away).
    fn synthesize(
        &self,
        text: &str,
        speaker: i32,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(Vec<f32>, u32), VoiceError>;
}

/// Plays mono samples.
pub trait Player: Send + Sync {
    /// Blocks until every sample was played or `stop` becomes true.
    fn play(&self, samples: &[f32], rate: u32, stop: &AtomicBool) -> Result<(), VoiceError>;
}

/// Stop bookkeeping, the same contract as the `Gate` behind `SystemTts`:
/// each `speak` registers its own stop flag when it is entered, so a `stop`
/// (or a newer `speak`) after that always wins, while a `stop` before it is
/// not remembered.
#[derive(Default)]
struct StopState {
    /// Stop flags of the utterances being made or played right now.
    active: Vec<Arc<AtomicBool>>,
}

/// Text to speech with the Kokoro model.
pub struct KokoroTts {
    synth: Box<dyn Synthesizer>,
    player: Box<dyn Player>,
    voice: AtomicI32,
    state: Mutex<StopState>,
    /// Lowercase words of the lexicon; empty means "don't rewrite the text".
    known: HashSet<String>,
}

impl KokoroTts {
    /// Loads the model from `dir` and plays through the default output device.
    /// This takes a few seconds; call it off the user interface thread.
    pub fn new(dir: &Path, voice: i32) -> Result<Self, VoiceError> {
        check_voice(voice)?;
        let files = kokoro_files(dir).map_err(VoiceError::NotSetUp)?;
        let known = known_words(&files.lexicons)?;
        let synth = SherpaSynthesizer::load(&files)?;
        Ok(Self::with_parts(Box::new(synth), Box::new(CpalPlayer), voice).with_known_words(known))
    }

    /// Builds an engine from any synthesizer and player (used by tests).
    pub fn with_parts(synth: Box<dyn Synthesizer>, player: Box<dyn Player>, voice: i32) -> Self {
        Self {
            synth,
            player,
            voice: AtomicI32::new(voice),
            state: Mutex::new(StopState::default()),
            known: HashSet::new(),
        }
    }

    /// Words the lexicon knows (lowercase). Missing words in the text are
    /// swapped for a known stem or respelling before synthesis.
    pub fn with_known_words(self, known: HashSet<String>) -> Self {
        Self { known, ..self }
    }

    /// Chooses the speaker for the next `speak`. Only Heart (3), Adam (11) and
    /// Emma (21) are accepted; anything else is refused and changes nothing.
    pub fn set_voice(&self, speaker: i32) -> Result<(), VoiceError> {
        check_voice(speaker)?;
        self.voice.store(speaker, Ordering::SeqCst);
        Ok(())
    }

    fn state(&self) -> MutexGuard<'_, StopState> {
        lock(&self.state)
    }
}

impl KokoroTts {
    /// Makes and plays one utterance; returns early once `stop` is set.
    fn utter(&self, text: &str, stop: &Arc<AtomicBool>) -> Result<(), VoiceError> {
        let speaker = self.voice.load(Ordering::SeqCst);
        // Numbers first: the word list has no digits, and the words they become are in it.
        let text = speak_numbers(text);
        let made = if self.known.is_empty() {
            self.synth.synthesize(&text, speaker, stop)
        } else {
            self.synth
                .synthesize(&fill_lexicon_gaps(&text, &self.known), speaker, stop)
        };
        // A stop that landed while the audio was being made wins, even over
        // an error the cancelled engine may report.
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let (samples, rate) = made?;
        self.player.play(&samples, rate, stop)
    }
}

impl TtsEngine for KokoroTts {
    fn speak(&self, text: &str) -> Result<(), VoiceError> {
        if text.trim().is_empty() {
            return Ok(());
        }
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut state = self.state();
            // A new reply interrupts any earlier one instead of overlapping.
            for earlier in &state.active {
                earlier.store(true, Ordering::SeqCst);
            }
            state.active.push(Arc::clone(&stop));
        }
        let result = self.utter(text, &stop);
        self.state()
            .active
            .retain(|other| !Arc::ptr_eq(other, &stop));
        result
    }

    fn stop(&self) {
        for flag in &self.state().active {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

/// The words in the first column of the lexicon files, lowercased.
fn known_words(lexicons: &[PathBuf]) -> Result<HashSet<String>, VoiceError> {
    let mut words = HashSet::new();
    for path in lexicons {
        let text = std::fs::read_to_string(path).map_err(|e| {
            VoiceError::Speech(format!(
                "I couldn't read the natural voice word list {}: {e}",
                path.display()
            ))
        })?;
        words.extend(
            text.lines()
                .filter_map(|line| line.split_whitespace().next())
                .map(str::to_lowercase),
        );
    }
    Ok(words)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The sherpa-onnx model config for the Kokoro files. The espeak data folder
/// is never used: pronunciation comes from the two English lexicons.
fn tts_config(files: &KokoroFiles) -> OfflineTtsConfig {
    let path = |p: &Path| Some(p.to_string_lossy().into_owned());
    let lexicon = files
        .lexicons
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(",");
    let mut config = OfflineTtsConfig::default();
    config.model.kokoro.model = path(&files.model);
    config.model.kokoro.voices = path(&files.voices);
    config.model.kokoro.tokens = path(&files.tokens);
    config.model.kokoro.lexicon = Some(lexicon);
    config.model.kokoro.data_dir = None;
    config.model.num_threads = NUM_THREADS;
    config.model.debug = false;
    config
}

/// Lets only one native generate call run at a time. A call cancelled while
/// it waited for its turn never starts.
#[derive(Default)]
struct NativeLock {
    lock: Mutex<()>,
}

impl NativeLock {
    /// Runs `work` alone, unless `cancel` was set by the time it is its turn
    /// (then `None`).
    fn run<T>(&self, cancel: &AtomicBool, work: impl FnOnce() -> T) -> Option<T> {
        let _turn = lock(&self.lock);
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        Some(work())
    }
}

/// The real synthesizer: the Kokoro model, kept loaded.
struct SherpaSynthesizer {
    tts: OfflineTts,
    /// sherpa-onnx does not promise that two generate calls on one engine may
    /// run at once, and an interrupted call only ends at its next sentence,
    /// so the next one waits for it.
    native: NativeLock,
}

impl SherpaSynthesizer {
    fn load(files: &KokoroFiles) -> Result<Self, VoiceError> {
        let dir = files
            .model
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        OfflineTts::create(&tts_config(files))
            .map(|tts| Self {
                tts,
                native: NativeLock::default(),
            })
            .ok_or_else(|| {
                VoiceError::Speech(format!(
                    "The natural voice model in {dir} could not be loaded."
                ))
            })
    }
}

impl Synthesizer for SherpaSynthesizer {
    fn synthesize(
        &self,
        text: &str,
        speaker: i32,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(Vec<f32>, u32), VoiceError> {
        // The C interface can't take a NUL character inside the text.
        let text: String = text.chars().filter(|c| *c != '\0').collect();
        let config = GenerationConfig {
            sid: speaker,
            speed: 1.0,
            ..Default::default()
        };
        let made = self.native.run(cancel, || {
            let audio = self
                .tts
                .generate_with_config(&text, &config, Some(keep_going(Arc::clone(cancel))))
                .ok_or_else(|| {
                    VoiceError::Speech("The natural voice couldn't read that.".into())
                })?;
            let rate = u32::try_from(audio.sample_rate())
                .ok()
                .filter(|rate| *rate > 0)
                .ok_or_else(|| {
                    VoiceError::Speech("The natural voice gave no sample rate.".into())
                })?;
            Ok((audio.samples().to_vec(), rate))
        });
        // Cancelled while waiting for its turn: nothing was started.
        made.unwrap_or(Err(VoiceError::Cancelled))
    }
}

/// The progress callback handed to sherpa-onnx: it asks the engine to stop
/// once `cancel` is set. It runs inside native code, so it must never panic;
/// an atomic load can't.
fn keep_going(cancel: Arc<AtomicBool>) -> impl FnMut(&[f32], f32) -> bool + 'static {
    move |_samples: &[f32], _progress: f32| !cancel.load(Ordering::SeqCst)
}

/// Converts mono samples at `from` Hz to interleaved frames for a device
/// running at `to` Hz with `channels` channels (linear interpolation; the mono
/// sample is copied to every channel).
fn to_device_frames(samples: &[f32], from: u32, to: u32, channels: u16) -> Vec<f32> {
    let channels = usize::from(channels.max(1));
    if samples.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    let out_len = (samples.len() as u64 * u64::from(to) / u64::from(from)) as usize;
    let step = f64::from(from) / f64::from(to);
    let last = samples.len() - 1;
    let mut out = Vec::with_capacity(out_len * channels);
    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let a = samples[idx.min(last)];
        let b = samples[(idx + 1).min(last)];
        let value = a + (b - a) * frac;
        out.extend(std::iter::repeat_n(value, channels));
    }
    out
}

fn playback_error(what: &str, err: &cpal::Error) -> VoiceError {
    VoiceError::Speech(format!(
        "{what} ({err}). Check that the speakers or headphones are connected."
    ))
}

/// State shared between a playback's audio callback and `play`.
struct Playback {
    frames: Vec<f32>,
    position: AtomicUsize,
    halt: AtomicBool,
    done: AtomicBool,
    error: Mutex<Option<String>>,
}

impl Playback {
    /// Fills one device buffer. Runs on the audio thread: no allocation.
    fn fill<T: cpal::SizedSample + FromSample<f32>>(&self, data: &mut [T]) {
        let silence = T::EQUILIBRIUM;
        if self.halt.load(Ordering::SeqCst) {
            data.fill(silence);
            self.done.store(true, Ordering::SeqCst);
            return;
        }
        let start = self.position.load(Ordering::SeqCst).min(self.frames.len());
        let take = data.len().min(self.frames.len() - start);
        for (out, sample) in data.iter_mut().zip(&self.frames[start..start + take]) {
            *out = T::from_sample_(*sample);
        }
        data[take..].fill(silence);
        self.position.store(start + take, Ordering::SeqCst);
        if start + take >= self.frames.len() {
            self.done.store(true, Ordering::SeqCst);
        }
    }
}

/// The real player, on the default output device.
struct CpalPlayer;

impl CpalPlayer {
    fn build<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        playback: &Arc<Playback>,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        T: cpal::SizedSample + FromSample<f32>,
    {
        let data = Arc::clone(playback);
        let errors = Arc::clone(playback);
        device.build_output_stream(
            config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| data.fill(out),
            move |err: cpal::Error| {
                if matches!(err.kind(), cpal::ErrorKind::Xrun) {
                    return;
                }
                let mut slot = lock(&errors.error);
                if slot.is_none() {
                    *slot = Some(format!("The speakers stopped working ({err})."));
                }
            },
            None,
        )
    }
}

impl Player for CpalPlayer {
    fn play(&self, samples: &[f32], rate: u32, stop: &AtomicBool) -> Result<(), VoiceError> {
        if samples.is_empty() || rate == 0 || stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| VoiceError::Speech("I can't find any speakers.".into()))?;
        let supported = device
            .default_output_config()
            .map_err(|e| playback_error("I couldn't read the speakers' settings", &e))?;
        let device_rate = supported.sample_rate();
        let channels = supported.channels();
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let playback = Arc::new(Playback {
            frames: to_device_frames(samples, rate, device_rate, channels),
            position: AtomicUsize::new(0),
            halt: AtomicBool::new(false),
            done: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let stream = match format {
            SampleFormat::F32 => Self::build::<f32>(&device, config, &playback),
            SampleFormat::I16 => Self::build::<i16>(&device, config, &playback),
            SampleFormat::U16 => Self::build::<u16>(&device, config, &playback),
            _ => {
                return Err(VoiceError::Speech(
                    "These speakers use an audio format I can't play.".into(),
                ))
            }
        }
        .map_err(|e| playback_error("I couldn't open the speakers", &e))?;
        stream
            .play()
            .map_err(|e| playback_error("I couldn't start the speakers", &e))?;

        let length = Duration::from_secs_f64(samples.len() as f64 / f64::from(rate));
        let deadline = Instant::now() + length + PLAYBACK_GRACE;
        let result = loop {
            if stop.load(Ordering::SeqCst) {
                playback.halt.store(true, Ordering::SeqCst);
                break Ok(());
            }
            if let Some(message) = lock(&playback.error).take() {
                break Err(VoiceError::Speech(message));
            }
            if playback.done.load(Ordering::SeqCst) {
                // Let the device play the last buffer, unless stopped first.
                let tail_end = Instant::now() + TAIL;
                while Instant::now() < tail_end && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(POLL);
                }
                break Ok(());
            }
            if Instant::now() > deadline {
                eprintln!("voice: the natural voice never finished playing");
                break Err(VoiceError::Speech("voice never finished".into()));
            }
            std::thread::sleep(POLL);
        };
        drop(stream);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Default)]
    struct SynthLog {
        calls: Mutex<Vec<(String, i32)>>,
    }

    struct FakeSynth {
        log: Arc<SynthLog>,
        delay: Duration,
        /// Works for up to 5 s, giving up as soon as it is cancelled.
        cancellable: bool,
    }

    impl Synthesizer for FakeSynth {
        fn synthesize(
            &self,
            text: &str,
            speaker: i32,
            cancel: &Arc<AtomicBool>,
        ) -> Result<(Vec<f32>, u32), VoiceError> {
            self.log
                .calls
                .lock()
                .unwrap()
                .push((text.to_string(), speaker));
            if self.cancellable {
                for _ in 0..500 {
                    if cancel.load(Ordering::SeqCst) {
                        return Ok((Vec::new(), 24_000));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            } else {
                std::thread::sleep(self.delay);
            }
            Ok((vec![0.25; 10], 24_000))
        }
    }

    #[derive(Default)]
    struct PlayLog {
        plays: Mutex<Vec<(Vec<f32>, u32)>>,
        saw_stop: AtomicBool,
    }

    struct FakePlayer {
        log: Arc<PlayLog>,
        /// Plays "forever" (until stopped, with a safety limit) when true.
        endless: bool,
    }

    impl Player for FakePlayer {
        fn play(&self, samples: &[f32], rate: u32, stop: &AtomicBool) -> Result<(), VoiceError> {
            self.log
                .plays
                .lock()
                .unwrap()
                .push((samples.to_vec(), rate));
            if self.endless {
                for _ in 0..500 {
                    if stop.load(Ordering::SeqCst) {
                        self.log.saw_stop.store(true, Ordering::SeqCst);
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            Ok(())
        }
    }

    fn engine(delay: Duration, endless: bool) -> (Arc<KokoroTts>, Arc<SynthLog>, Arc<PlayLog>) {
        engine_with(delay, false, endless)
    }

    fn engine_with(
        delay: Duration,
        cancellable: bool,
        endless: bool,
    ) -> (Arc<KokoroTts>, Arc<SynthLog>, Arc<PlayLog>) {
        let synth_log = Arc::new(SynthLog::default());
        let play_log = Arc::new(PlayLog::default());
        let tts = KokoroTts::with_parts(
            Box::new(FakeSynth {
                log: Arc::clone(&synth_log),
                delay,
                cancellable,
            }),
            Box::new(FakePlayer {
                log: Arc::clone(&play_log),
                endless,
            }),
            3,
        );
        (Arc::new(tts), synth_log, play_log)
    }

    /// Waits for `condition`, failing the test instead of hanging.
    fn wait_until(condition: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(std::time::Instant::now() < deadline, "timed out waiting");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn speak_plays_the_samples_once() {
        let (tts, synth, player) = engine(Duration::ZERO, false);
        tts.speak("Hello there.").unwrap();
        assert_eq!(
            *synth.calls.lock().unwrap(),
            vec![("Hello there.".to_string(), 3)]
        );
        assert_eq!(
            *player.plays.lock().unwrap(),
            vec![(vec![0.25; 10], 24_000)]
        );
    }

    #[test]
    fn numbers_reach_the_engine_as_words() {
        let (tts, synth, _player) = engine(Duration::ZERO, false);
        tts.speak("3 apps at 10:30").unwrap();
        assert_eq!(
            *synth.calls.lock().unwrap(),
            vec![("three apps at ten thirty".to_string(), 3)]
        );
    }

    #[test]
    fn missing_words_are_filled_before_synthesis() {
        let (tts, synth, _player) = engine(Duration::ZERO, false);
        let tts = Arc::try_unwrap(tts).ok().unwrap();
        let known = ["i", "open", "your", "app"]
            .iter()
            .map(|w| w.to_string())
            .collect();
        let tts = tts.with_known_words(known);
        tts.speak("I opened your apps.").unwrap();
        assert_eq!(synth.calls.lock().unwrap()[0].0, "I open your app.");
    }

    #[test]
    fn without_known_words_the_text_is_untouched() {
        let (tts, synth, _player) = engine(Duration::ZERO, false);
        tts.speak("I opened your apps.").unwrap();
        assert_eq!(synth.calls.lock().unwrap()[0].0, "I opened your apps.");
    }

    #[test]
    fn known_words_come_from_the_first_column_of_both_lexicons() {
        let dir = tempfile::tempdir().unwrap();
        let us = dir.path().join("lexicon-us-en.txt");
        let gb = dir.path().join("lexicon-gb-en.txt");
        std::fs::write(&us, "open \u{2C8} O p n\nIt's \u{26A} t s\n\n").unwrap();
        std::fs::write(&gb, "colour k \u{2C8} \u{28C} l \u{259}\n").unwrap();
        let words = known_words(&[us, gb]).unwrap();
        let expected: HashSet<String> = ["open", "it's", "colour"]
            .iter()
            .map(|w| w.to_string())
            .collect();
        assert_eq!(words, expected);
    }

    #[test]
    fn empty_text_is_ok_without_synthesizing() {
        let (tts, synth, player) = engine(Duration::ZERO, false);
        tts.speak("").unwrap();
        tts.speak("  \n ").unwrap();
        assert!(synth.calls.lock().unwrap().is_empty());
        assert!(player.plays.lock().unwrap().is_empty());
    }

    #[test]
    fn stop_during_synthesis_means_nothing_is_played() {
        let (tts, synth, player) = engine(Duration::from_millis(300), false);
        let speaker = Arc::clone(&tts);
        let handle = std::thread::spawn(move || speaker.speak("Slow sentence."));
        wait_until(|| !synth.calls.lock().unwrap().is_empty());
        tts.stop();
        handle.join().unwrap().unwrap();
        assert!(player.plays.lock().unwrap().is_empty());
    }

    #[test]
    fn stop_during_play_sets_the_flag_and_speak_returns_ok() {
        let (tts, _synth, player) = engine(Duration::ZERO, true);
        let speaker = Arc::clone(&tts);
        let handle = std::thread::spawn(move || speaker.speak("Long sentence."));
        wait_until(|| !player.plays.lock().unwrap().is_empty());
        tts.stop();
        handle.join().unwrap().unwrap();
        assert!(player.saw_stop.load(Ordering::SeqCst));
    }

    #[test]
    fn stop_ends_a_long_synthesis_quickly() {
        let (tts, synth, player) = engine_with(Duration::ZERO, true, false);
        let speaker = Arc::clone(&tts);
        let handle = std::thread::spawn(move || speaker.speak("A very long reply."));
        wait_until(|| !synth.calls.lock().unwrap().is_empty());
        let stopped = Instant::now();
        tts.stop();
        handle.join().unwrap().unwrap();
        assert!(
            stopped.elapsed() < Duration::from_secs(1),
            "{:?}",
            stopped.elapsed()
        );
        assert!(player.plays.lock().unwrap().is_empty());
    }

    #[test]
    fn a_new_speak_interrupts_one_that_is_playing() {
        let (tts, _synth, player) = engine(Duration::ZERO, true);
        let first = Arc::clone(&tts);
        let first = std::thread::spawn(move || first.speak("First."));
        wait_until(|| player.plays.lock().unwrap().len() == 1);
        let second = Arc::clone(&tts);
        let second = std::thread::spawn(move || second.speak("Second."));
        wait_until(|| first.is_finished());
        first.join().unwrap().unwrap();
        assert!(player.saw_stop.load(Ordering::SeqCst));
        wait_until(|| player.plays.lock().unwrap().len() == 2);
        tts.stop();
        second.join().unwrap().unwrap();
    }

    #[test]
    fn a_new_speak_cancels_one_still_being_made() {
        let (tts, synth, player) = engine_with(Duration::ZERO, true, false);
        let first = Arc::clone(&tts);
        let first = std::thread::spawn(move || first.speak("First."));
        wait_until(|| synth.calls.lock().unwrap().len() == 1);
        let second = Arc::clone(&tts);
        let second = std::thread::spawn(move || second.speak("Second."));
        wait_until(|| first.is_finished());
        first.join().unwrap().unwrap();
        wait_until(|| synth.calls.lock().unwrap().len() == 2);
        tts.stop();
        second.join().unwrap().unwrap();
        assert!(player.plays.lock().unwrap().is_empty());
    }

    #[test]
    fn set_voice_rejects_unknown_speakers() {
        let (tts, synth, _player) = engine(Duration::ZERO, false);
        tts.set_voice(21).unwrap();
        for bad in [0, 4, -1, 99] {
            match tts.set_voice(bad) {
                Err(VoiceError::Speech(message)) => {
                    assert!(message.contains("isn't one of Milo's voices"), "{message}")
                }
                other => panic!("expected an error for {bad}, got {other:?}"),
            }
        }
        tts.speak("Hi.").unwrap();
        assert_eq!(synth.calls.lock().unwrap()[0].1, 21);
    }

    #[test]
    fn new_rejects_an_unknown_voice_before_loading_anything() {
        let dir = tempfile::tempdir().unwrap();
        write_model_files(dir.path());
        match KokoroTts::new(dir.path(), 7) {
            Err(VoiceError::Speech(message)) => {
                assert!(message.contains("isn't one of Milo's voices"), "{message}")
            }
            Err(other) => panic!("unexpected error: {other}"),
            Ok(_) => panic!("expected an error"),
        }
    }

    #[test]
    fn stop_before_speak_is_entered_is_not_remembered() {
        let (tts, _synth, player) = engine(Duration::ZERO, false);
        tts.stop();
        tts.speak("Hi.").unwrap();
        assert_eq!(player.plays.lock().unwrap().len(), 1);
    }

    #[test]
    fn set_voice_changes_the_speaker() {
        let (tts, synth, _player) = engine(Duration::ZERO, false);
        tts.set_voice(21).unwrap();
        tts.speak("Hi.").unwrap();
        tts.set_voice(11).unwrap();
        tts.speak("Hi.").unwrap();
        let speakers: Vec<i32> = synth.calls.lock().unwrap().iter().map(|c| c.1).collect();
        assert_eq!(speakers, vec![21, 11]);
    }

    #[test]
    fn kokoro_files_lists_every_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("voices.bin"), b"x").unwrap();
        std::fs::write(dir.path().join("lexicon-us-en.txt"), b"x").unwrap();
        let error = kokoro_files(dir.path()).unwrap_err();
        for name in ["model.int8.onnx", "tokens.txt", "lexicon-gb-en.txt"] {
            assert!(error.contains(name), "{error}");
        }
        assert!(!error.contains("voices.bin"), "{error}");
        assert!(!error.contains("lexicon-us-en.txt"), "{error}");
    }

    /// Writes every file at its pinned size (contents are zeros).
    fn write_model_files(dir: &Path) {
        for (name, size) in [
            ("model.int8.onnx", 114_202_993),
            ("voices.bin", 28_200_960),
            ("tokens.txt", 687),
            ("lexicon-us-en.txt", 5_956_885),
            ("lexicon-gb-en.txt", 6_366_635),
        ] {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            file.set_len(size).unwrap();
        }
    }

    #[test]
    fn kokoro_files_rejects_wrongly_sized_files() {
        let dir = tempfile::tempdir().unwrap();
        write_model_files(dir.path());
        std::fs::File::create(dir.path().join("model.int8.onnx"))
            .unwrap()
            .set_len(50_000_000)
            .unwrap();
        std::fs::write(dir.path().join("tokens.txt"), b"x").unwrap();
        let error = kokoro_files(dir.path()).unwrap_err();
        assert!(
            error.contains("model.int8.onnx") && error.contains("tokens.txt"),
            "{error}"
        );
        assert!(
            error.contains("wrong size (damaged or incomplete download)"),
            "{error}"
        );
        assert!(!error.contains("voices.bin"), "{error}");
    }

    #[test]
    fn kokoro_files_rejects_an_empty_lexicon() {
        let dir = tempfile::tempdir().unwrap();
        write_model_files(dir.path());
        std::fs::write(dir.path().join("lexicon-gb-en.txt"), b"").unwrap();
        let error = kokoro_files(dir.path()).unwrap_err();
        assert!(error.contains("lexicon-gb-en.txt"), "{error}");
        assert!(error.contains("wrong size"), "{error}");
        assert!(!error.contains("lexicon-us-en.txt"), "{error}");
    }

    #[test]
    fn kokoro_files_rejects_a_lexicon_of_the_wrong_size() {
        let dir = tempfile::tempdir().unwrap();
        write_model_files(dir.path());
        // Not empty, but not the pinned word list either (cut short or edited).
        std::fs::write(dir.path().join("lexicon-us-en.txt"), "open \u{2C8} O p n\n").unwrap();
        let error = kokoro_files(dir.path()).unwrap_err();
        assert!(error.contains("lexicon-us-en.txt"), "{error}");
        assert!(
            error.contains("wrong size (damaged or incomplete download)"),
            "{error}"
        );
        assert!(!error.contains("lexicon-gb-en.txt"), "{error}");
    }

    #[test]
    fn kokoro_files_refuses_a_folder_with_a_comma() {
        let dir = tempfile::tempdir().unwrap();
        let comma = dir.path().join("my,voice");
        std::fs::create_dir(&comma).unwrap();
        write_model_files(&comma);
        let error = kokoro_files(&comma).unwrap_err();
        assert!(error.contains("comma"), "{error}");
    }

    #[test]
    fn kokoro_files_reports_an_absolute_folder() {
        let error = kokoro_files(Path::new("no-such-voice-folder")).unwrap_err();
        let absolute = std::env::current_dir()
            .unwrap()
            .join("no-such-voice-folder");
        assert!(error.contains(&absolute.display().to_string()), "{error}");
    }

    #[test]
    fn kokoro_files_finds_all_files() {
        let dir = tempfile::tempdir().unwrap();
        write_model_files(dir.path());
        let files = kokoro_files(dir.path()).unwrap();
        assert_eq!(files.model, dir.path().join("model.int8.onnx"));
        assert_eq!(files.voices, dir.path().join("voices.bin"));
        assert_eq!(files.tokens, dir.path().join("tokens.txt"));
        assert_eq!(
            files.lexicons,
            vec![
                dir.path().join("lexicon-us-en.txt"),
                dir.path().join("lexicon-gb-en.txt")
            ]
        );
    }

    #[test]
    fn a_folder_named_like_a_file_does_not_count() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("model.int8.onnx")).unwrap();
        let error = kokoro_files(dir.path()).unwrap_err();
        assert!(error.contains("model.int8.onnx"), "{error}");
    }

    #[test]
    fn native_calls_never_overlap() {
        let lock = Arc::new(NativeLock::default());
        let inside = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (lock, inside, most) =
                    (Arc::clone(&lock), Arc::clone(&inside), Arc::clone(&most));
                std::thread::spawn(move || {
                    let go = AtomicBool::new(false);
                    lock.run(&go, || {
                        let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(50));
                        inside.fetch_sub(1, Ordering::SeqCst);
                    })
                })
            })
            .collect();
        for handle in handles {
            assert!(handle.join().unwrap().is_some());
        }
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_call_cancelled_while_waiting_never_starts() {
        let lock = Arc::new(NativeLock::default());
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let holder = Arc::clone(&lock);
        let first = std::thread::spawn(move || {
            let go = AtomicBool::new(false);
            holder.run(&go, || wait.recv().unwrap())
        });
        // Let the first call take the lock.
        std::thread::sleep(Duration::from_millis(50));
        let cancel = Arc::new(AtomicBool::new(false));
        let started = Arc::new(AtomicBool::new(false));
        let waiter = Arc::clone(&lock);
        let (second_cancel, second_started) = (Arc::clone(&cancel), Arc::clone(&started));
        let second = std::thread::spawn(move || {
            waiter.run(&second_cancel, || {
                second_started.store(true, Ordering::SeqCst)
            })
        });
        std::thread::sleep(Duration::from_millis(50));
        cancel.store(true, Ordering::SeqCst);
        release.send(()).unwrap();
        assert!(first.join().unwrap().is_some());
        assert!(second.join().unwrap().is_none());
        assert!(!started.load(Ordering::SeqCst));
    }

    #[test]
    fn frames_keep_length_when_rates_match_and_copy_mono_to_every_channel() {
        let frames = to_device_frames(&[0.1, 0.2, 0.3], 24_000, 24_000, 2);
        assert_eq!(frames, vec![0.1, 0.1, 0.2, 0.2, 0.3, 0.3]);
    }

    #[test]
    fn frames_are_resampled_to_the_device_rate() {
        let frames = to_device_frames(&vec![0.5; 24_000], 24_000, 48_000, 2);
        assert_eq!(frames.len(), 48_000 * 2);
        assert!(frames.iter().all(|s| (*s - 0.5).abs() < 1e-6));
        let down = to_device_frames(&vec![0.5; 24_000], 24_000, 44_100, 1);
        assert_eq!(down.len(), 44_100);
    }

    #[test]
    fn frames_interpolate_between_samples() {
        let frames = to_device_frames(&[0.0, 1.0], 1, 2, 1);
        assert_eq!(frames, vec![0.0, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn frames_of_nothing_are_empty() {
        assert!(to_device_frames(&[], 24_000, 48_000, 2).is_empty());
        assert!(to_device_frames(&[0.1], 0, 48_000, 2).is_empty());
        assert!(to_device_frames(&[0.1], 24_000, 0, 2).is_empty());
    }

    #[test]
    fn playback_fills_then_pads_with_silence_and_reports_done() {
        let playback = Playback {
            frames: vec![0.5; 3],
            position: AtomicUsize::new(0),
            halt: AtomicBool::new(false),
            done: AtomicBool::new(false),
            error: Mutex::new(None),
        };
        let mut first = [0.0f32; 2];
        playback.fill(&mut first);
        assert_eq!(first, [0.5, 0.5]);
        assert!(!playback.done.load(Ordering::SeqCst));
        let mut second = [9.0f32; 2];
        playback.fill(&mut second);
        assert_eq!(second, [0.5, 0.0]);
        assert!(playback.done.load(Ordering::SeqCst));
    }

    #[test]
    fn halted_playback_writes_silence() {
        let playback = Playback {
            frames: vec![0.5; 10],
            position: AtomicUsize::new(0),
            halt: AtomicBool::new(true),
            done: AtomicBool::new(false),
            error: Mutex::new(None),
        };
        let mut out = [7i16; 4];
        playback.fill(&mut out);
        assert_eq!(out, [0; 4]);
        assert!(playback.done.load(Ordering::SeqCst));
    }

    #[test]
    fn config_uses_the_lexicons_and_never_the_espeak_data() {
        let dir = Path::new("C:\\voice\\kokoro");
        let files = KokoroFiles {
            model: dir.join("model.int8.onnx"),
            voices: dir.join("voices.bin"),
            tokens: dir.join("tokens.txt"),
            lexicons: vec![dir.join("lexicon-us-en.txt"), dir.join("lexicon-gb-en.txt")],
        };
        let config = tts_config(&files);
        let kokoro = &config.model.kokoro;
        assert_eq!(
            kokoro.model.as_deref(),
            Some("C:\\voice\\kokoro\\model.int8.onnx")
        );
        assert_eq!(
            kokoro.voices.as_deref(),
            Some("C:\\voice\\kokoro\\voices.bin")
        );
        assert_eq!(
            kokoro.tokens.as_deref(),
            Some("C:\\voice\\kokoro\\tokens.txt")
        );
        assert_eq!(
            kokoro.lexicon.as_deref(),
            Some("C:\\voice\\kokoro\\lexicon-us-en.txt,C:\\voice\\kokoro\\lexicon-gb-en.txt")
        );
        assert_eq!(kokoro.data_dir, None);
        assert_eq!(config.model.num_threads, 4);
    }

    #[test]
    fn missing_files_are_reported_as_not_set_up() {
        let dir = tempfile::tempdir().unwrap();
        match KokoroTts::new(dir.path(), 3) {
            Err(VoiceError::NotSetUp(message)) => assert!(message.contains("voices.bin")),
            Err(other) => panic!("unexpected error: {other}"),
            Ok(_) => panic!("expected an error"),
        }
    }

    /// Hand check with the real model: set MILO_KOKORO_DIR to the Kokoro
    /// folder and run `cargo test -p voice real_model_speaks -- --ignored
    /// --nocapture`. It loads the model, makes two sentences and plays the
    /// second through the speakers (set MILO_KOKORO_SILENT to skip playing).
    #[test]
    #[ignore = "needs the Kokoro model in MILO_KOKORO_DIR and speakers"]
    fn real_model_speaks() {
        let Some(dir) = std::env::var_os("MILO_KOKORO_DIR") else {
            eprintln!("MILO_KOKORO_DIR is not set; skipping");
            return;
        };
        let dir = PathBuf::from(dir);
        let files = kokoro_files(&dir).unwrap();
        let started = Instant::now();
        let synth = SherpaSynthesizer::load(&files).unwrap();
        eprintln!("model loaded in {:.2} s", started.elapsed().as_secs_f64());
        let started = Instant::now();
        let go = Arc::new(AtomicBool::new(false));
        let (first, rate) = synth.synthesize("Hello, I'm Milo.", 3, &go).unwrap();
        eprintln!(
            "first sentence: {:.2} s for {:.2} s of audio at {rate} Hz",
            started.elapsed().as_secs_f64(),
            first.len() as f64 / f64::from(rate)
        );
        assert_eq!(rate, 24_000);
        assert!(!first.is_empty());

        let started = Instant::now();
        let known = known_words(&files.lexicons).unwrap();
        eprintln!(
            "word list read in {:.2} s ({} words)",
            started.elapsed().as_secs_f64(),
            known.len()
        );
        for (_, spoken) in crate::lexicon::RESPELL {
            for word in spoken.split(' ') {
                assert!(known.contains(&word.to_lowercase()), "{word} of {spoken}");
            }
        }
        let phrases = [
            "I opened Notepad and launched your apps.",
            "Here are the details: three questions, two entries and four downloads.",
            "I suggested the defaults and counted the characters and tokens.",
            "Microsoft, GitHub, Groq and OneDrive are ready.",
            "I saved the PDF on your PC in the UK and copied the URL.",
            "Press Ctrl and the exe starts.",
        ];
        let mut still_unknown = Vec::new();
        for phrase in phrases {
            let before = crate::lexicon::unknown_words(phrase, &known);
            let filled = fill_lexicon_gaps(phrase, &known);
            let after = crate::lexicon::unknown_words(&filled, &known);
            eprintln!("{phrase:?} -> {filled:?} (missing before {before:?}, after {after:?})");
            still_unknown.extend(after);
            let started = Instant::now();
            let (samples, rate) = synth.synthesize(&filled, 3, &go).unwrap();
            eprintln!(
                "  made in {:.2} s for {:.2} s of audio",
                started.elapsed().as_secs_f64(),
                samples.len() as f64 / f64::from(rate)
            );
        }
        assert!(
            still_unknown.is_empty(),
            "words the lexicon still lacks: {still_unknown:?}"
        );
        // Report only (no assertion): negations with curly apostrophes, digits and app
        // names. Digits are not words to `unknown_words`, so for them read the engine's
        // own lines on stderr about words it could not find.
        let report_only = [
            "I don\u{2019}t know, and I won\u{2019}t guess.",
            "I can\u{2019}t open it because it isn\u{2019}t there.",
            "Set a timer for 5 minutes at 10:30 on 12/12/2026, and 3 apps are open.",
            "I opened Spotify, Visual Studio Code and WhatsApp.",
        ];
        for phrase in report_only {
            let filled = fill_lexicon_gaps(&speak_numbers(phrase), &known);
            let after = crate::lexicon::unknown_words(&filled, &known);
            eprintln!("report only: {phrase:?} -> {filled:?} (words still missing {after:?})");
            let (samples, rate) = synth.synthesize(&filled, 3, &go).unwrap();
            eprintln!("  {:.2} s of audio", samples.len() as f64 / f64::from(rate));
        }
        // Every word a number can turn into is in the real word list.
        let numbers = speak_numbers(
            "0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 30 40 50 60 70 80 90 \
             100 1,000 1000000 1000000000 1st 2nd 3rd 4th 5th 8th 9th 12th 20th 30th 40th \
             50th 60th 70th 80th 90th 100th 1000th 1000000th 1000000000th 3.5 50% -5 3-5 \
             9:00 17:00 10:05",
        );
        let missing = crate::lexicon::unknown_words(&numbers, &known);
        assert!(
            missing.is_empty(),
            "number words not in the list: {missing:?}"
        );

        let text = fill_lexicon_gaps("I opened your notes and saved the file for you.", &known);
        for speaker in [3, 11, 21] {
            let started = Instant::now();
            let (samples, rate) = synth.synthesize(&text, speaker, &go).unwrap();
            eprintln!(
                "speaker {speaker}: {:.2} s for {:.2} s of audio",
                started.elapsed().as_secs_f64(),
                samples.len() as f64 / f64::from(rate)
            );
            assert!(samples.len() > rate as usize, "under a second of audio");
            assert!(samples.iter().any(|s| s.abs() > 0.01), "only silence");
        }
        // A stop must end a long synthesis soon (sherpa checks once per
        // sentence it has made).
        let long = "This is the first sentence of a long reply. ".repeat(6);
        let cancel = Arc::new(AtomicBool::new(false));
        let canceller = Arc::clone(&cancel);
        let started = Instant::now();
        let timer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            canceller.store(true, Ordering::SeqCst);
        });
        let _ = synth.synthesize(&long, 3, &cancel);
        timer.join().unwrap();
        let took = started.elapsed();
        eprintln!(
            "long synthesis cancelled at 0.30 s returned after {:.2} s",
            took.as_secs_f64()
        );
        let started = Instant::now();
        let (full, rate) = synth.synthesize(&long, 3, &go).unwrap();
        eprintln!(
            "the same text uncancelled: {:.2} s for {:.2} s of audio",
            started.elapsed().as_secs_f64(),
            full.len() as f64 / f64::from(rate)
        );
        assert!(took < started.elapsed(), "cancelling did not shorten it");

        if std::env::var_os("MILO_KOKORO_SILENT").is_some() {
            return;
        }
        let tts =
            KokoroTts::with_parts(Box::new(synth), Box::new(CpalPlayer), 3).with_known_words(known);
        tts.speak("This is how I sound.").unwrap();
    }
}
