# Milo Architecture

See the full design: [specs/2026-12-02-milo-design.md](superpowers/specs/2026-12-02-milo-design.md), for the cloud model [specs/2026-12-07-m4-cloud-llm-design.md](superpowers/specs/2026-12-07-m4-cloud-llm-design.md), and [specs/2026-12-08-easier-commands-design.md](superpowers/specs/2026-12-08-easier-commands-design.md), which replaces the cloud design's rule that every suggestion waits for a Yes.

## Windows (the island and Settings)

Milo has two windows. Both load the same UI bundle; `ui/src/main.tsx` picks the screen from the window's label (`windowKind`).

| Window | Label | What it is | Capability file |
|---|---|---|---|
| The island | `main` | Borderless, transparent, always on top, no taskbar button, not resizable by the user, hidden at start (`tauri.conf.json`). Questions, the microphone indicator, results and answers. | `capabilities/default.json` |
| Settings | `settings` | A normal, resizable, titled window, created on demand by `open_settings_window` (the ⚙ on the island, or the tray menu's "Settings"). Only one exists; a second request shows and focuses it. | `capabilities/settings.json` |

- **The `main` label is kept** for the island, so everything that already hides, shows or checks `main` keeps working.
- **Scoping.** Hiding, minimizing, closing and "seen" apply to the island only (`window::is_island_label`). The Settings window never counts as seen for the microphone or for a question, and closing it never stops the microphone or drops a question. Only the island subscribes to assistant events, so a question can only ever appear there. Quit closes everything; hiding from the tray or `Esc` affects the island only.
- **Capability split.** `src-tauri/build.rs` lists every command in a Tauri app manifest (`AppManifest::commands`), so each command needs an `allow-<command>` permission. The island is granted `core:default` and `allow-submit-command`, `allow-cancel`, `allow-answer-confirmation`, `allow-clear-chat`, `allow-get-settings`, `allow-hide-window`, `allow-resize-island` and `allow-open-settings`. The Settings window is granted `core:default` and `allow-get-settings`, `allow-save-settings`, `allow-has-api-key`, `allow-set-api-key`, `allow-delete-api-key` and `allow-clear-chat`. So the island cannot save settings or touch the API key, and the Settings window cannot run commands or answer questions. Two tests in `src-tauri/src/lib.rs` hold this: the command list in `build.rs` must equal the `generate_handler!` list (a command missing from the manifest would be callable by every window), and each capability file must grant exactly the permissions above.
- **Placement and size (`src-tauri/src/island.rs`).** Pure functions choose the monitor holding the pointer (or the nearest one), the top-centre position inside its work area, and clamp the height between a minimum and 60 percent of the work area. `island::show` places, unminimizes, shows and asks for focus (best effort; Windows may refuse). The UI reports its content height through the `resize_island` command, which clamps it and re-places the island on the screen it is already on; the pointer picks the screen only at summon time. It does nothing while the window is hidden or minimized.
- **Chat cleared.** `clear_chat` emits the app event `milo://chat-cleared` (`CHAT_CLEARED_EVENT` in `commands.rs`, mirrored in `ui/src/tauriApi.ts`) so that clearing the chat from Settings makes the island drop an answer it is showing.
- **UI structure.** `ui/src/island/mode.ts` decides what the island draws from the assistant state, the last result, the pending question and any start-up warning (`islandMode`, `isIdle`; priority: question, listening, working, speaking, failed, answer, done, typing). `ui/src/island/Island.tsx` draws it. `ui/src/island/useIslandLifecycle.ts` holds the timers (hide 4 seconds after a done result, never while a question, answer, failure or microphone indicator shows), the focus rules (an island that never had focus is not hidden by losing it), the `Esc` key, size reporting and the chat-cleared listener. Every hide goes through the `hide_window` command and so through `window::hide_main`. `ui/src/SettingsApp.tsx` is the Settings screen, unchanged in content.
- **Start-up.** A normal launch shows the island once; a launch with `--hidden` (autostart) stays hidden. A settings-file or shortcut warning found at start is shown on the island at the next summon, once, and stays in Settings.

Not yet confirmed on a real screen: the transparency and frosted look, focus when summoned by shortcut or by voice, multi-monitor placement and the absence of click-blocking area. See the README's "Manual checks (island window)".

## Visualizer window

`Intent::ShowVisualizer` goes through the router, safety, execute and audit path like other commands; the cloud model can neither receive nor produce it. The app's OS adapter opens the `visualizer` window (`src-tauri/src/visualizer.rs`), which may only listen for events and ask which view to show. The steps are computed in `ui/src/visualizer/` by pure functions.

## Shared types (`crates/contracts`)

Rust is the source of truth. `cargo test -p contracts` regenerates the TypeScript in `ui/src/generated/`; CI fails if the generated files are out of date, so the Rust and TypeScript sides cannot drift.

| Type | Meaning |
|---|---|
| `AssistantState` | `Idle`, `Listening`, `Processing`, `Speaking`, `Confirming`, `Error`: what the assistant is doing now |
| `Intent` | A parsed, still-untrusted request from the router (`OpenApp`, `OpenFolder`, `OpenFile`, `OpenSite`, `OpenThisPc`, `Cancel`, `Unknown`); a drive is an `OpenFolder` of its root |
| `Action` | A validated operation (`LaunchApp`, `LaunchInstalled`, `OpenPath`, `OpenUrl`, `OpenThisPc`); only the safety layer creates one |
| `InstalledApp` | One entry of Windows' installed-app list: name, id, the program it starts if known, and whether it passes arguments. Rust only; the UI never receives the list |
| `ActionResult` | The honest outcome: `Ok { message }`, `Failed { reason }`, `Answer { text }` (words from the cloud model; nothing was opened) or `NeedsConfirmation` (nothing has run yet) |
| `AssistantEvent` | Events sent to the UI: `StateChanged`, `CommandReceived`, `Finished`, `ConfirmRequested` |
| `Confirmation` | The open question: an `id`, the `question` and the `detail` (exactly what would run) |
| `UserSettings`, `AppEntry`, `SiteEntry`, `SettingsSnapshot` | User configuration (summon and push-to-talk shortcuts, spoken replies, start with Windows, cloud use, extra apps and sites) and the settings in force plus any startup warning |

## Crates

| Crate | Job |
|---|---|
| `contracts` | Shared types (above) |
| `router` | Text to `Intent`, deterministic |
| `safety` | `Intent` to `Action` validation, allowlists, installed-app matching, `needs_confirmation`, audit log |
| `settings` | Load, validate and save user settings |
| `actions` | Runs an `Action` through an OS adapter; `installed_apps` reads the installed-app list |
| `core` | State machine and the command pipeline (typed and voice), including the cloud fallback and confirmation |
| `llm` | The cloud model: the `LlmProvider` trait, the request and strict reply parsing, the `Groq` adapter and the API key store (`SecretStore`, Windows Credential Manager), with fakes for tests. It does not depend on `actions`, so it cannot run anything. |
| `voice` | Speech in and out: `Recorder` (microphone to samples), `SttEngine` (the `whisper-cli` sidecar), `TtsEngine` (text to speech: the Windows voice, or the offline Kokoro voice through sherpa-onnx), `CancelToken`. Each is a trait with a fake for tests. |

### Natural voice

`TtsEngine` has two implementations in the `voice` crate: the Windows voice (`SystemTts`) and Kokoro (`KokoroTts`: offline, sherpa-onnx, int8 model; pronunciation from the two shipped lexicons, with words missing from them replaced by a base form or a respelling, else skipped; espeak-ng is deliberately not used). The assistant is handed a `Speaker` (`src-tauri/src/natural_voice.rs`) that starts with the Windows voice and swaps to Kokoro once it is loaded.

- Start-up: the Windows voice speaks at once. A background thread (`milo-natural-voice`) checks `%APPDATA%\dev.milo.desktop\voice\kokoro\` and loads Kokoro off the main thread (load time not measured on the target machine; one developer measurement was about 1.9 seconds). If files are missing or loading fails, or even panics, the Windows voice stays and the reason is kept as the status. Start-up never waits for or fails because of the voice. Because the native engine could end the whole process on a damaged install (no panic handler can catch that), `voice\kokoro-loading.marker` is written just before the native load and deleted when it returns or when Milo quits; if it is still there at start, the last load never finished, so the natural voice is skipped and the status says to re-run `tools\fetch-voice.ps1` (which deletes the marker) or delete the file.
- Settings: `get_voice_status` returns the engine in use (`natural` or `system`) and a detail sentence, which the Voice section shows. `preview_voice` stops current speech and speaks a fixed line with the saved voice. Both commands are granted to the Settings window only, not the island. Saving a new voice applies at once, also if it is saved while loading.
- Speaking: `speak` blocks until done or stopped, and a `stop` issued after `speak` was entered always wins. Kokoro generates a sentence at a time and checks for stop between sentences, so stop takes effect at the end of the current sentence (about 1 to 2 seconds). A new reply interrupts the one still being spoken.
- The voice is a closed enum (Heart, Adam, Emma) held in the settings. `tools/fetch-voice.ps1` installs the files (see `tools/README.md`).

## Flow

`text → router::parse → Intent → safety::validate → Action → actions::execute → ActionResult`, with every step reported through `AssistantEvent`s and recorded in the audit log.

A validated action runs at once. The one exception: when `safety::needs_confirmation` is true, the pipeline goes to `Confirming` and asks first, whether the request was typed, spoken or suggested by the model. Only `LaunchInstalled` can need it, and only when `safety::confirm` recognises the entry:

- by name (English words): command windows and anything called "shell" or "bash", WSL, the Linux distributions Ubuntu, Debian, Kali, Fedora, openSUSE, Oracle Linux and Arch Linux, Python, Node, a fixed list of system tools, and install, setup and uninstall words;
- by the file name of its target, or of an id that is a path: a fixed list of shells, interpreters and system programs, `explorer.exe` with arguments, names containing "unins", "install" or "setup", and the extensions `.msc`, `.cpl`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.reg`, `.hta`, `.js`, `.jse`, `.wsf`, `.wsh`, `.py`, `.pyw`, `.jar`.

It is a block list and cannot be complete: some tools may open without asking on any Windows, more so in other languages. Apps from Settings and the built-ins never ask.

For typed and spoken commands, ownership (the generation counter) is checked right before `actions::execute`, with no lock held during the launch: a command cancelled before then runs nothing and is audited as `dropped`. Only a cancel after that check, once the launch is starting, cannot stop it. Likewise a sentence for the model is not sent if its command was cancelled before the request is built (for example while the installed-app list was read).

## Installed apps

- `actions::installed_apps` reads the Start menu's "All apps" folder through the Windows shell, setting up COM on the calling thread; web links and documents are left out. `LaunchInstalled` opens `shell:AppsFolder\<id>` with no parameters.
- `core` is given it with `Assistant::with_app_lister` and keeps the list in memory beside the Settings config. `src-tauri` calls `refresh_apps` on its own thread at start-up (never the UI thread); a typed or spoken app name found nowhere reads it once more before anything else, the cloud included. No lock is held while it is read; a failed reading keeps the older list.
- `safety::validate` tries Settings and built-in apps, then sites, then installed apps: the exact name ignoring case, else the only name containing every word asked for. Several names give `SafetyError::AmbiguousApp` (at most five are shown) and nothing runs. The request is only ever compared with names; the action is built from the list entry.
- Installed-app names are never sent to the model. The audit log records what was opened and, for an ambiguous name, only the number of matches.
- For typed and spoken text, the router sends a name with a dot and no spaces (such as `paint.net`) to the site check, so it is not matched to an app. A cloud `open_app` suggestion skips the router and can still match such a name.
- The network-path refusal looks at the path as written and again at the resolved path (`fs::canonicalize`, after removing a `\\?\` prefix before a drive letter): anything that still starts with `\\`, such as `\\?\UNC\server\share`, is refused. So a drive letter mapped to a share, or a link to one, is refused too. Tested on the pure path check only, not with a real share.

## Cloud fallback

Used only when cloud use is on (`UserSettings::cloud_enabled`, off by default). With it off the flow above is unchanged. With it on but no usable key, a sentence that would be sent is not: the command fails with the local message followed by why.

```
text -> router::parse -> Intent
  -> core::fallback::needs_model: Unknown (unless empty, meant as cancel, or a lone
     yes/no/ok/okay), an app name found nowhere (not an ambiguous one), an unknown site name or a site target with spaces
     that fails validation, or a folder/file argument with no \ / : . Anything else, other
     refusals included, stays local.
  -> LlmProvider::key_status (the key is read only here): Missing or Unreadable -> Failed
     ("<local message> Cloud use is on, but no Groq API key is saved. Add it in Settings." or
     "<local message> I couldn't read your API key. Save it again in Settings."), nothing sent
  -> cloud use checked again right before sending: turned off meanwhile -> dropped, nothing sent
  -> state Processing; LlmProvider::ask with the sentence (max 1000 chars), up to 6 earlier
     exchanges, and the Settings and built-in app and site names. No lock is held during the call.
  -> reply dropped if the command was cancelled, or cloud use was turned off meanwhile
  -> error: Failed (preceded by the local refusal, if there was one)
  -> answer: ActionResult::Answer (spoken for voice commands)
  -> open_app / open_site / open_folder / open_file:
       core::fallback::suggested_intent  refuses hidden and control characters; core::known_folders
                                         expands Desktop, Documents, Downloads, Pictures, Music, Videos
       -> safety::validate               refused: shown, nothing runs
       -> window not seen: dropped
       -> needs_confirmation false: check again that the command still owns the state and
          cloud use is still on, then actions::execute at once; the result ends
          "(suggested by Groq)"
       -> needs_confirmation true: state Confirming, ConfirmRequested { id, question, detail }
          -> Yes (answer_confirmation id): validate again; run only if the Action equals the
             one shown
```

- **The model's reply is untrusted.** It must be exactly `{kind, value}` (strict structured output, parsed again locally). The most it can become is an `Intent`; `safety` stays the only maker of `Action`s, and there is no "run a command" action.
- **The Groq adapter** makes one HTTPS request to a fixed address from Rust (so the UI's content security policy is unchanged): model `openai/gpt-oss-120b`, 20 s timeout, no redirects, no retries, no streaming or tools, replies over 64 KiB refused. It uses the system proxy and both the bundled and Windows root certificates. Errors carry at most a status code.
- **Key:** the UI can save, delete and ask whether one is saved (`set_api_key`, `delete_api_key`, `has_api_key`); no command returns it. `LlmProvider::key_status` reports `Ready`, `Missing` or `Unreadable` (the store cannot be read, or what it holds is not a usable key); only `Ready` lets anything be sent, and the failure says which of the other two it was.
- **Switch:** `save_settings` turns cloud use off first, so turning it off takes effect even when the rest of the save fails (the error is still returned); turning it on happens only after a successful save.
- **History** lives in memory in `core`, cleared by `clear_chat`, by turning cloud use off and by quitting. An exchange asked before a clear is not stored after it. A failed request is not stored. The reply is kept as `{kind, value}` written again as JSON with `value` cut to 1,000 characters, so the history stays small. If Groq still answers HTTP 413, the error is "That was too much for Groq. Press Clear chat and try again."
- **Cancel** does not abort the HTTP request; it disowns it (generation counter) and the late reply is ignored.

## Confirming

`Confirming` holds exactly one pending question, with an id that only increases.

| From | Event | To |
|---|---|---|
| `Processing` | a validated action (typed, spoken or suggested) needs a Yes | `Confirming` |
| `Confirming` | Yes (in time) | `Processing`, then `Idle` or `Error` |
| `Confirming` | No | `Idle` |
| `Confirming` | cancel, hide or minimize, 60 s timeout | `Idle` |
| `Confirming` | cloud use turned off, if the question is about a suggestion | `Idle` |
| `Confirming` | a new typed command | `Idle`, then the new command runs |
| `Confirming` | a typed lone "yes", "no", "ok" or "okay" | `Idle`, then `Processing` and `Error` with "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons."; nothing is sent or run |
| `Confirming` | push-to-talk | `Idle`, then `Listening` |

An answer for any other id does nothing ("That question is no longer open."), so a late or repeated click cannot run anything twice. The 60 seconds are enforced by a timer thread in `src-tauri` (`expire`) and checked again on Yes. Speech cannot answer: a transcript arriving while `Confirming` is refused and the question stays. For a spoken command the question is read aloud without leaving `Confirming`. `window::hide_main` and `window::minimized` call `drop_pending`.

## Audit log

One JSON line per entry in `audit.jsonl`: `timestamp`, `input` (the sentence, max 1000 chars), `intent`, `outcome`, `source` and `decision`.

- `source` is `rules` or `cloud`. `cloud` means the sentence was handed to the model.
- `decision` is `auto` (run without a question; `outcome` says whether it worked), `confirmed`, `declined`, `dropped` or `refused`; `cloud` entries can also be `answered` or `failed`. It is `null` for other `rules` entries (cancel, not understood, refused by the safety check, busy). `confirmed` means Yes was given and the action was attempted.
- Answer text is never logged (the outcome is "Answered."). For a suggestion, `intent` is the suggested one, including its path or address.
- `outcome` says what was opened, installed apps by name. For an ambiguous name it is only "Several apps matched (n); nothing opened."
- The entry is written when the reply or error arrives, the action has run or the question is settled, so quitting before then can leave no entry.

## Voice flow

Voice text is untrusted input, exactly like typed text: it goes through the same router and safety layer.

```
push-to-talk key pressed
  -> window shown, state Listening, mic indicator on
  -> Recorder records (stops on key release, on cancel, when the window is hidden,
     closed or minimized, or at the 30 s cap; a watchdog releases the key by itself after 31 s)
key released
  -> samples written to a temp WAV (the only copy of the audio)
  -> SttEngine runs whisper-cli (fixed arguments, fixed model path, offline)
  -> temp WAV deleted (also on error and cancel); at quit, VoiceRuntime::shutdown waits up to
     2 s for the recognizer to be killed and the WAV removed; at start-up, any milo-voice-*.wav
     in the temp folder older than 2 minutes is deleted (sweep_stale_recordings), the net for a
     crash or forced quit
  -> transcript cleaned (edge punctuation trimmed; silence-like junk such as "thank you" is
     treated as heard nothing)
  -> transcript
  -> state Processing: router::parse -> safety::validate -> actions::execute at once, or
     Confirming if needs_confirmation
  -> audit log (the transcript text only; a listen that failed before any text, such as
     no microphone or nothing heard, is logged with empty text)
  -> reply; if spoken replies are on: state Speaking -> TtsEngine speaks
  -> Idle (or Error)

cancel (Esc or the Cancel button; VoiceRuntime::on_cancel)
  -> stops Recorder, SttEngine and TtsEngine, deletes any temp WAV, state Idle

window hidden or minimized while recording (close button, minimize, tray click, summon key)
  -> every hide goes through window::hide_main, which calls VoiceRuntime::on_window_hidden
     first (minimize calls it from the window event handler); it does the same cancel, and
     if nothing is recording it does nothing, so recognition and speech carry on
  -> on_press also re-checks that the window is visible right after the microphone opens,
     so a hide that slipped in before the recording started cannot leave it on
  (Tauri call sites are checked by inspection and the acceptance run, not unit tests.)
```

The typed or spoken word "cancel" is an `Intent::Cancel` and only moves the state machine to Idle. It does not stop a recording or recognition in progress (a spoken "cancel" can only arrive after recording ended).

The mic indicator follows the `Listening` state, which lasts from key press until the result is ready, so it is also shown during recognition.

State machine additions in Milestone 3 (for `Confirming`, added in Milestone 4, see above): `Idle -> Listening` (key pressed), `Listening -> Processing` (transcript ready), `Listening -> Error` (no microphone, nothing heard, voice not set up), `Processing -> Speaking` (reply ready, voice commands only), `Speaking -> Idle or Error`; `Cancel` works from every state. Pressing the key while Processing is refused as busy; pressing it while Speaking stops the speech and starts listening.
