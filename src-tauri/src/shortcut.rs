//! The global shortcuts: one summons Milo from anywhere, the other is push-to-talk.

use std::sync::mpsc::Sender;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Sent to the UI so it can focus the command box. Must match `FOCUS_EVENT` in `ui/src/tauriApi.ts`.
pub const FOCUS_EVENT: &str = "milo://focus-input";

/// Which of Milo's two shortcuts a key belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Summon,
    PushToTalk,
}

impl Role {
    fn purpose(self) -> &'static str {
        match self {
            Role::Summon => "to show Milo",
            Role::PushToTalk => "for push-to-talk",
        }
    }
}

/// The shortcuts Milo has actually registered. Either can be missing, for example when
/// another program owned the push-to-talk key at startup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registered {
    pub summon: Option<String>,
    pub push_to_talk: Option<String>,
}

impl Registered {
    /// Both shortcuts, as the settings ask for them.
    pub fn both(summon: &str, push_to_talk: &str) -> Self {
        Self {
            summon: Some(summon.to_string()),
            push_to_talk: Some(push_to_talk.to_string()),
        }
    }

    fn keys(&self) -> impl Iterator<Item = (Role, &str)> {
        [
            (Role::Summon, self.summon.as_deref()),
            (Role::PushToTalk, self.push_to_talk.as_deref()),
        ]
        .into_iter()
        .filter_map(|(role, key)| key.map(|key| (role, key)))
    }

    fn set(&mut self, role: Role, key: &str) {
        let slot = match role {
            Role::Summon => &mut self.summon,
            Role::PushToTalk => &mut self.push_to_talk,
        };
        *slot = Some(key.to_string());
    }
}

/// The shortcuts currently registered by Milo, so a failed replacement can be undone.
#[derive(Default)]
pub struct ActiveShortcut(pub Mutex<Registered>);

/// A push-to-talk key event, handed to the voice thread in the order it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceKey {
    Press,
    Release,
}

/// Where the push-to-talk handler sends key events (see `lib.rs`).
pub struct VoiceKeys(pub Sender<VoiceKey>);

/// Binds global shortcuts. The real one talks to the OS; tests use a fake.
trait Binder {
    fn unbind_all(&mut self);
    fn bind(&mut self, role: Role, key: &str) -> Result<(), String>;
}

struct TauriBinder<'a>(&'a AppHandle);

impl Binder for TauriBinder<'_> {
    fn unbind_all(&mut self) {
        let _ = self.0.global_shortcut().unregister_all();
    }
    fn bind(&mut self, role: Role, key: &str) -> Result<(), String> {
        match role {
            Role::Summon => bind_summon(self.0, key),
            Role::PushToTalk => bind_push_to_talk(self.0, key),
        }
    }
}

/// At startup: bind each shortcut that can be bound, so a taken push-to-talk key never costs
/// the summon key (or the other way round). Returns what is registered and, if anything
/// failed, a plain-language warning naming each shortcut that could not be used.
pub fn register_at_startup(
    app: &AppHandle,
    summon: &str,
    push_to_talk: &str,
) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = lock(&active.0);
    let (registered, warning) = startup_with(&mut TauriBinder(app), summon, push_to_talk);
    *current = registered;
    warning.map_or(Ok(()), Err)
}

/// Replace the registered shortcuts with `summon` and `push_to_talk`, all or nothing. On
/// failure the previous registration is put back and a plain-language message names the
/// shortcut that could not be used. Never panics.
pub fn register(app: &AppHandle, summon: &str, push_to_talk: &str) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = lock(&active.0);
    let wanted = Registered::both(summon, push_to_talk);
    let (registered, result) = replace_with(&mut TauriBinder(app), &current, &wanted);
    *current = registered;
    result
}

/// Put the registration back to exactly `registered`, used to undo a replacement when a later
/// step of a save fails.
pub fn restore(app: &AppHandle, registered: &Registered) -> Result<(), String> {
    let active = app.state::<ActiveShortcut>();
    let mut current = lock(&active.0);
    let (now, result) = restore_with(&mut TauriBinder(app), registered);
    *current = now;
    result
}

fn startup_with(
    binder: &mut impl Binder,
    summon: &str,
    push_to_talk: &str,
) -> (Registered, Option<String>) {
    binder.unbind_all();
    let mut registered = Registered::default();
    let mut problems = Vec::new();
    for (role, key) in Registered::both(summon, push_to_talk).keys() {
        match binder.bind(role, key) {
            Ok(()) => registered.set(role, key),
            Err(err) => problems.push(could_not_use(role, key, &err)),
        }
    }
    let warning = (!problems.is_empty()).then(|| problems.join(" "));
    (registered, warning)
}

fn replace_with(
    binder: &mut impl Binder,
    previous: &Registered,
    wanted: &Registered,
) -> (Registered, Result<(), String>) {
    binder.unbind_all();
    for (role, key) in wanted.keys() {
        if let Err(err) = binder.bind(role, key) {
            let mut message = could_not_use(role, key, &err);
            let (restored, result) = restore_with(binder, previous);
            if let Err(restore_error) = result {
                message = format!("{message} {restore_error}");
            }
            return (restored, Err(message));
        }
    }
    (wanted.clone(), Ok(()))
}

/// Bind exactly `registered`, keeping whatever can be bound and naming what could not.
fn restore_with(
    binder: &mut impl Binder,
    registered: &Registered,
) -> (Registered, Result<(), String>) {
    binder.unbind_all();
    let mut now = Registered::default();
    let mut problems = Vec::new();
    for (role, key) in registered.keys() {
        match binder.bind(role, key) {
            Ok(()) => now.set(role, key),
            Err(err) => problems.push(format!(
                "Your previous shortcut {key} {} could not be restored ({err}), so it is not active.",
                role.purpose()
            )),
        }
    }
    let result = if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join(" "))
    };
    (now, result)
}

fn could_not_use(role: Role, key: &str, err: &str) -> String {
    format!(
        "Could not use {key} {}; another program may already use it ({err}).",
        role.purpose()
    )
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
                        eprintln!("milo: the voice thread has stopped; push-to-talk is ignored");
                    }
                }
                None => eprintln!("milo: push-to-talk pressed before voice was ready"),
            }
        })
        .map_err(|err| err.to_string())
}

/// What the summon key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SummonAction {
    Hide,
    Show,
}

/// The summon key toggles by visibility alone: Windows may refuse the island focus, and a
/// rule that also needed focus could then never hide it.
fn summon_action(visible: bool) -> SummonAction {
    if visible {
        SummonAction::Hide
    } else {
        SummonAction::Show
    }
}

/// Show and focus the window and tell the UI to focus its input; if it is visible, hide it
/// instead.
fn summon_or_hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if summon_action(window.is_visible().unwrap_or(false)) == SummonAction::Hide {
        crate::window::hide_main(app);
        return;
    }
    crate::island::show(app);
    if let Err(err) = app.emit(FOCUS_EVENT, ()) {
        eprintln!("milo: could not tell the UI to focus its input: {err}");
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Keys in `taken` are owned by another program.
    #[derive(Default)]
    struct FakeBinder {
        taken: HashSet<String>,
        bound: Vec<(Role, String)>,
    }

    impl FakeBinder {
        fn taking(keys: &[&str]) -> Self {
            Self {
                taken: keys.iter().map(|k| k.to_string()).collect(),
                bound: Vec::new(),
            }
        }
    }

    impl Binder for FakeBinder {
        fn unbind_all(&mut self) {
            self.bound.clear();
        }
        fn bind(&mut self, role: Role, key: &str) -> Result<(), String> {
            if self.taken.contains(key) {
                return Err("HotKey already registered".into());
            }
            self.bound.push((role, key.to_string()));
            Ok(())
        }
    }

    const SUMMON: &str = "Ctrl+Alt+A";
    const TALK: &str = "Ctrl+Alt+V";

    #[test]
    fn the_summon_key_hides_a_visible_island_focused_or_not() {
        assert_eq!(summon_action(true), SummonAction::Hide);
    }

    #[test]
    fn the_summon_key_shows_a_hidden_island() {
        assert_eq!(summon_action(false), SummonAction::Show);
    }

    #[test]
    fn startup_binds_both_when_both_are_free() {
        let mut b = FakeBinder::default();
        let (registered, warning) = startup_with(&mut b, SUMMON, TALK);
        assert_eq!(registered, Registered::both(SUMMON, TALK));
        assert_eq!(warning, None);
        assert_eq!(
            b.bound,
            vec![
                (Role::Summon, SUMMON.into()),
                (Role::PushToTalk, TALK.into())
            ]
        );
    }

    #[test]
    fn startup_with_push_to_talk_taken_keeps_the_summon_key() {
        let mut b = FakeBinder::taking(&[TALK]);
        let (registered, warning) = startup_with(&mut b, SUMMON, TALK);
        assert_eq!(b.bound, vec![(Role::Summon, SUMMON.into())]);
        assert_eq!(registered.summon.as_deref(), Some(SUMMON));
        assert_eq!(registered.push_to_talk, None);
        let warning = warning.expect("a warning");
        assert!(
            warning.starts_with("Could not use Ctrl+Alt+V for push-to-talk; another program"),
            "{warning}"
        );
        assert!(!warning.contains(SUMMON), "{warning}");
    }

    #[test]
    fn startup_with_summon_taken_warns_and_keeps_push_to_talk() {
        let mut b = FakeBinder::taking(&[SUMMON]);
        let (registered, warning) = startup_with(&mut b, SUMMON, TALK);
        assert_eq!(b.bound, vec![(Role::PushToTalk, TALK.into())]);
        assert_eq!(registered.summon, None);
        assert_eq!(registered.push_to_talk.as_deref(), Some(TALK));
        let warning = warning.expect("a warning");
        assert!(
            warning.starts_with("Could not use Ctrl+Alt+A to show Milo; another program"),
            "{warning}"
        );
    }

    #[test]
    fn startup_with_both_taken_names_both() {
        let mut b = FakeBinder::taking(&[SUMMON, TALK]);
        let (registered, warning) = startup_with(&mut b, SUMMON, TALK);
        assert!(b.bound.is_empty());
        assert_eq!(registered, Registered::default());
        let warning = warning.expect("a warning");
        assert!(
            warning.contains(SUMMON) && warning.contains(TALK),
            "{warning}"
        );
    }

    #[test]
    fn replace_succeeds_with_both_free() {
        let mut b = FakeBinder::default();
        let previous = Registered::both(SUMMON, TALK);
        let wanted = Registered::both("Ctrl+Alt+B", "Ctrl+Alt+C");
        let (registered, result) = replace_with(&mut b, &previous, &wanted);
        assert_eq!(result, Ok(()));
        assert_eq!(registered, wanted);
        assert_eq!(b.bound.len(), 2);
    }

    #[test]
    fn replace_failure_restores_the_previous_pair_and_names_the_key() {
        let mut b = FakeBinder::taking(&["Ctrl+Alt+C"]);
        let previous = Registered::both(SUMMON, TALK);
        let wanted = Registered::both("Ctrl+Alt+B", "Ctrl+Alt+C");
        let (registered, result) = replace_with(&mut b, &previous, &wanted);
        let message = result.unwrap_err();
        assert!(
            message.starts_with("Could not use Ctrl+Alt+C for push-to-talk; another program"),
            "{message}"
        );
        assert_eq!(registered, previous);
        assert_eq!(
            b.bound,
            vec![
                (Role::Summon, SUMMON.into()),
                (Role::PushToTalk, TALK.into())
            ]
        );
    }

    #[test]
    fn replace_failure_restores_a_partial_startup_registration() {
        // Startup lost push-to-talk; a failed save must keep the summon key working.
        let mut b = FakeBinder::taking(&[TALK]);
        let previous = Registered {
            summon: Some(SUMMON.into()),
            push_to_talk: None,
        };
        let (registered, result) = replace_with(&mut b, &previous, &Registered::both(SUMMON, TALK));
        assert!(result.is_err());
        assert_eq!(registered, previous);
        assert_eq!(b.bound, vec![(Role::Summon, SUMMON.into())]);
    }

    #[test]
    fn restore_reports_a_key_that_cannot_come_back() {
        let mut b = FakeBinder::taking(&[TALK]);
        let (registered, result) = restore_with(&mut b, &Registered::both(SUMMON, TALK));
        let message = result.unwrap_err();
        assert!(message.contains(TALK), "{message}");
        assert_eq!(registered.summon.as_deref(), Some(SUMMON));
        assert_eq!(registered.push_to_talk, None);
    }
}
