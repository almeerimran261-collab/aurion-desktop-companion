# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/); versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Added
- Milestone 1 walking skeleton: typed commands (`open <app>`, `open <site>`, `open folder`, `open file`, `cancel`) flow through router, safety validation and a Windows launcher.
- Assistant state machine (Idle, Listening, Processing, Speaking, Error) with cancel from any state.
- Safety checks: app and site allowlists, http/https only, an allowlist of document/media file types for "open file", UNC and relative path rejection.
- Append-only audit log of every command.
- Tauri shell with tray icon and a React command panel.
- Rust-to-TypeScript type generation with a CI drift check.
