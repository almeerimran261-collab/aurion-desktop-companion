# AURION Architecture

See the full design: [specs/2026-12-02-aurion-design.md](superpowers/specs/2026-12-02-aurion-design.md), and for the cloud model [specs/2026-12-07-m4-cloud-llm-design.md](superpowers/specs/2026-12-07-m4-cloud-llm-design.md).

## Shared types (`crates/contracts`)

Rust is the source of truth. `cargo test -p contracts` regenerates the TypeScript in `ui/src/generated/`; CI fails if the generated files are out of date, so the Rust and TypeScript sides cannot drift.

| Type | Meaning |
|---|---|
| `AssistantState` | `Idle`, `Listening`, `Processing`, `Speaking`, `Confirming`, `Error`: what the assistant is doing now |
| `Intent` | A parsed, still-untrusted request from the router (`OpenApp`, `OpenFolder`, `OpenFile`, `OpenSite`, `Cancel`, `Unknown`) |
| `Action` | A validated operation safe to execute (`LaunchApp`, `OpenPath`, `OpenUrl`); only the safety layer creates one |
| `ActionResult` | The honest outcome: `Ok { message }`, `Failed { reason }`, `Answer { text }` (words from the cloud model; nothing was opened) or `NeedsConfirmation` (nothing has run yet) |
| `AssistantEvent` | Events sent to the UI: `StateChanged`, `CommandReceived`, `Finished`, `ConfirmRequested` |
| `Confirmation` | The open question: an `id`, the `question` and the `detail` (exactly what would run) |
| `UserSettings`, `AppEntry`, `SiteEntry`, `SettingsSnapshot` | User configuration (summon and push-to-talk shortcuts, spoken replies, start with Windows, cloud use, extra apps and sites) and the settings in force plus any startup warning |

## Crates

| Crate | Job |
|---|---|
| `contracts` | Shared types (above) |
| `router` | Text to `Intent`, deterministic |
| `safety` | `Intent` to `Action` validation, allowlists, audit log |
| `settings` | Load, validate and save user settings |
| `actions` | Runs an `Action` through an OS adapter |
| `core` | State machine and the command pipeline (typed and voice), including the cloud fallback and confirmation |
| `llm` | The cloud model: the `LlmProvider` trait, the request and strict reply parsing, the `Groq` adapter and the API key store (`SecretStore`, Windows Credential Manager), with fakes for tests. It does not depend on `actions`, so it cannot run anything. |
| `voice` | Speech in and out: `Recorder` (microphone to samples), `SttEngine` (the `whisper-cli` sidecar), `TtsEngine` (text to speech), `CancelToken`. Each is a trait with a fake for tests. |

## Flow

`text → router::parse → Intent → safety::validate → Action → actions::execute → ActionResult`, with every step reported through `AssistantEvent`s and recorded in the audit log.

## Cloud fallback

Used only when cloud use is on (`UserSettings::cloud_enabled`, off by default). With it off the flow above is unchanged. With it on but no usable key, a sentence that would be sent is not: the command fails with the local message followed by why.

```
text -> router::parse -> Intent
  -> core::fallback::needs_model: Unknown (unless empty, meant as cancel, or a lone
     yes/no/ok/okay), an unknown app name, an unknown site name or a site target with spaces
     that fails validation, or a folder/file argument with no \ / : . Anything else, other
     refusals included, stays local.
  -> LlmProvider::key_status (the key is read only here): Missing or Unreadable -> Failed
     ("<local message> Cloud use is on, but no Groq API key is saved. Add it in Settings." or
     "<local message> I couldn't read your API key. Save it again in Settings."), nothing sent
  -> cloud use checked again right before sending: turned off meanwhile -> dropped, nothing sent
  -> state Processing; LlmProvider::ask with the sentence (max 1000 chars), up to 6 earlier
     exchanges, and the app and site names. No lock is held during the call.
  -> reply dropped if the command was cancelled, or cloud use was turned off meanwhile
  -> error: Failed (preceded by the local refusal, if there was one)
  -> answer: ActionResult::Answer (spoken for voice commands)
  -> open_app / open_site / open_folder / open_file:
       core::fallback::suggested_intent  refuses hidden and control characters; core::known_folders
                                         expands Desktop, Documents, Downloads, Pictures, Music, Videos
       -> safety::validate               refused: shown, nothing asked
       -> window not seen: dropped
       -> state Confirming, ConfirmRequested { id, question, detail }
  -> Yes (answer_confirmation id): validate again; run only if the Action equals the one shown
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
| `Processing` | a suggestion passed the safety check | `Confirming` |
| `Confirming` | Yes (in time) | `Processing`, then `Idle` or `Error` |
| `Confirming` | No | `Idle` |
| `Confirming` | cancel, hide or minimize, 60 s timeout, cloud use turned off | `Idle` |
| `Confirming` | a new typed command | `Idle`, then the new command runs |
| `Confirming` | a typed lone "yes", "no", "ok" or "okay" | `Idle`, then `Processing` and `Error` with "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons."; nothing is sent or run |
| `Confirming` | push-to-talk | `Idle`, then `Listening` |

An answer for any other id does nothing ("That question is no longer open."), so a late or repeated click cannot run anything twice. The 60 seconds are enforced by a timer thread in `src-tauri` (`expire`) and checked again on Yes. Speech cannot answer: a transcript arriving while `Confirming` is refused and the question stays. For a spoken command the question is read aloud without leaving `Confirming`. `window::hide_main` and `window::minimized` call `drop_pending`.

## Audit log

One JSON line per entry in `audit.jsonl`: `timestamp`, `input` (the sentence, max 1000 chars), `intent`, `outcome`, `source` and `decision`.

- `source` is `rules` or `cloud`. `cloud` means the sentence was handed to the model.
- `decision` is `null` for `rules`; for `cloud` it is `answered`, `failed`, `refused`, `confirmed`, `declined` or `dropped`. `confirmed` means Yes was given and the action was attempted; `outcome` says whether it worked.
- Answer text is never logged (the outcome is "Answered."). For a suggestion, `intent` is the suggested one, including its path or address.
- The entry is written when the reply or error arrives, or when the question is settled, so quitting before then can leave no entry.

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

State machine additions in Milestone 3 (for `Confirming`, added in Milestone 4, see above): `Idle -> Listening` (key pressed), `Listening -> Processing` (transcript ready), `Listening -> Error` (no microphone, nothing heard, voice not set up), `Processing -> Speaking` (reply ready, voice commands only), `Speaking -> Idle or Error`; `Cancel` works from every state. Pressing the key while Processing is refused as busy; pressing it while Speaking stops the speech and starts listening.
