//! Manual check: speaks its first argument through the system voice.
//! Run: cargo run -p voice --example say -- "Opened notepad"

use voice::{speakable, SystemTts, TtsEngine};

fn main() {
    let text = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Hello from Aurion".into());
    let tts = match SystemTts::new() {
        Ok(tts) => tts,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = tts.speak(&speakable(&text)) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
