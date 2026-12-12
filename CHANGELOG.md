# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/); versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Changed
- Milo's window is now a small borderless, always-on-top "island" with a frosted-glass look. It appears only when summoned (`Ctrl+Alt+A`, push-to-talk or the tray icon), at the top centre of the screen that holds the mouse pointer. Its height follows what it shows (the UI reports its height and the window is set to it, at most 60 percent of the screen; not yet confirmed by hand). It shows the command box, the microphone indicator, results, failures, Yes/No questions with their full detail, and answers. `Esc` cancels or hides it. It hides itself about 4 seconds after a finished result and when you click away while it is idle, never while a question, answer, failure or the microphone indicator is showing. A normal launch shows it once; a launch at sign-in stays hidden. Behaviour, shortcuts and safety rules are otherwise unchanged. Not yet checked by hand: see the README's "Manual checks (island window)".
- Settings moved into its own normal window, opened from the gear on the island or from the new "Settings" item in the tray menu. Closing it does not quit Milo. Clearing the chat in Settings also clears an answer shown on the island.
- The island cannot save settings or touch the API key: the app's commands are now listed in a Tauri app manifest and each window's capability file grants only what it needs. Tests keep the list in step with the registered commands and check each window's permissions exactly.
- **Breaking:** easier commands. Anything that passes the safety check now opens at once, whether typed, spoken or suggested by the cloud model. Milo asks **Yes** or **No** only for installed apps it recognises, by name or program file, as: command windows and shells (including WSL and the Linux distributions Ubuntu, Debian, Kali, Fedora, openSUSE, Oracle Linux and Arch Linux), interpreters such as Python and Node, system tools, shortcuts to scripts (`.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.jse`, `.wsf`, `.wsh`, `.hta`, `.py`, `.pyw`, `.jar`, `.reg`, `.msc`, `.cpl`), installers and uninstallers. Apps added in Settings and the built-ins never ask. A misheard or wrongly guessed request therefore opens immediately, including a web address or allowed file the cloud model chose. The ask-first list is a block list and cannot be complete: some tools may open without asking on any Windows, more so in other languages, as the name rules are English. Esc or Cancel still stops a typed, spoken or suggested command before Milo starts opening it; only a launch already starting cannot be cancelled. A suggestion's result ends "(suggested by Groq)".
- You can open installed apps by name, without adding them in Settings. A name matching several is answered with up to five of them and nothing opens. Their names are not sent to the cloud model; the audit log records what was opened and, for an ambiguous name, only a count.
- Drive phrases (`open D drive`, `open the D drive`, `open drive D`, `open D:`, `open D:\`, `open the D: drive`) and `open this pc` / `open my computer` work without the cloud. A bare letter (`open D`) is still an app name. A spoken "open D:" keeps its colon.
- `open file explorer` and `open explorer` open the installed app File Explorer; `open file <path>` is unchanged.
- Typed or spoken names with a dot and no spaces, such as `paint.net`, are still treated as web addresses. A folder or file whose real location is a network share (a mapped network drive, or a link to a share) is refused like a `\\server\share` path.
- Audit entries for actions run without a question have the decision `auto`.
- Keyboard shortcuts are unchanged.
- The project is now called **Milo** (it was AURION). The data folder is now `%APPDATA%\dev.milo.desktop`. On first start Milo copies your settings, audit log and voice files from the old folder and moves your saved Groq key. See "Coming from AURION" in the README.

### Added
- A visualizer window for bubble, selection and insertion sort and a linked list, shown step by step. Open it with `open visualizer`, `show me bubble sort`, `show me linked list` and similar phrases, or from the tray menu. It runs no user code and does not use the cloud model. Not yet checked by hand.
- The natural voice says numbers, clock times, dates and percentages: Milo writes them out as words first, because the voice's word list has no digits.
- A natural speaking voice, offline: Kokoro (Heart, Adam or Emma) through sherpa-onnx. Settings has a Voice dropdown, a Preview button (it speaks the saved voice) and a status line saying which voice is in use and why. Milo uses the Windows voice until you run `tools\fetch-voice.ps1`; the natural voice loads in the background after start-up (load time not measured on the target machine; one developer measurement was about 1.9 seconds), and if its files are missing or fail to load the Windows voice stays. The script downloads one 132 MB archive, checks its size and SHA-256, and installs only six files (mostly the 114 MB model), all or nothing; the GPL `espeak-ng-data` folder is never installed or used. Words missing from the word list are replaced by their base form or a respelling, otherwise skipped. Licences are in `THIRD_PARTY_NOTICES.md`. Not yet checked by hand: speed (roughly real-time is expected, unmeasured), stop taking effect at sentence ends (about 1 to 2 seconds), and unusual names being respelled or skipped. See the README's "Manual checks (natural voice)".
- Milestone 4: an optional cloud language model (Groq), off by default. A sentence the built-in commands can't handle can be answered in words or turned into one suggested action.
- Suggestions pass the same safety check as typed commands (when they open at once and when Milo asks first is under "Changed" above). A question (state `Confirming`) is dropped on No, Esc, a new command, push-to-talk, hiding or minimizing the window, turning cloud use off (for a suggestion), or after 60 seconds.
- Suggestions can name Desktop, Documents, Downloads, Pictures, Music, Videos or something inside them.
- Settings: a "Use cloud model (Groq)" switch, saving and deleting the API key (kept in Windows Credential Manager), and "Clear chat". Settings says "Click Save to apply." while the switch is not saved, and "Cloud use is on but no key is saved, so nothing is sent." when that is the case. Turning cloud use off takes effect even if the rest of the save fails.
- With cloud use on but no usable key, nothing is sent and the message says why (no key saved, or the key could not be read). Built-in commands never read the key.
- A lone "yes", "no", "ok" or "okay" is never sent. Typed while a question is open, it drops the question, runs nothing and says "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons."
- The history keeps each reply as its kind and text, with the text cut to 1,000 characters. A request Groq finds too large gives "That was too much for Groq. Press Clear chat and try again."
- New `llm` crate: provider interface, Groq adapter, strict reply parsing and key storage, with fakes for tests.
- Audit entries now record `source` (`rules` or `cloud`) and `decision`. Answer text is not logged.
- README: cloud setup, what is sent, privacy notes and a manual check list.
- Milestone 3: voice. Hold the push-to-talk key (default `Ctrl+Alt+V`), speak, release, and Milo runs what you said through the same router and safety checks as typed text.
- New `voice` crate: microphone recording (30 second cap), offline speech recognition through a separate `whisper-cli` program, and text to speech, each behind a small interface so they can be replaced or faked in tests.
- `Listening` and `Speaking` states are now used: Listening while the key is held, Speaking while a reply is read aloud. Esc or the Cancel button stops recording, recognition and speech. (Typing or saying the word "cancel" only resets the display to Idle; it does not stop a recording or recognition already in progress.)
- A "Microphone is on. Release the key to send." indicator, shown from key press until the result is ready (recognition included). The window is shown whenever recording starts, and hiding, closing or minimizing the window (or using the tray icon or summon key to hide it) while recording stops the microphone.
- Spoken replies for voice commands (typed commands stay silent). Settings has a push-to-talk key field and a "Speak replies aloud" switch.
- Settings option "Start Milo when I sign in to Windows" (starts hidden in the tray).
- NSIS installer target (`pnpm.cmd -C ui tauri build`) and a smoke test checklist in the README.
- `tools\fetch-whisper.ps1`: user-run script that downloads whisper.cpp and the speech model (about 160 MB, once), verifies size and SHA-256, and installs them into the app data folder. See `tools/README.md`.
- Milestone 2: configurable global shortcut (default `Ctrl+Alt+Space`) that summons Milo and focuses the command box; press again to hide.
- Settings screen to add or remove your own apps (full path to an `.exe`) and sites, and to change the shortcut. Settings live in `%APPDATA%\dev.milo.desktop\settings.json`; a damaged file is kept as `settings.json.bad` and defaults are used with a warning.
- Changes apply immediately without a restart; a command already running keeps the settings it started with.
- Escape cancels a running command, or hides the window when idle.
- New `settings` crate (load, validate, save, merge into the allowlist).

### Changed
- Voice and typed text no longer always stay on your computer: with cloud use on, some of it is sent to Groq (audio never is). With cloud use off, which is the default, behaviour is unchanged.
- The default summon shortcut is now `Ctrl+Alt+A` (was `Ctrl+Alt+Space`, which clashes with another app). Only the default changed: if you saved settings in Milestone 2 you keep your saved `Ctrl+Alt+Space`; change it in Settings if it clashes with the Claude desktop app.
- Commands rejected because Milo is busy are now recorded in the audit log.
- `open` crate pinned to `>=5.4.5`; the UI test script no longer passes with zero tests.

- Milestone 1 walking skeleton: typed commands (`open <app>`, `open <site>`, `open folder`, `open file`, `cancel`) flow through router, safety validation and a Windows launcher.
- Assistant state machine (Idle, Listening, Processing, Speaking, Error) with cancel from any state.
- Safety checks: app and site allowlists, http/https only, an allowlist of document/media file types for "open file", UNC and relative path rejection.
- Append-only audit log of every command.
- Tauri shell with tray icon and a React command panel.
- Rust-to-TypeScript type generation with a CI drift check.
