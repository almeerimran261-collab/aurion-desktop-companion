# AURION Architecture

See the full design: [specs/2026-12-02-aurion-design.md](superpowers/specs/2026-12-02-aurion-design.md).

## Shared types (`crates/contracts`)

Rust is the source of truth. `cargo test -p contracts` regenerates the TypeScript in `ui/src/generated/`; CI fails if the generated files are out of date, so the Rust and TypeScript sides cannot drift.

| Type | Meaning |
|---|---|
| `AssistantState` | `Idle`, `Listening`, `Processing`, `Speaking`, `Error`: what the assistant is doing now |
| `Intent` | A parsed, still-untrusted request from the router (`OpenApp`, `OpenFolder`, `OpenFile`, `OpenSite`, `Cancel`, `Unknown`) |
| `Action` | A validated operation safe to execute (`LaunchApp`, `OpenPath`, `OpenUrl`); only the safety layer creates one |
| `ActionResult` | The honest outcome: `Ok { message }` or `Failed { reason }` |
| `AssistantEvent` | Events sent to the UI: `StateChanged`, `CommandReceived`, `Finished` |
| `UserSettings`, `AppEntry`, `SiteEntry`, `SettingsSnapshot` | User configuration (summon and push-to-talk shortcuts, spoken replies, start with Windows, extra apps and sites) and the settings in force plus any startup warning |

## Crates

| Crate | Job |
|---|---|
| `contracts` | Shared types (above) |
| `router` | Text to `Intent`, deterministic |
| `safety` | `Intent` to `Action` validation, allowlists, audit log |
| `settings` | Load, validate and save user settings |
| `actions` | Runs an `Action` through an OS adapter |
| `core` | State machine and the command pipeline (typed and voice) |
| `voice` | Speech in and out: `Recorder` (microphone to samples), `SttEngine` (the `whisper-cli` sidecar), `TtsEngine` (text to speech), `CancelToken`. Each is a trait with a fake for tests. |

## Flow

`text → router::parse → Intent → safety::validate → Action → actions::execute → ActionResult`, with every step reported through `AssistantEvent`s and recorded in the audit log.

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
     2 s for the recognizer to be killed and the WAV removed; at start-up, any aurion-voice-*.wav
     in the temp folder older than 2 minutes is deleted (sweep_stale_recordings), the net for a
     crash or forced quit
  -> transcript cleaned (edge punctuation trimmed; silence-like junk such as "thank you" is
     treated as heard nothing)
  -> transcript
  -> state Processing: router::parse -> safety::validate -> actions::execute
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

State machine additions in Milestone 3: `Idle -> Listening` (key pressed), `Listening -> Processing` (transcript ready), `Listening -> Error` (no microphone, nothing heard, voice not set up), `Processing -> Speaking` (reply ready, voice commands only), `Speaking -> Idle or Error`; `Cancel` works from every state. Pressing the key while Processing is refused as busy; pressing it while Speaking stops the speech and starts listening.
