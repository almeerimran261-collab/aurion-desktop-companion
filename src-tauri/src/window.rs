//! The one place that hides the main window.
//!
//! The microphone must never stay on behind a window nobody can see, and no question may wait
//! there for an answer, so every hide goes through `hide_main` (and a minimize through
//! `minimized`). Do not call `window.hide()` anywhere else (the `--hidden` startup hide in
//! `lib.rs` is the only exception: it runs before the voice runtime and the assistant exist,
//! so nothing is recording and nothing has been asked).

use std::sync::Arc;

use milo_core::Assistant;
use tauri::{AppHandle, Manager};

use crate::voice_runtime::VoiceRuntime;

/// Stop any recording, hide the window, then drop any open question. Call on the main
/// thread, where the hide takes effect at once.
pub fn hide_main(app: &AppHandle) {
    hide_in_order(
        || stop_mic(app),
        || {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        },
        || drop_question(app),
    );
}

/// The window has been minimized: stop any recording and drop any open question.
pub fn minimized(app: &AppHandle) {
    stop_mic(app);
    drop_question(app);
}

/// The microphone goes off before the window disappears. The question is dropped only after
/// `is_seen` reports the window hidden: a suggestion that is being asked meanwhile is then
/// either dropped here or sees the hidden window itself.
fn hide_in_order(stop_mic: impl FnOnce(), hide: impl FnOnce(), drop_question: impl FnOnce()) {
    stop_mic();
    hide();
    drop_question();
}

fn stop_mic(app: &AppHandle) {
    if let Some(runtime) = app.try_state::<Arc<VoiceRuntime>>() {
        runtime.on_window_hidden();
    }
}

fn drop_question(app: &AppHandle) {
    if let Some(assistant) = app.try_state::<Arc<Assistant>>() {
        assistant.drop_pending();
    }
}

/// True when the user can see the window: shown and not minimized.
///
/// Off the main thread this waits for the main thread to answer, so never call it with a
/// lock held that the main thread may take.
pub fn is_seen(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|window| {
        seen(
            window.is_visible().unwrap_or(false),
            window.is_minimized().unwrap_or(false),
        )
    })
}

/// Only the main window is the island.
pub fn is_island_label(label: &str) -> bool {
    label == "main"
}

fn seen(visible: bool, minimized: bool) -> bool {
    visible && !minimized
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::{hide_in_order, is_island_label, seen};

    #[test]
    fn a_hide_stops_the_microphone_first_and_drops_the_question_last() {
        let steps = RefCell::new(Vec::new());
        let step = |name| steps.borrow_mut().push(name);

        hide_in_order(|| step("mic"), || step("hide"), || step("question"));

        assert_eq!(steps.into_inner(), ["mic", "hide", "question"]);
    }

    #[test]
    fn only_a_shown_unminimized_window_counts_as_seen() {
        assert!(seen(true, false));
        assert!(!seen(true, true));
        assert!(!seen(false, false));
        assert!(!seen(false, true));
    }

    #[test]
    fn only_the_main_label_is_the_island() {
        assert!(is_island_label("main"));
        assert!(!is_island_label("settings"));
        assert!(!is_island_label(""));
        assert!(!is_island_label("Main"));
    }
}
