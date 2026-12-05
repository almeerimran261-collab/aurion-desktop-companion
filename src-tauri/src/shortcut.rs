//! The global shortcuts: one summons AURION from anywhere, the other is push-to-talk.

use std::sync::mpsc::Sender;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Sent to the UI so it can focus the command box. Must match `FOCUS_EVENT` in `ui/src/tauriApi.ts`.
pub const FOCUS_EVENT: &str = "aurion://focus-input";

/// The pair of shortcuts AURION has registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registered {
    pub summon: String,
    pub push_to_talk: String,
}

/// The shortcuts currently registered by AURION, so a failed replacement can be undone.
#[derive(Default)]
pub struct ActiveShortcut(pub Mutex<Option<Registered>>);

/// A push-to-talk key event, handed to the voice thread in the order it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceKey {
    Press,
    Release,
}

/// Where the push-to-talk handler sends key events (see `lib.rs`).
pub struct VoiceKeys(pub Sender<VoiceKey>);

/// Replace the registered shortcuts with `summon` and `push_to_talk`. On failure the previous
/// pair is restored and a plain-language message is returned. Never panics.
pub fn register(app: &AppHandle, summon: &str, push_to_talk: &str) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = lock(&active.0);
    let previous = current.clone();

    let wanted = Registered {
        summon: summon.to_string(),
        push_to_talk: push_to_talk.to_string(),
    };
    match bind_both(app, &wanted) {
        Ok(()) => {
            *current = Some(wanted);
            Ok(())
        }
        Err((failed, err)) => {
            if let Some(old) = previous {
                if bind_both(app, &old).is_err() {
                    *current = None;
                }
            }
            Err(format!(
                "Could not use {failed}; another program may already use it ({err})."
            ))
        }
    }
}

/// Put the registration back to exactly `registered` (or to nothing when `None`), used to undo
/// a replacement when a later step of a save fails.
pub fn restore(app: &AppHandle, registered: Option<&Registered>) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = lock(&active.0);
    match registered {
        None => {
            let _ = app.global_shortcut().unregister_all();
            *current = None;
            Ok(())
        }
        Some(old) => match bind_both(app, old) {
            Ok(()) => {
                *current = Some(old.clone());
                Ok(())
            }
            Err((failed, err)) => {
                *current = None;
                Err(format!(
                    "Your previous shortcut {failed} could not be restored ({err}), so no shortcut is active."
                ))
            }
        },
    }
}

/// Unregister everything, then bind both shortcuts. If either fails nothing stays bound,
/// and the shortcut that failed is returned with the reason.
fn bind_both(app: &AppHandle, pair: &Registered) -> Result<(), (String, String)> {
    let _ = app.global_shortcut().unregister_all();
    let result = bind_summon(app, &pair.summon)
        .map_err(|err| (pair.summon.clone(), err))
        .and_then(|()| {
            bind_push_to_talk(app, &pair.push_to_talk)
                .map_err(|err| (pair.push_to_talk.clone(), err))
        });
    if result.is_err() {
        let _ = app.global_shortcut().unregister_all();
    }
    result
}

fn bind_summon(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                summon_or_hide(app);
            }
        })
        .map_err(|err| err.to_string())
}

/// Windows re-sends `Pressed` while the key is held; the voice runtime ignores the repeats.
fn bind_push_to_talk(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _shortcut, event| {
            let key = match event.state {
                ShortcutState::Pressed => VoiceKey::Press,
                ShortcutState::Released => VoiceKey::Release,
            };
            match app.try_state::<VoiceKeys>() {
                Some(keys) => {
                    if keys.0.send(key).is_err() {
                        eprintln!("aurion: the voice thread has stopped; push-to-talk is ignored");
                    }
                }
                None => eprintln!("aurion: push-to-talk pressed before voice was ready"),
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

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
