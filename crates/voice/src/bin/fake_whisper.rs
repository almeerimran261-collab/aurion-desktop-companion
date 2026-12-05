//! Stand-in for whisper-cli used by tests. Behaviour depends on the wav file name.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let wav = args
        .windows(2)
        .find(|w| w[0] == "-f")
        .map(|w| w[1].clone())
        .unwrap_or_default();
    let name = std::path::Path::new(&wav)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.as_str() {
        "silence.wav" => println!("[BLANK_AUDIO]"),
        "speech.wav" => println!("open notepad"),
        "punct.wav" => println!(" Open Notepad."),
        "noise.wav" => println!(" Thank you."),
        "long.wav" => println!("{}", "a".repeat(10_000)),
        "crash.wav" => std::process::exit(1),
        "hang.wav" => std::thread::sleep(std::time::Duration::from_secs(30)),
        _ => {}
    }
}
