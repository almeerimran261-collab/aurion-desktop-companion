//! Manual check: records 3 seconds from the default microphone and reports
//! what it heard. Run it yourself and speak: `cargo run -p voice --example mic_check`.

use std::time::Duration;

use voice::{CpalRecorder, Recorder};

fn main() {
    let recorder = CpalRecorder::new();
    if let Err(err) = recorder.start() {
        eprintln!("Could not start recording: {err}");
        return;
    }
    println!("Recording for 3 seconds, please speak...");
    std::thread::sleep(Duration::from_secs(3));
    match recorder.stop() {
        Ok(recording) => {
            let peak = recording
                .samples
                .iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            println!("samples: {}", recording.samples.len());
            println!("sample rate: {}", recording.sample_rate);
            println!("channels: {}", recording.channels);
            println!("peak level: {peak:.4}");
            println!("ignored audio glitches: {}", recorder.glitch_count());
        }
        Err(err) => eprintln!("Could not finish recording: {err}"),
    }
}
