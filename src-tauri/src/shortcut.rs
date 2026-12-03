//! The global shortcut that summons AURION from anywhere.

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Sent to the UI so it can focus the command box. Must match `FOCUS_EVENT` in `ui/src/tauriApi.ts`.
pub const FOCUS_EVENT: &str = "aurion://focus-input";

/// The shortcut currently registered by AURION, so a failed replacement can be undone.
#[derive(Default)]
pub struct ActiveShortcut(pub Mutex<Option<String>>);

/// Replace the registered shortcut with `shortcut`. On failure the previous shortcut is
/// restored and a plain-language message is returned. Never panics.
pub fn register(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = active
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous = current.clone();

    let _ = app.global_shortcut().unregister_all();
    match bind(app, shortcut) {
        Ok(()) => {
            *current = Some(shortcut.to_string());
            Ok(())
        }
        Err(err) => {
            if let Some(old) = previous {
                if bind(app, &old).is_err() {
                    *current = None;
                }
            }
            Err(format!(
                "Could not use {shortcut}; another program may already use it ({err})."
            ))
        }
    }
}

/// Put the registration back to exactly `registered` (or to nothing when `None`), used to undo
/// a replacement when a later step of a save fails.
pub fn restore(app: &AppHandle, registered: Option<&str>) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = active
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = app.global_shortcut().unregister_all();
    match registered {
        None => {
            *current = None;
            Ok(())
        }
        Some(old) => match bind(app, old) {
            Ok(()) => {
                *current = Some(old.to_string());
                Ok(())
            }
            Err(err) => {
                *current = None;
                Err(format!(
                    "Your previous shortcut {old} could not be restored ({err}), so no shortcut is active."
                ))
            }
        },
    }
}

fn bind(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                summon_or_hide(app);
            }
        })
        .map_err(|err| err.to_string())
}

/// Show and focus the window and tell the UI to focus its input; if it is already in front,
/// hide it instead.
fn summon_or_hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let in_front = window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false);
    if in_front {
        let _ = window.hide();
        return;
    }
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    if let Err(err) = app.emit(FOCUS_EVENT, ()) {
        eprintln!("aurion: could not tell the UI to focus its input: {err}");
    }
}
