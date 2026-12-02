use std::fs;
use std::path::Path;

fn main() {
    // Tauri embeds ui/dist at compile time. Give a fresh clone (and CI) a placeholder
    // so `cargo test` works before the UI has been built. A real UI build replaces it.
    let dist = Path::new("../ui/dist");
    let index = dist.join("index.html");
    if !index.exists() {
        let _ = fs::create_dir_all(dist);
        let _ = fs::write(
            &index,
            "<!doctype html><title>AURION</title><p>UI not built. Run: pnpm.cmd -C ui build</p>",
        );
    }
    tauri_build::build()
}
