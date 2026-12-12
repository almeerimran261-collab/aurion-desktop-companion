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
            "<!doctype html><title>Milo</title><p>UI not built. Run: pnpm.cmd -C ui build</p>",
        );
    }
    // Listing the app's commands makes each one need an `allow-<command>` permission, so the
    // capability files decide which window may call what. Keep in step with `generate_handler!`.
    let attributes =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "submit_command",
            "cancel",
            "get_settings",
            "save_settings",
            "hide_window",
            "answer_confirmation",
            "clear_chat",
            "resize_island",
            "open_settings",
            "has_api_key",
            "set_api_key",
            "delete_api_key",
            "get_voice_status",
            "preview_voice",
            "get_visualizer_view",
        ]));
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("tauri build failed: {error:#}");
    }
}
