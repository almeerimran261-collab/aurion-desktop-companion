//! The one place that hides the main window.
//!
//! The microphone must never stay on behind a window nobody can see, so every hide goes
//! through `hide_main`, which first tells the voice runtime. Do not call `window.hide()`
//! anywhere else (the `--hidden` startup hide in `lib.rs` is the only exception: it runs
//! before the voice runtime exists and nothing is recording).

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::voice_runtime::VoiceRuntime;

/// Stop any recording, then hide the window.
pub fn hide_main(app: &AppHandle) {
    stop_mic(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

/// The window is no longer seen (minimized): stop any recording.
pub fn stop_mic(app: &AppHandle) {
    if let Some(runtime) = app.try_state::<Arc<VoiceRuntime>>() {
        runtime.on_window_hidden();
    }
}

/// True when the user can see the window: shown and not minimized.
pub fn is_seen(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|window| {
        seen(
            window.is_visible().unwrap_or(false),
            window.is_minimized().unwrap_or(false),
        )
    })
}

fn seen(visible: bool, minimized: bool) -> bool {
    visible && !minimized
}

#[cfg(test)]
mod tests {
    use super::seen;

    #[test]
    fn only_a_shown_unminimized_window_counts_as_seen() {
        assert!(seen(true, false));
        assert!(!seen(true, true));
        assert!(!seen(false, false));
        assert!(!seen(false, true));
    }
}
