# AURION — Personal AI Desktop Companion

A Windows desktop assistant built with **Tauri 2 + Rust** and a **React/TypeScript** UI.
Type a command such as `open github`, `open notepad` or `open folder D:\work`, and AURION opens it, showing its state (Idle, Listening, Processing, Speaking, Error) and always reporting exactly what happened.

**Status:** Milestone 2 (global shortcut and settings). Typed commands only; voice, LLM chat and the VS Code explainer come in later milestones. See the [design](docs/superpowers/specs/2026-12-02-aurion-design.md) and [architecture](docs/architecture.md).

## What works today

| You type | AURION does |
|---|---|
| `open notepad`, `launch calculator` | Starts an app from the allowlist |
| `open github`, `go to youtube`, `open example.org` | Opens the site in your browser (http/https only) |
| `open folder D:\work`, `open the D:\work folder` | Opens the folder in Explorer |
| `open file D:\notes.txt` | Opens the file, but only documents, pictures, audio and video (e.g. `.txt`, `.pdf`, `.docx`, `.png`, `.mp3`). Anything else, including programs and scripts, is refused. |
| `cancel`, `stop`, `never mind` | Returns to Idle |
| `Ctrl+Alt+Space` (anywhere) | Shows AURION with the command box focused; press again to hide. Change it in Settings. |
| `Esc` | Cancels a running command; hides the window when idle |

### Adding your own apps and sites

Open **Settings** in the panel. Under *Apps* click **Add app**, give it a name and the full path to its `.exe` (for example `C:\Tools\app.exe`), then **Save**. After that `open <name>` works immediately. Sites work the same way with a full `https://` address. Only paths and addresses you enter here, plus the built-in defaults, can ever be opened. Settings are stored in `%APPDATA%\dev.aurion.desktop\settings.json`.

Anything it doesn't understand, or that fails the safety checks, is reported as a clear error. Every command is recorded in `%APPDATA%\dev.aurion.desktop\audit.jsonl`.

## Setup (Windows 11)

1. **C++ build tools:** install Visual Studio (or Build Tools) with the *Desktop development with C++* workload (MSVC + one Windows 11 SDK).
2. **Rust:** `winget install --id Rustlang.Rustup -e`, then open a new terminal.
3. **Node + pnpm:** install Node LTS, then `npm.cmd install -g pnpm`.
   If PowerShell blocks `npm`/`pnpm` ("running scripts is disabled"), use the `.cmd` forms (`npm.cmd`, `pnpm.cmd`) instead of changing your execution policy.
4. Check: `rustc --version; cargo --version; pnpm.cmd --version`

## Run

```powershell
pnpm.cmd -C ui install
pnpm.cmd -C ui tauri dev
```

The window hides to the system tray when closed; use the tray menu's **Quit** to exit.

## Test

```powershell
cargo test --workspace
pnpm.cmd -C ui test
pnpm.cmd -C ui lint
```

`cargo run -p aurion-core --example smoke` is a manual acceptance check that really opens a browser tab, Notepad and Explorer using the real Windows adapter.

CI runs `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `pnpm lint` and `pnpm test` on every pull request.

## Build an installer

From `D:\destop_buddy`, run:

```powershell
pnpm.cmd -C ui tauri build
```

The installer appears in `src-tauri/target/release/bundle/nsis/`.

- The first build downloads NSIS, so you need internet, and it takes a while.
- Whisper and the speech model are **not** bundled. After installing, run `tools\fetch-whisper.ps1` (see `tools/README.md`) to get them.
- The installer is unsigned, so Windows SmartScreen shows "Windows protected your PC". Click **More info**, then **Run anyway**. This is expected for a test build.

### Smoke test checklist (a person runs this)

- [ ] Install the `.exe` from the folder above.
- [ ] Launch AURION from the Start menu.
- [ ] The window and the tray icon both show.
- [ ] `Ctrl+Alt+A` summons the window.
- [ ] `open notepad` works.
- [ ] Changing a setting and saving it in Settings works.
- [ ] Tick "Start AURION when I sign in to Windows", sign out and back in, and check that AURION starts in the tray without a window.
- [ ] After running the setup script, push-to-talk with `Ctrl+Alt+V` works.
- [ ] Uninstalling removes the app and its Startup entry.

### Results of the first test build

Not yet run: a person must run the build and smoke test and record the installer name, size and any problems here.

## Project layout

```
crates/contracts   shared types (Rust is the source of truth; TypeScript is generated)
crates/router      text -> Intent (deterministic)
crates/safety      Intent -> Action validation, allowlists, audit log
crates/settings    load, validate and save user settings; merge into the allowlist
crates/actions     executes Actions through an OS adapter
crates/core        state machine and the command pipeline
src-tauri          Tauri shell: window, tray, commands
ui                 React panel
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). License: [MIT](LICENSE).
