# Milo — Personal AI Desktop Companion

A Windows desktop assistant built with **Tauri 2 + Rust** and a **React/TypeScript** UI.
Type a command such as `open github`, `open notepad` or `open folder D:\work`, and Milo opens it, showing its state (Idle, Listening, Processing, Speaking, Confirming, Error) and always reporting exactly what happened.

**Status:** Milestone 4 (cloud model, optional and off by default). Typed or spoken commands, with answers and suggestions from a [cloud model](#cloud-model-optional) if you turn it on; the VS Code explainer comes in a later milestone. See the [design](docs/superpowers/specs/2026-12-02-milo-design.md) and [architecture](docs/architecture.md).

## What works today

| You type | Milo does |
|---|---|
| `open notepad`, `launch calculator` | Starts an app from the allowlist |
| `open github`, `go to youtube`, `open example.org` | Opens the site in your browser (http/https only) |
| `open folder D:\work`, `open the D:\work folder` | Opens the folder in Explorer |
| `open file D:\notes.txt` | Opens the file, but only documents, pictures, audio and video (e.g. `.txt`, `.pdf`, `.docx`, `.png`, `.mp3`). Anything else, including programs and scripts, is refused. |
| `cancel`, `stop`, `never mind` | Returns the display to Idle (to stop a recording or recognition, use `Esc` or the Cancel button) |
| `Ctrl+Alt+A` (anywhere) | Shows Milo with the command box focused; press again to hide. Change it in Settings. |
| Hold `Ctrl+Alt+V`, speak, release | Voice command (see below). Change the key in Settings. |
| `Esc` | Cancels a recording, recognition, running command or spoken reply, or drops an open question; hides the window when idle |

## Voice

1. One-time setup: run `tools\fetch-whisper.ps1` (see [tools/README.md](tools/README.md)). It downloads about 160 MB once and checks it. After that, voice works offline.
2. Hold the push-to-talk key (default `Ctrl+Alt+V`), say a command such as "open notepad", and release. The window shows while you speak.
3. A banner reads "Microphone is on. Release the key to send." It appears when you press the key and stays until the result is ready, so it is also visible while Milo works out what you said, after the microphone has already stopped. Recording stops when you release the key, or after 30 seconds.
4. Milo runs your words through the same router and safety checks as typed text (and, if you turned it on, the [cloud model](#cloud-model-optional)), then speaks the result. Only voice commands are answered aloud; typed commands stay silent. Turn spoken replies off in **Settings**.
5. `Esc` or the **Cancel** button stops recording, recognition and speech. Typing or saying the word "cancel" only resets the display to Idle; it does not stop a recording or recognition that is already in progress.
6. Hiding the window while recording (the close button, minimizing it, clicking the tray icon, or pressing the summon key when it hides the window) stops the microphone and throws the audio away.

**Settings** also has a "Start Milo when I sign in to Windows" option; Milo then starts hidden in the tray.

### Privacy

- The microphone is on only while you hold the push-to-talk key and the window is shown, for at most 30 seconds (a safety timer stops it at 31 seconds even if a key release is lost). Cancelling (Esc), closing or minimizing the window, or clicking the tray icon turns it off at once, and so does the summon key when it hides the window. It is never on in the background.
- Audio is never kept. The recording goes to a temporary file that is deleted when recognition finishes, fails or is cancelled. Any leftover from a crash or forced quit is deleted the next time Milo starts, once it is more than 2 minutes old.
- Speech recognition can occasionally mishear or invent short phrases on noise. Anything it hears still goes through the same safety checks and is recorded in the audit log.
- The audit log records only the recognised text, never audio.
- Audio never leaves your computer. Recognition is done by whisper.cpp, a separate offline program.
- Text leaves your computer only if you turn on the [cloud model](#cloud-model-optional) (off by default). With it off, Milo sends no audio and no text anywhere. With it on, some typed text and voice transcripts go to Groq, as listed under [What is sent](#what-is-sent). (Opening a website still opens it in your browser, as you would expect.)

### Voice troubleshooting

- **"I can't find a microphone.":** plug in or enable a microphone and try again.
- **"Windows isn't letting me use the microphone.":** open Windows Settings > Privacy & security > Microphone, turn on microphone access and allow desktop apps to use it.
- **"The microphone stopped working (...).":** the reason is in the brackets, for example the device was disconnected or is busy. Plug it back in or close other apps that use it, then try again. Brief audio buffer glitches are ignored and do not cause this message.
- **"Speech recognition isn't set up yet. Run tools\fetch-whisper.ps1 to download it.":** run the script (see [tools/README.md](tools/README.md)).
- **Push-to-talk key already in use by another program:** Milo says so on save or at start-up. The summon key still works. Choose another push-to-talk key in Settings.
- **"I didn't hear anything.":** nothing was recorded or understood. Hold the key a little longer, speak closer to the microphone, and check the right microphone is the Windows default. Very short or empty results, and common phrases the recognizer invents on silence such as "thank you", are treated the same way.

### Adding your own apps and sites

Open **Settings** in the panel. Under *Apps* click **Add app**, give it a name and the full path to its `.exe` (for example `C:\Tools\app.exe`), then **Save**. After that `open <name>` works immediately. Sites work the same way with a full `https://` address. Only the apps you enter here, plus the built-in ones, can ever be started. (Web addresses, folders and documents can also be opened by typing them in full, subject to the safety checks.) Settings are stored in `%APPDATA%\dev.milo.desktop\settings.json`.

Anything it doesn't understand, or that fails the safety checks, is reported as a clear error (with the cloud model on, some of these are [sent to it](#when-a-sentence-is-sent) first). Commands are recorded in `%APPDATA%\dev.milo.desktop\audit.jsonl`.

## Cloud model (optional)

With this on, a sentence the built-in commands can't handle is sent to [Groq](https://groq.com), which either answers it in words or suggests **one** thing to open. It is off by default, and the built-in commands work the same without it, with no internet and no key.

### Setup

1. Create a Groq account and an API key yourself at <https://console.groq.com>. Groq has had a free plan; its terms and limits can change at any time, so check your account page.
2. Optional: look at the data controls in your Groq account, including zero data retention. Whether to turn them on is your choice; Milo does not change or check them.
3. In Milo open **Settings**, paste the key into **Groq API key** and click **Save key**. The key is saved at once.
4. Tick **Use cloud model (Groq)** and click **Save**. The switch only takes effect when you save; until then Settings says "Click Save to apply." Turning it off takes effect even if the rest of the save fails. With the switch on and no key saved, Settings says "Cloud use is on but no key is saved, so nothing is sent."

**Delete key** removes the key at once. The key is kept in Windows Credential Manager (under Windows Credentials, as the generic credential `groq-api-key.dev.milo.desktop`), not in `settings.json`. The window can only ask whether a key is saved; it never gets the key back.

### When a sentence is sent

The built-in commands are tried first. A sentence is sent only if cloud use is on, a key is saved, and the sentence is one of these:

- not a recognised command, such as `what is a linked list`;
- `open <name>` or `go to <name>` with a name that is not one of your apps or sites, such as `open my downloads`;
- `go to` followed by text with spaces that is not a site name, such as `go to my email`;
- a folder or file command whose argument has no `\`, `/` or `:`, such as `open the downloads folder`.

Other safety refusals are final and are not sent: for example a full path that does not exist, a blocked file type, or an address that is not http/https. `cancel`, `stop`, `never mind`, and short sentences of up to three words starting with those, are not sent either, nor is a lone `yes`, `no`, `ok` or `okay`. Typed and spoken commands behave the same.

If cloud use is on but no key is saved, nothing is sent: the usual message is followed by "Cloud use is on, but no Groq API key is saved. Add it in Settings." If the key cannot be read, it is followed by "I couldn't read your API key. Save it again in Settings." Built-in commands never read the key.

### What is sent

- The sentence, cut to 1,000 characters. **It is sent exactly as you typed or said it**, so anything private in it (a file name, a path, a password) goes too.
- Up to the last 6 exchanges with the model since Milo started (or since the chat was last cleared): your sentence, the model's reply (its kind and text, rewritten by Milo with the text cut to 1,000 characters), and one word for what happened (shown, refused, confirmed, declined, dropped or failed).
- The **names** of your allowed apps and sites, including the built-in ones. Never their paths or addresses.
- Fixed instructions and request settings (such as the model name), and your API key to sign the request in.

Nothing else is added: no audio, file contents, screen, clipboard, user name, audit log or settings.

### Suggestions and confirmation

A suggestion can be to open one of your apps, a site name or http(s) address, a folder, or a file (the same file types as `open file`). It can name something inside Desktop, Documents, Downloads, Pictures, Music or Videos, which Milo turns into the real location on your computer. Milo does not search for files: a name that does not exist is reported as not found.

Each suggestion passes the same safety check as a typed command. If it passes, Milo shows exactly what would open (app name and program path, full path, or full address) and waits. **No** has the keyboard focus. The only way to run it is the **Yes** button; typing or saying "yes" does not answer, and the model cannot answer for you. The question is dropped, and nothing runs, if you:

- click **No**, press `Esc` or click **Cancel**;
- type another command, or press push-to-talk (typing just `yes`, `no`, `ok` or `okay` drops it too, says "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons." and sends nothing);
- hide, close or minimize the window, or quit;
- turn cloud use off and save;
- wait 60 seconds.

If the window is hidden or minimized when a suggestion arrives, it is dropped without asking and the window says so the next time you open it. On **Yes** the suggestion is checked again, and nothing runs if the result is no longer what was shown.

### Answers and spoken replies

An answer is shown as plain text (no clickable links), labelled "From the cloud model (Groq)", and cut to 2,000 characters. It can be wrong. For voice commands, with **Speak replies aloud** on, the first 300 characters or so are read out; a suggestion is read as "Open ...? Check the window." The result of answering Yes or No is shown, not spoken.

`Esc` or **Cancel** while Milo is waiting for Groq returns to Idle at once and the reply is ignored. The request itself is not recalled: the sentence has already been sent. Hiding the window does **not** cancel a request: an answer that arrives later is still kept for you (and read aloud for a voice command), while a suggestion is dropped. A request gives up after 20 seconds and is not retried. If you were offline, the key was rejected or Groq's rate limit was reached, Milo says so. If a request is too large for Groq (usually a long conversation), it says "That was too much for Groq. Press Clear chat and try again."

**Clear chat** (in Settings, or under an answer) makes Milo forget the conversation, so earlier exchanges are not sent again. The conversation is kept only in memory and is also forgotten when you quit or turn cloud use off. Clearing it does not delete anything Groq already received, and does not touch the audit log.

### Privacy notes

- Requests use the Windows system proxy (or the `HTTPS_PROXY` environment variable) and trust the Windows certificate store. A proxy or antivirus that inspects encrypted traffic can therefore see your API key and your questions. Proxy auto-configuration scripts (PAC) are not supported.
- The API key is stored in Windows Credential Manager. Other programs running as you can read it there. On a work or school (domain) account with roaming credentials it may roam to other computers. Uninstalling Milo is not expected to remove it, so use **Delete key** first.
- Turning cloud use on also sends the names of your apps and sites, so don't give them private names.
- The audit log stays on your computer. Each entry has your sentence, what it was understood as, the outcome, a `source` (`rules` or `cloud`) and, for `cloud` entries, a `decision`: `answered`, `failed`, `refused`, `confirmed`, `declined` or `dropped`. Answer text is not logged, but your sentence is, and so is a suggested path or address. The entry is written when the reply (or error) comes back or the question is settled, so quitting before then can leave a sent sentence unlogged.

### Manual checks (cloud)

A person runs these with their own key. Replies come from a model, so wording and choices can differ: record what happened. Not yet run.

| Check | Expected | Result |
|---|---|---|
| Save a key, then look in Credential Manager > Windows Credentials | Settings says "A key is saved."; the entry `groq-api-key.dev.milo.desktop` is listed | |
| With cloud on and saved, delete the key and look again, then type `what is a linked list` | "No key saved." and "Cloud use is on but no key is saved, so nothing is sent."; the entry is gone; the usual "I didn't understand that" message followed by "Cloud use is on, but no Groq API key is saved. Add it in Settings." | |
| Tick or untick the cloud switch without saving | "Click Save to apply." until you click **Save** | |
| While a question is open, type `yes` | The question is gone, "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons.", nothing opens | |
| Cloud off (key saved): type `what is a linked list` | The usual "I didn't understand that" message | |
| `can you pull up my downloads` | Asks to open the Downloads folder; **Yes** opens it | |
| `open my downloads` | Asks to open the Downloads folder | |
| `open report.pdf in my documents` (with and without that file) | Asks to open the file; without it, says it does not exist | |
| `what is a linked list` | A labelled answer; nothing opens | |
| `go to my email` | A question or an answer; nothing opens without **Yes** | |
| Say "show me the pictures folder" | Asks to open Pictures and says to check the window | |
| Unplug the network, then `what is a linked list` | "I couldn't reach Groq. Check your internet connection." | |
| Save a wrong key, then ask a question | "Groq rejected the API key. Check it in Settings." | |
| Press `Esc` while a request is in progress | Idle at once; the late reply is not shown or spoken | |
| Hide the window during a request (once for a question, once for something to open) | The answer is there when shown again; a suggestion is dropped with a message | |
| While a question is open: close the window; then minimize it; then press `Win+D` | Each time the question is gone and nothing opened | |
| Leave a question open for 60 seconds | It goes away with "I stopped waiting, so nothing was opened." | |
| Hold `Enter` while a question appears (submit with `Enter` and keep holding) | It is never answered **Yes** | |
| Hold `Space` while a question appears, then release | It is never answered **Yes** | |
| Press push-to-talk while a question is open | The question is dropped and Milo listens | |
| Turn cloud off and **Save** while a request is in progress (a slow network helps) | "Cloud use was turned off, so I ignored Groq's reply." | |
| Quit from the tray during a request | Milo exits; nothing opens afterwards | |
| `cargo run -p llm --example ask -- "what is a linked list"` (makes one real request with the saved key) | Prints the reply kind and text | |
| Look at your Groq account page | Note what the free limits actually are | |
| Look at `audit.jsonl` after the checks above | `source` and `decision` match what you did; no answer text and no key | |

## Coming from AURION

Milo is the new name of AURION. Quit AURION before starting Milo, because both use the same keyboard shortcuts.

On start, Milo copies `settings.json`, `audit.jsonl` and the `voice` folder from `%APPDATA%\dev.aurion.desktop` to `%APPDATA%\dev.milo.desktop`, if the new folder does not have them yet. Your saved Groq key is moved to `groq-api-key.dev.milo.desktop`. Once you have checked that Milo works, you can delete the old folder yourself.

Two things do not carry over:

- **Start with Windows:** if you had it on, open Settings and click **Save** again, and turn off the old AURION entry in Task Manager > Startup apps.
- **An installed copy of AURION:** Milo installs as a separate program, so uninstall AURION yourself.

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

`cargo run -p milo-core --example smoke` is a manual acceptance check that really opens a browser tab, Notepad and Explorer using the real Windows adapter.

`cargo run -p llm --example ask -- "your question"` sends one real request to Groq with the key saved in Milo. The tests and CI never call Groq and need no key.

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
- [ ] Launch Milo from the Start menu.
- [ ] The window and the tray icon both show.
- [ ] `Ctrl+Alt+A` summons the window.
- [ ] `open notepad` works.
- [ ] Changing a setting and saving it in Settings works.
- [ ] Tick "Start Milo when I sign in to Windows", sign out and back in, and check that Milo starts in the tray without a window.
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
- [ ] With cloud use off, say "open banana": you hear a spoken refusal.
- [ ] Press cancel while it speaks: the speech stops.
- [ ] The microphone indicator appears on press and disappears on release.
- [ ] Deny microphone access in Windows privacy settings: Milo shows a clear error.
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
crates/llm         cloud model interface, Groq adapter and API key storage
crates/core        state machine and the command pipeline
tools              fetch-whisper.ps1, the one-time voice setup script
src-tauri          Tauri shell: window, tray, commands
ui                 React panel
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). License: [MIT](LICENSE).
