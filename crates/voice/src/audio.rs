use crate::stt::VoiceError;
use std::path::Path;

pub struct Recording {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

const TARGET_RATE: u32 = 16_000;

/// Converts a recording to what whisper expects: mono, 16 kHz, 16-bit.
pub fn to_whisper_samples(r: &Recording) -> Vec<i16> {
    let channels = usize::from(r.channels.max(1));
    if r.sample_rate == 0 {
        return Vec::new();
    }
    let mono: Vec<f32> = r
        .samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();
    if mono.is_empty() {
        return Vec::new();
    }
    let out_len = (mono.len() as u64 * u64::from(TARGET_RATE) / u64::from(r.sample_rate)) as usize;
    let step = f64::from(r.sample_rate) / f64::from(TARGET_RATE);
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * step;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = mono[idx.min(mono.len() - 1)];
            let b = mono[(idx + 1).min(mono.len() - 1)];
            let v = a + (b - a) * frac;
            (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}

/// Writes 16 kHz mono 16-bit PCM.
pub fn write_wav(path: &Path, samples: &[i16]) -> Result<(), VoiceError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let fail =
        |e: hound::Error| VoiceError::Recording(format!("I couldn't save the recording: {e}"));
    let mut writer = hound::WavWriter::create(path, spec).map_err(fail)?;
    for s in samples {
        writer.write_sample(*s).map_err(fail)?;
    }
    writer.finalize().map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(samples: Vec<f32>, sample_rate: u32, channels: u16) -> Recording {
        Recording {
            samples,
            sample_rate,
            channels,
        }
    }

    #[test]
    fn stereo_44100_becomes_mono_16000_with_expected_length() {
        let r = rec(vec![0.1; 44_100 * 2], 44_100, 2);
        assert_eq!(to_whisper_samples(&r).len(), 16_000);
    }

    #[test]
    fn resampling_keeps_a_sine_wave_roughly_intact() {
        let samples: Vec<f32> = (0..48_000)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let out = to_whisper_samples(&rec(samples, 48_000, 1));
        let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
        let expected = 0.5 * 32767.0;
        assert!((peak - expected).abs() / expected < 0.05, "peak {peak}");
    }

    #[test]
    fn samples_are_clamped_not_wrapped() {
        let out = to_whisper_samples(&rec(vec![1.5, -1.5], 16_000, 1));
        assert_eq!(out, vec![i16::MAX, i16::MIN]);
    }

    #[test]
    fn empty_recording_gives_empty_samples() {
        assert!(to_whisper_samples(&rec(vec![], 44_100, 2)).is_empty());
    }

    #[test]
    fn write_wav_round_trips_with_hound() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let data: Vec<i16> = vec![0, 100, -100, i16::MAX, i16::MIN];
        write_wav(&p, &data).unwrap();
        let mut reader = hound::WavReader::open(&p).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.bits_per_sample, 16);
        let back: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(back, data);
    }
}
