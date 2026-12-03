# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/); versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Added
- Milestone 2: configurable global shortcut (default `Ctrl+Alt+Space`) that summons AURION and focuses the command box; press again to hide.
- Settings screen to add or remove your own apps (full path to an `.exe`) and sites, and to change the shortcut. Settings live in `%APPDATA%\dev.aurion.desktop\settings.json`; a damaged file is kept as `settings.json.bad` and defaults are used with a warning.
- Changes apply immediately without a restart; a command already running keeps the settings it started with.
- Escape cancels a running command, or hides the window when idle.
- New `settings` crate (load, validate, save, merge into the allowlist).

### Changed
- Commands rejected because AURION is busy are now recorded in the audit log.
- `open` crate pinned to `>=5.4.5`; the UI test script no longer passes with zero tests.

- Milestone 1 walking skeleton: typed commands (`open <app>`, `open <site>`, `open folder`, `open file`, `cancel`) flow through router, safety validation and a Windows launcher.
- Assistant state machine (Idle, Listening, Processing, Speaking, Error) with cancel from any state.
- Safety checks: app and site allowlists, http/https only, an allowlist of document/media file types for "open file", UNC and relative path rejection.
- Append-only audit log of every command.
- Tauri shell with tray icon and a React command panel.
- Rust-to-TypeScript type generation with a CI drift check.
