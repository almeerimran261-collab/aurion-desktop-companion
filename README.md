# AURION — Personal AI Desktop Companion

A Windows desktop assistant built with **Tauri 2 + Rust** and a **React/TypeScript** UI.
Type a command such as `open github`, `open notepad` or `open folder D:\work`, and AURION opens it, showing its state (Idle, Listening, Processing, Speaking, Error) and always reporting exactly what happened.

**Status:** Milestone 3 (voice). Typed or spoken commands; LLM chat and the VS Code explainer come in later milestones. See the [design](docs/superpowers/specs/2026-12-02-aurion-design.md) and [architecture](docs/architecture.md).

## What works today

| You type | AURION does |
|---|---|
| `open notepad`, `launch calculator` | Starts an app from the allowlist |
| `open github`, `go to youtube`, `open example.org` | Opens the site in your browser (http/https only) |
| `open folder D:\work`, `open the D:\work folder` | Opens the folder in Explorer |
| `open file D:\notes.txt` | Opens the file, but only documents, pictures, audio and video (e.g. `.txt`, `.pdf`, `.docx`, `.png`, `.mp3`). Anything else, including programs and scripts, is refused. |
| `cancel`, `stop`, `never mind` | Returns the display to Idle (to stop a recording or recognition, use `Esc` or the Cancel button) |
| `Ctrl+Alt+A` (anywhere) | Shows AURION with the command box focused; press again to hide. Change it in Settings. |
| Hold `Ctrl+Alt+V`, speak, release | Voice command (see below). Change the key in Settings. |
| `Esc` | Cancels a recording, recognition, running command or spoken reply; hides the window when idle |

## Voice

1. One-time setup: run `tools\fetch-whisper.ps1` (see [tools/README.md](tools/README.md)). It downloads about 160 MB once and checks it. After that, voice works offline.
2. Hold the push-to-talk key (default `Ctrl+Alt+V`), say a command such as "open notepad", and release. The window shows while you speak.
3. A banner reads "Microphone is on. Release the key to send." It appears when you press the key and stays until the result is ready, so it is also visible while AURION works out what you said, after the microphone has already stopped. Recording stops when you release the key, or after 30 seconds.
4. AURION runs your words through the same router and safety checks as typed text, then speaks the result. Only voice commands are answered aloud; typed commands stay silent. Turn spoken replies off in **Settings**.
5. `Esc` or the **Cancel** button stops recording, recognition and speech. Typing or saying the word "cancel" only resets the display to Idle; it does not stop a recording or recognition that is already in progress.
6. Hiding the window while recording (the close button, minimizing it, clicking the tray icon, or pressing the summon key when it hides the window) stops the microphone and throws the audio away.

**Settings** also has a "Start AURION when I sign in to Windows" option; AURION then starts hidden in the tray.

### Privacy

- The microphone is on only while you hold the push-to-talk key and the window is shown, for at most 30 seconds (a safety timer stops it at 31 seconds even if a key release is lost). Cancelling (Esc), closing or minimizing the window, or clicking the tray icon turns it off at once, and so does the summon key when it hides the window. It is never on in the background.
- Audio is never kept. The recording goes to a temporary file that is deleted when recognition finishes, fails or is cancelled. Any leftover from a crash or forced quit is deleted the next time AURION starts, once it is more than 2 minutes old.
- Speech recognition can occasionally mishear or invent short phrases on noise. Anything it hears still goes through the same safety checks and is recorded in the audit log.
- The audit log records only the recognised text, never audio.
- Nothing leaves your computer: no audio and no text is sent anywhere. Recognition is done by whisper.cpp, a separate offline program.

### Voice troubleshooting

- **"I can't find a microphone.":** plug in or enable a microphone and try again.
- **"Windows isn't letting me use the microphone.":** open Windows Settings > Privacy & security > Microphone, turn on microphone access and allow desktop apps to use it.
- **"The microphone stopped working (...).":** the reason is in the brackets, for example the device was disconnected or is busy. Plug it back in or close other apps that use it, then try again. Brief audio buffer glitches are ignored and do not cause this message.
- **"Speech recognition isn't set up yet. Run tools\fetch-whisper.ps1 to download it.":** run the script (see [tools/README.md](tools/README.md)).
- **Push-to-talk key already in use by another program:** AURION says so on save or at start-up. The summon key still works. Choose another push-to-talk key in Settings.
- **"I didn't hear anything.":** nothing was recorded or understood. Hold the key a little longer, speak closer to the microphone, and check the right microphone is the Windows default. Very short or empty results, and common phrases the recognizer invents on silence such as "thank you", are treated the same way.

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

The installer appears in `target/release/bundle/nsis/`.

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

## Acceptance checklist (a person runs this)

Record each result next to the box. Not yet run.

- [ ] Run the setup script (`tools\fetch-whisper.ps1`).
- [ ] Hold the push-to-talk key and say "open notepad": Notepad opens and you hear the reply.
- [ ] Say "open github": the site opens.
- [ ] Stay silent: the message is "I didn't hear anything".
- [ ] Say "open banana": you hear a spoken refusal.
- [ ] Press cancel while it speaks: the speech stops.
- [ ] The microphone indicator appears on press and disappears on release.
- [ ] Deny microphone access in Windows privacy settings: AURION shows a clear error.
- [ ] Hold push-to-talk, then each time try: press Esc; close the window; minimize it; click the tray icon; press the summon key. Every time the microphone indicator must disappear and recording must stop.
- [ ] Note how long recognition takes; if it feels slow, try the `small.en` model.

## Project layout

```
crates/contracts   shared types (Rust is the source of truth; TypeScript is generated)
crates/router      text -> Intent (deterministic)
crates/safety      Intent -> Action validation, allowlists, audit log
crates/settings    load, validate and save user settings; merge into the allowlist
crates/actions     executes Actions through an OS adapter
crates/voice       recording, offline speech recognition (whisper.cpp) and text to speech
crates/core        state machine and the command pipeline
tools              fetch-whisper.ps1, the one-time voice setup script
src-tauri          Tauri shell: window, tray, commands
ui                 React panel
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). License: [MIT](LICENSE).
