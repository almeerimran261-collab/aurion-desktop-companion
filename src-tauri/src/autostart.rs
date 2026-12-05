//! Optional "start with Windows".

use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

/// The argument the autostart entry passes, so a start with Windows lives in the tray only.
pub const HIDDEN_FLAG: &str = "--hidden";

/// True when the process was started with the autostart flag.
pub fn started_hidden(args: &[String]) -> bool {
    args.iter().any(|arg| arg == HIDDEN_FLAG)
}

/// The OS autostart entry. The real one is the plugin; tests use a fake.
trait Launcher {
    fn is_enabled(&self) -> Result<bool, String>;
    fn enable(&mut self) -> Result<(), String>;
    fn disable(&mut self) -> Result<(), String>;
}

struct PluginLauncher<'a>(&'a AppHandle);

impl Launcher for PluginLauncher<'_> {
    fn is_enabled(&self) -> Result<bool, String> {
        self.0.autolaunch().is_enabled().map_err(|e| e.to_string())
    }
    fn enable(&mut self) -> Result<(), String> {
        self.0.autolaunch().enable().map_err(|e| e.to_string())
    }
    fn disable(&mut self) -> Result<(), String> {
        self.0.autolaunch().disable().map_err(|e| e.to_string())
    }
}

/// Make "start with Windows" match `enabled`. Does nothing when it already does. On success
/// returns the state it had before, so a later failed step can put it back with another
/// `apply`. Never reports success unless the entry really changed.
pub fn apply(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    apply_with(&mut PluginLauncher(app), enabled)
}

fn apply_with(launcher: &mut impl Launcher, enabled: bool) -> Result<bool, String> {
    let previous = launcher
        .is_enabled()
        .map_err(|err| format!("Could not check whether AURION starts with Windows ({err})."))?;
    if previous == enabled {
        return Ok(previous);
    }
    let verb = if enabled { "turn on" } else { "turn off" };
    let changed = if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    };
    changed.map_err(|err| format!("Could not {verb} start with Windows ({err})."))?;
    match launcher.is_enabled() {
        Ok(now) if now == enabled => Ok(previous),
        _ => Err(format!(
            "Could not {verb} start with Windows; Windows did not accept the change."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    #[derive(Default)]
    struct FakeLauncher {
        on: bool,
        fail_enable: bool,
        fail_check: bool,
        ignore_change: bool,
        calls: Vec<&'static str>,
    }

    impl Launcher for FakeLauncher {
        fn is_enabled(&self) -> Result<bool, String> {
            if self.fail_check {
                return Err("registry unreadable".into());
            }
            Ok(self.on)
        }
        fn enable(&mut self) -> Result<(), String> {
            self.calls.push("enable");
            if self.fail_enable {
                return Err("access denied".into());
            }
            self.on = self.on || !self.ignore_change;
            Ok(())
        }
        fn disable(&mut self) -> Result<(), String> {
            self.calls.push("disable");
            self.on = self.on && self.ignore_change;
            Ok(())
        }
    }

    #[test]
    fn apply_enables_when_off_and_returns_the_previous_state() {
        let mut l = FakeLauncher::default();
        assert_eq!(apply_with(&mut l, true), Ok(false));
        assert!(l.on);
        assert_eq!(l.calls, vec!["enable"]);
    }

    #[test]
    fn apply_disables_when_on() {
        let mut l = FakeLauncher {
            on: true,
            ..Default::default()
        };
        assert_eq!(apply_with(&mut l, false), Ok(true));
        assert!(!l.on);
    }

    #[test]
    fn apply_does_not_touch_the_entry_when_it_already_matches() {
        let mut l = FakeLauncher {
            on: true,
            ..Default::default()
        };
        assert_eq!(apply_with(&mut l, true), Ok(true));
        let mut l = FakeLauncher::default();
        assert_eq!(apply_with(&mut l, false), Ok(false));
        assert!(l.calls.is_empty());
    }

    #[test]
    fn apply_failure_is_plain_language_and_leaves_state() {
        let mut l = FakeLauncher {
            fail_enable: true,
            ..Default::default()
        };
        let message = apply_with(&mut l, true).unwrap_err();
        assert!(message.starts_with("Could not turn on start with Windows"));
        assert!(!l.on);
    }

    #[test]
    fn apply_fails_when_the_state_cannot_be_read() {
        let mut l = FakeLauncher {
            fail_check: true,
            ..Default::default()
        };
        assert!(apply_with(&mut l, true).is_err());
        assert!(l.calls.is_empty());
    }

    #[test]
    fn apply_never_reports_success_when_the_change_did_not_stick() {
        let mut l = FakeLauncher {
            ignore_change: true,
            ..Default::default()
        };
        assert!(apply_with(&mut l, true).is_err());
    }

    #[test]
    fn should_start_hidden_when_hidden_flag_present() {
        assert!(started_hidden(&args(&["aurion.exe", "--hidden"])));
    }

    #[test]
    fn should_start_visible_without_the_flag() {
        assert!(!started_hidden(&args(&["aurion.exe"])));
        assert!(!started_hidden(&[]));
    }

    #[test]
    fn should_start_hidden_ignores_unrelated_arguments() {
        assert!(!started_hidden(&args(&[
            "aurion.exe",
            "--verbose",
            "hidden"
        ])));
        assert!(started_hidden(&args(&[
            "aurion.exe",
            "--verbose",
            "--hidden"
        ])));
    }
}
