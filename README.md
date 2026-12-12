# Milo — Personal AI Desktop Companion

A Windows desktop assistant built with **Tauri 2 + Rust** and a **React/TypeScript** UI.
Type a command such as `open github`, `open notepad` or `open folder D:\work`, and Milo opens it, showing its state (Idle, Listening, Processing, Speaking, Confirming, Error) and always reporting exactly what happened. Milo lives in a small frosted-glass [island](#the-island) at the top of your screen that appears only when you summon it; Settings has its own window.

**Status:** Milestone 4 (cloud model, optional and off by default). Typed or spoken commands, with answers and suggestions from a [cloud model](#cloud-model-optional) if you turn it on; the VS Code explainer comes in a later milestone. See the [design](docs/superpowers/specs/2026-12-02-milo-design.md) and [architecture](docs/architecture.md).

## What works today

| You type | Milo does |
|---|---|
| `open notepad`, `launch calculator` | Starts a built-in app or one you added in Settings |
| `open chrome`, `open paint` | Starts an [installed app](#installed-apps) |
| `open github`, `go to youtube`, `open example.org` | Opens the site in your browser (http/https only) |
| `open folder D:\work`, `open the D:\work folder` | Opens the folder in Explorer |
| `open D drive`, `open the D drive`, `open drive D`, `open D:`, `open D:\`, `open the D: drive` (any letter; `go to` works too) | Opens the drive; a letter with no drive is reported as "does not exist". A bare letter (`open D`) is an app name, not a drive. |
| `open this pc`, `open my computer` | Opens This PC |
| `open file D:\notes.txt` | Opens the file, but only documents, pictures, audio and video (e.g. `.txt`, `.pdf`, `.docx`, `.png`, `.mp3`). Anything else, including programs and scripts, is refused. |
| `cancel`, `stop`, `never mind` | Returns the display to Idle (to stop a recording or recognition, use `Esc` or the Cancel button) |
| `Ctrl+Alt+A` (anywhere) | Shows the island with the command box focused; press again to hide. Change it in Settings. |
| Hold `Ctrl+Alt+V`, speak, release | Voice command (see below). Change the key in Settings. |
| `Esc` | Cancels a recording, recognition, running command or spoken reply, or drops an open question; hides the island when idle. It cannot stop something that is [already opening](#what-runs-at-once-and-what-asks) |

## The island

Milo's window is a small borderless island with a frosted-glass look. Nothing is on screen until you summon it, and it gets out of the way again.

- **Summon it** with `Ctrl+Alt+A`, by holding the push-to-talk key (`Ctrl+Alt+V`), or with the tray icon. The first two keys can be changed in Settings. When you start Milo yourself, the island shows once so you can see it is running. When Windows starts Milo at sign-in it stays hidden in the tray.
- **Where it appears:** at the top centre of the screen that holds the mouse pointer, a small gap below the top edge. It cannot be moved. Its width is fixed; it reports the height of what it shows and the window is set to that height (at least 48 pixels, at most 60 percent of the screen's work area). A long answer or question detail scrolls inside it, with the Yes and No buttons kept in view. Not yet confirmed by hand that the window always matches its content exactly. Because the window is only as big as the island, the island's soft shadow may be clipped at the window edge (also not yet checked by hand).
- **What it shows:** the command box; a "Microphone is on" indicator while listening; what Milo is doing; a short result; a failure; a Yes/No question with the full detail; or an answer from the cloud model with a **Clear chat** button.
- **Esc** cancels what is running or drops an open question; when nothing is running it hides the island. While Milo is listening, working or speaking, a **Cancel** button stops it with the mouse. An idle island is hidden by `Esc`, the summon key, the tray icon, clicking another window, or the 4-second timer after a result.
- **It hides itself** about 4 seconds after a result that needed nothing from you, and when you click another window while it is idle. It never hides by itself while a question, an answer, a failure or the microphone indicator is showing.
- **Settings** is a separate normal window. Open it with the gear (⚙) on the island or with **Settings** in the tray menu. Only one Settings window exists; asking again brings it to the front. Closing it does not quit Milo, and it never shows questions or the microphone indicator.
- **Reduced motion:** the island's grow and shrink animation is switched off when Windows asks for reduced motion.

Screenshots of the island are to be retaken.

## What runs at once, and what asks

Anything that passes the safety checks **opens at once**: apps, sites, web addresses, folders, drives, This PC and the allowed file types. This is the same for typed commands, spoken commands and [cloud model](#cloud-model-optional) suggestions.

Milo asks **Yes** or **No** first only when it recognises an [installed app](#installed-apps), by its name or by the program file it starts, as one of these:

- a command window, shell or interpreter: Command Prompt, PowerShell, Terminal, Git Bash and other "bash" or "shell" entries, WSL, the Linux distributions Ubuntu, Debian, Kali, Fedora, openSUSE, Oracle Linux and Arch Linux, Python and Node;
- a system tool, such as Registry Editor, Task Manager, Task Scheduler, Services, Disk Management, Control Panel, management consoles, Run or Remote Desktop;
- a shortcut to a script or similar file (`.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.jse`, `.wsf`, `.wsh`, `.hta`, `.py`, `.pyw`, `.jar`, `.reg`, `.msc`, `.cpl`);
- an installer or uninstaller.

Apps you added in Settings, and the built-in ones, run at once whatever they are: you chose them.

**Know the risks:**

- A misheard, mistyped or wrongly guessed request opens immediately. With the cloud model on, that includes a web address, folder or file of an allowed type that the model chose.
- The ask-first list is a block list and **cannot be complete**. It is recognition by name or program file only, so some tools may open without asking on any Windows (for example a Linux distribution or interpreter not named above). The name rules are English only and Store apps give no program file, so this is more likely on a Windows in another language.
- A launch that is already starting **cannot be cancelled**. `Esc` or **Cancel** before Milo starts opening something stops it, whether it was typed, spoken or suggested by the cloud model; once the launch has started, it only stops the result being shown.
- Windows still shows its own permission prompt for anything that needs administrator rights. Milo cannot answer it.

### The question

It shows the app's name and, when known, the program it starts. **No** has the keyboard focus. The only way to run it is the **Yes** button; typing or saying "yes" does not answer, and the model cannot answer for you. A spoken command's question is also read aloud ("Open ...? Check the window."); the result of answering is shown, not spoken. The question is dropped, and nothing runs, if you:

- click **No**, press `Esc` or click **Cancel**;
- type another command, or press push-to-talk (typing just `yes`, `no`, `ok` or `okay` drops it too, says "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons." and sends nothing);
- hide, close or minimize the window, or quit;
- turn cloud use off and save (only for a question about a cloud suggestion);
- wait 60 seconds.

If the window is hidden or minimized when the question is due, it is dropped without asking and the window says so the next time you open it. On **Yes** the request is checked again, and nothing runs if the result is no longer what was shown.

## Installed apps

`open <name>` (also `launch` and `start`) can start the apps in your Start menu's "All apps" list, without adding them in Settings.

- Built-in apps and sites and the ones from Settings are tried first.
- Then an installed app with exactly that name (ignoring case), or else the only one whose name contains every word you said: "chrome" finds "Google Chrome".
- **Several matches:** Milo names them (at most five), says "Say the full name." and opens nothing. It does not guess and does not ask the cloud model.
- Entries that are web links or documents are left out.
- The list is read in the background when Milo starts, and again when you name an app it does not know, so a newly installed app works without a restart. If it cannot be read, Milo says so.
- The list stays on your computer. Installed-app names are **not sent** to the cloud model. (A sentence you type or say is sent as written, if it [qualifies](#when-a-sentence-is-sent).)
- Some entries pass options of their own to their program; Milo starts the entry as it is and adds nothing.

Names Milo reads differently:

- A typed or spoken name with a dot and no spaces, such as `paint.net`, is treated as a **web address**, so `open paint.net` opens the website, not the app. (An app suggested by the cloud model is still looked up by name.)
- `open file ...` and `open folder ...` are file and folder commands. `open file explorer` and `open explorer` are the exception: they open the installed app File Explorer. For any other app whose name starts with one of those words, use `launch` or `start` instead of `open`.

## Voice

1. One-time setup: run `tools\fetch-whisper.ps1` (see [tools/README.md](tools/README.md)). It downloads about 160 MB once and checks it. After that, voice works offline.
2. Hold the push-to-talk key (default `Ctrl+Alt+V`), say a command such as "open notepad", and release. The window shows while you speak.
3. A banner reads "Microphone is on. Release the key to send." It appears when you press the key and stays until the result is ready, so it is also visible while Milo works out what you said, after the microphone has already stopped. Recording stops when you release the key, or after 30 seconds.
4. Milo runs your words through the same router and safety checks as typed text (and, if you turned it on, the [cloud model](#cloud-model-optional)), opens what passes [at once](#what-runs-at-once-and-what-asks), then speaks the result. Only voice commands are answered aloud; typed commands stay silent. Turn spoken replies off in **Settings**.
5. `Esc` or the **Cancel** button stops recording, recognition and speech. Typing or saying the word "cancel" only resets the display to Idle; it does not stop a recording or recognition that is already in progress.
6. Hiding the window while recording (the close button, minimizing it, clicking the tray icon, or pressing the summon key when it hides the window) stops the microphone and throws the audio away.

**Settings** also has a "Start Milo when I sign in to Windows" option; Milo then starts hidden in the tray.

### Privacy

- The microphone is on only while you hold the push-to-talk key and the window is shown, for at most 30 seconds (a safety timer stops it at 31 seconds even if a key release is lost). Cancelling (Esc), closing or minimizing the window, or clicking the tray icon turns it off at once, and so does the summon key when it hides the window. It is never on in the background.
- Audio is never kept. The recording goes to a temporary file that is deleted when recognition finishes, fails or is cancelled. Any leftover from a crash or forced quit is deleted the next time Milo starts, once it is more than 2 minutes old.
- Speech recognition can occasionally mishear or invent short phrases on noise. Anything it hears still goes through the same safety checks and is recorded in the audit log, but if misheard words name something that passes them, it opens without asking.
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

### Natural voice (optional)

Milo speaks with the Windows voice until a better one is installed. The natural voice is Kokoro, which runs on your own computer; no text is sent anywhere to speak it.

1. One-time setup: run `powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-voice.ps1` (see [tools/README.md](tools/README.md)). It downloads about 132 MB once, checks it, and installs six files (mostly the 114 MB model) into `%APPDATA%\dev.milo.desktop\voice\kokoro\`.
2. Restart Milo. It loads the natural voice in the background a couple of seconds after start-up; until then, and whenever the files are missing or fail to load, the Windows voice speaks.
3. Open **Settings**. The status line under the **Voice** dropdown says which voice is in use and why (for example, which files are missing). Pick Heart, Adam or Emma and click Save, then **Preview** to hear the saved voice.

Honest limits (none of this has been measured on a real machine yet):

- Speech is generated at roughly real-time speed on an ordinary computer, so a long reply takes about as long to generate as to say.
- **Esc** or **Cancel** takes effect at the end of the sentence being generated (about 1 to 2 seconds), not in the middle of a word. A new reply interrupts the one still being spoken.
- Pronunciation comes from a word list, not from a rules engine (the GPL-licensed espeak-ng is deliberately not used). A word that is not in the list is replaced by its base form ("opened" becomes "open") or a respelling ("PDF" becomes "P D F"); if neither works it is skipped. So a few unusual names may be respelled or skipped, and tense or plural endings of unknown words may be dropped.

Licences for the voice model and its runtime are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

### Adding your own apps and sites

Open **Settings** (the gear on the island, or the tray menu). Under *Apps* click **Add app**, give it a name and the full path to its `.exe` (for example `C:\Tools\app.exe`), then **Save**. After that `open <name>` works immediately and runs without a question. Sites work the same way with a full `https://` address. You only need this for programs that are not in the [installed-app list](#installed-apps), or to give one your own name. Milo can start the built-in apps, the ones you enter here and installed apps; it never runs a program from a path you or the model type, and never passes it arguments of its own. (Web addresses, folders and documents can also be opened by typing them in full, subject to the safety checks.) Settings are stored in `%APPDATA%\dev.milo.desktop\settings.json`.

Network folders and files are refused: a path written as `\\server\share`, and also one that only leads to a share, such as a drive letter mapped to a network share or a link to one. Milo checks where the path really leads before opening it. Local drives and folders open as usual. (The check is tested on the resolved path; it has not been tried with a real mapped drive.)

Anything it doesn't understand, or that fails the safety checks, is reported as a clear error (with the cloud model on, some of these are [sent to it](#when-a-sentence-is-sent) first). Commands are recorded in `%APPDATA%\dev.milo.desktop\audit.jsonl`, including what was opened. When a name matched several installed apps, only the number of matches is recorded, not their names.

## Visualizer

A separate window that shows sorting and a linked list one step at a time, each step with a sentence. Open it by typing or saying `open visualizer`, `show me sorting`, `show me bubble sort` (or `selection sort`, `insertion sort`) or `show me linked list`, or choose **Visualizer** in the tray menu.

- Sorting: bubble, selection and insertion sort on 2 to 20 whole numbers from 0 to 999, typed or random.
- Linked list: insert at the front, end or a position, delete, and search; at most 12 items. Positions start at 0.
- `Space` plays or pauses; the left and right arrows step.
- It works offline and runs no code of yours. The cloud model is not involved.

## Cloud model (optional)

With this on, a sentence the built-in commands can't handle is sent to [Groq](https://groq.com), which either answers it in words or suggests **one** thing to open, which then [opens at once](#suggestions) unless Milo [recognises it](#what-runs-at-once-and-what-asks) as a system tool, command window or installer. It is off by default, and the built-in commands work the same without it, with no internet and no key.

### Setup

1. Create a Groq account and an API key yourself at <https://console.groq.com>. Groq has had a free plan; its terms and limits can change at any time, so check your account page.
2. Optional: look at the data controls in your Groq account, including zero data retention. Whether to turn them on is your choice; Milo does not change or check them.
3. In Milo open **Settings**, paste the key into **Groq API key** and click **Save key**. The key is saved at once.
4. Tick **Use cloud model (Groq)** and click **Save**. The switch only takes effect when you save; until then Settings says "Click Save to apply." Turning it off takes effect even if the rest of the save fails. With the switch on and no key saved, Settings says "Cloud use is on but no key is saved, so nothing is sent."

**Delete key** removes the key at once. The key is kept in Windows Credential Manager (under Windows Credentials, as the generic credential `groq-api-key.dev.milo.desktop`), not in `settings.json`. The window can only ask whether a key is saved; it never gets the key back.

### When a sentence is sent

The built-in commands are tried first. A sentence is sent only if cloud use is on, a key is saved, and the sentence is one of these:

- not a recognised command, such as `what is a linked list`;
- `open <name>` with a name that is not one of your apps or sites and matches no installed app, such as `open my downloads`;
- `go to <name>` with a name that is not one of your sites (installed apps are not looked up for `go to`);
- `go to` followed by text with spaces that is not a site name, such as `go to my email`;
- a folder or file command whose argument has no `\`, `/` or `:`, such as `open the downloads folder`.

Other safety refusals are final and are not sent: for example a full path that does not exist, a blocked file type, or an address that is not http/https. Drive phrases, `open this pc` and a name matching several installed apps are answered on your computer and are not sent. `cancel`, `stop`, `never mind`, and short sentences of up to three words starting with those, are not sent either, nor is a lone `yes`, `no`, `ok` or `okay`. Typed and spoken commands behave the same.

If cloud use is on but no key is saved, nothing is sent: the usual message is followed by "Cloud use is on, but no Groq API key is saved. Add it in Settings." If the key cannot be read, it is followed by "I couldn't read your API key. Save it again in Settings." Built-in commands never read the key.

### What is sent

- The sentence, cut to 1,000 characters. **It is sent exactly as you typed or said it**, so anything private in it (a file name, a path, a password) goes too.
- Up to the last 6 exchanges with the model since Milo started (or since the chat was last cleared): your sentence, the model's reply (its kind and text, rewritten by Milo with the text cut to 1,000 characters), and one word for what happened (shown, opened, refused, confirmed, declined, dropped or failed).
- The **names** of the apps and sites from Settings and the built-in ones. Never their paths or addresses, and never your installed-app names.
- Fixed instructions and request settings (such as the model name), and your API key to sign the request in.

Nothing else is added: no audio, file contents, screen, clipboard, user name, audit log or settings.

### Suggestions

A suggestion can be to open an app (one of yours, or an installed app, which Milo looks up on your computer), a site name or http(s) address, a folder, or a file (the same file types as `open file`). It can name something inside Desktop, Documents, Downloads, Pictures, Music or Videos, which Milo turns into the real location on your computer. Milo does not search for files: a name that does not exist is reported as not found.

Each suggestion passes the same safety check as a typed command. If it passes, it **opens at once**, and the result says what was opened, followed by "(suggested by Groq)". The model can guess wrong, and you see what it chose only after it has opened. An installed app Milo [recognises](#what-runs-at-once-and-what-asks) as a system tool, command window or installer is [asked about](#the-question) instead, exactly as when you type it. A suggestion containing hidden or direction-changing characters is refused.

A suggestion is not opened if, by the time the reply arrives, you cancelled the request, turned cloud use off, or hid or minimized the window.

### Answers and spoken replies

An answer is shown as plain text (no clickable links), labelled "From the cloud model (Groq)", and cut to 2,000 characters. It can be wrong. For voice commands, with **Speak replies aloud** on, the first 300 characters or so are read out. What a suggestion opened is read out too; one that needs a Yes is read as "Open ...? Check the window."

`Esc` or **Cancel** while Milo is waiting for Groq returns to Idle at once and the reply is ignored. The request itself is not recalled: the sentence has already been sent. Hiding the window does **not** cancel a request: an answer that arrives later is still kept for you (and read aloud for a voice command), while a suggestion is dropped. A request gives up after 20 seconds and is not retried. If you were offline, the key was rejected or Groq's rate limit was reached, Milo says so. If a request is too large for Groq (usually a long conversation), it says "That was too much for Groq. Press Clear chat and try again."

**Clear chat** (in Settings, or under an answer) makes Milo forget the conversation, so earlier exchanges are not sent again. The conversation is kept only in memory and is also forgotten when you quit or turn cloud use off. Clearing it does not delete anything Groq already received, and does not touch the audit log.

### Privacy notes

- Requests use the Windows system proxy (or the `HTTPS_PROXY` environment variable) and trust the Windows certificate store. A proxy or antivirus that inspects encrypted traffic can therefore see your API key and your questions. Proxy auto-configuration scripts (PAC) are not supported.
- The API key is stored in Windows Credential Manager. Other programs running as you can read it there. On a work or school (domain) account with roaming credentials it may roam to other computers. Uninstalling Milo is not expected to remove it, so use **Delete key** first.
- Turning cloud use on also sends the names of the apps and sites you add in Settings, so don't give them private names.
- The audit log stays on your computer. Each entry has your sentence, what it was understood as, the outcome (which says what was opened), a `source` (`rules` or `cloud`) and a `decision`: `auto` (opened, or tried, without a question), `confirmed`, `declined`, `dropped`, `refused`, or for `cloud` also `answered` or `failed`; it is empty for other `rules` entries. Answer text is not logged, but your sentence is, and so is a suggested path or address. A name matching several installed apps is recorded only as a count. The entry is written when the reply (or error) comes back, the action has run or the question is settled, so quitting before then can leave a sent sentence unlogged.

### Manual checks (cloud)

A person runs these with their own key. Replies come from a model, so wording and choices can differ: record what happened. Not yet run.

| Check | Expected | Result |
|---|---|---|
| Save a key, then look in Credential Manager > Windows Credentials | Settings says "A key is saved."; the entry `groq-api-key.dev.milo.desktop` is listed | |
| With cloud on and saved, delete the key and look again, then type `what is a linked list` | "No key saved." and "Cloud use is on but no key is saved, so nothing is sent."; the entry is gone; the usual "I didn't understand that" message followed by "Cloud use is on, but no Groq API key is saved. Add it in Settings." | |
| Tick or untick the cloud switch without saving | "Click Save to apply." until you click **Save** | |
| While a question is open (`open powershell` gives one, see [easier commands](#manual-checks-easier-commands)), type `yes` | The question is gone, "I dropped the question, so nothing was opened. Ask again, then use the Yes or No buttons.", nothing opens | |
| Cloud off (key saved): type `what is a linked list` | The usual "I didn't understand that" message | |
| `can you pull up my downloads` | The Downloads folder opens without a question; the result ends "(suggested by Groq)" | |
| `open my downloads` | The same, unless an installed app matches the words | |
| `open report.pdf in my documents` (with and without that file) | The file opens at once; without it, says it does not exist | |
| `what is a linked list` | A labelled answer; nothing opens | |
| `go to my email` | A web page opens at once, or an answer; note which address was chosen | |
| Say "show me the pictures folder" | Pictures opens at once and the result is read out | |
| `can you open a command window for me` | A question, not an open window (or an answer) | |
| Unplug the network, then `what is a linked list` | "I couldn't reach Groq. Check your internet connection." | |
| Save a wrong key, then ask a question | "Groq rejected the API key. Check it in Settings." | |
| Press `Esc` while a request is in progress | Idle at once; the late reply is not shown or spoken | |
| Hide the window during a request (once for a question to the model, once for something to open) | The answer is there when shown again; a suggestion is dropped with a message and nothing opens | |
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

## Manual checks (natural voice)

NOT yet run on a real machine. A person runs these after `tools\fetch-voice.ps1`:

- [ ] `powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-voice.ps1` ends with `Voice is set up.`, and `-VerifyOnly` prints `OK` for six files.
- [ ] Restart Milo; after a few seconds Settings says it is using the natural voice; Preview speaks "Hi, I'm Milo. This is how I sound." in Heart, Adam and Emma.
- [ ] A voice command is answered aloud in the chosen voice. Note how long a sentence takes to start and to finish.
- [ ] Listen for words that go missing: a reply with negations written with a curly apostrophe ("don’t", "won’t", "can’t", "isn’t"; the "not" must be heard, or the meaning flips), numbers ("5 minutes", "10:30", "12/12/2026"; Milo writes them out as words before speaking) and an app name ("Spotify"). A developer run of the model with the lexicon only (no espeak) said the written-out numbers and the four negations, and skipped "Spotify" and "WhatsApp"; note what you hear.
- [ ] Close Milo from the tray during the first seconds after start (while the natural voice loads), start it again: the natural voice still loads. If Settings instead says the natural voice didn't finish loading last time, run `tools\fetch-voice.ps1` again or delete `%APPDATA%\dev.milo.desktop\voice\kokoro-loading.marker`.
- [ ] Esc during a long reply stops it by the end of the current sentence.
- [ ] Rename or remove the `kokoro` folder, restart Milo: it still starts, speaks with the Windows voice, and the Settings status line explains why.

## Manual checks (easier commands)

A person runs these. Which apps are installed differs per PC: record what you used and what happened. Not yet run.

| Check | Expected | Result |
|---|---|---|
| `open D drive` (use a letter you have) | The drive opens at once | |
| `open this pc` | This PC opens | |
| `open <a desktop app you have>`, for example `open chrome` | It starts without a question | |
| `open <a Store app you have>`, for example `open paint` | It starts without a question | |
| `open <a word shared by two or more installed apps>` | Milo names them (at most five) and opens nothing; `audit.jsonl` has only the count | |
| `open powershell` | **Must ask** before opening. If Milo lists several matches instead, say one in full, such as `open windows powershell`: it must ask | |
| One spoken command, for example "open this pc" | It runs at once and the result is read out | |
| `open banana` (cloud off) | "I don't know an app called "banana"."; nothing opens | |

## Manual checks (island window)

A person runs these, with the app built and started by hand. **Not yet run.** Nothing about the island's look, transparency, focus or multi-monitor behaviour has been confirmed on a real screen; record what happened next to each box.

- [ ] Summon with `Ctrl+Alt+A`: the island appears at the top centre with the command box focused, and typing works at once.
- [ ] Summon by voice (hold `Ctrl+Alt+V`): the island appears, the "Microphone is on" indicator shows, and it stays until the result is ready. Check that this island can take focus, so `Esc` works.
- [ ] Type `open notepad`: the result shows, Notepad opens, and the island hides itself after about 4 seconds.
- [ ] A Yes/No question (`open powershell`): the full detail shows with **No** focused; the island does not hide while it waits.
- [ ] A long answer from the cloud model: the island stops at 60 percent of the screen height, the text scrolls inside it, and **Clear chat** is reachable.
- [ ] A failure (for example `open banana` with cloud use off): it stays until `Esc` or the next command.
- [ ] Click another window while the island is idle: it hides.
- [ ] Click another window while a question is open: it stays up.
- [ ] The microphone indicator while listening: visible the whole time the microphone is on.
- [ ] Two monitors: the island appears on the screen that holds the mouse pointer, and does not jump to another screen when it grows.
- [ ] Windows "reduced motion" (Settings > Accessibility > Visual effects > Animation effects off): the island changes size without animating.
- [ ] Settings opens from the gear on the island and from the tray menu; a second request brings the same window to the front; closing it does not quit Milo.
- [ ] Clear chat in Settings while an answer shows on the island: the answer goes away.
- [ ] Quit from the tray works with the island and Settings both open.
- [ ] The island leaves no invisible area that blocks clicks: click just outside its visible edge, below it and beside it, and check the window underneath receives the click.
- [ ] Frosted glass: the text is readable over a light, a dark and a busy background, in Windows light and dark mode.
- [ ] Start Milo from the Start menu: the island shows once. Start it with Windows at sign-in: nothing shows until you summon it.

## Manual checks (visualizer)

NOT yet run on a real machine.

- [ ] Open it by typing `show me bubble sort`, by saying `show me linked list`, and from the tray menu.
- [ ] With the window already open or minimized, ask for another view: it comes to the front and switches.
- [ ] Play, pause and step each sort; try your own numbers, 20 numbers and bad input.
- [ ] Insert, delete and search in the linked list, including on an empty list and a full one.
- [ ] Resize to the smallest size, use the keyboard, and check Windows light and dark mode.
- [ ] Close the window: Milo keeps running in the tray.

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

The first Rust build downloads the prebuilt sherpa-onnx library for the natural voice (about 125 MB, about 1 GB unpacked under `target/`). Set `SHERPA_ONNX_LIB_DIR` or `SHERPA_ONNX_ARCHIVE_DIR` to use a local copy instead; see [CONTRIBUTING.md](CONTRIBUTING.md).

## Run

```powershell
pnpm.cmd -C ui install
pnpm.cmd -C ui tauri dev
```

The island hides to the system tray when it goes away; use the tray menu's **Quit** to exit. Closing the Settings window only closes it.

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
- [ ] The island shows once at launch, and the tray icon shows.
- [ ] `Ctrl+Alt+A` summons the island.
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
crates/safety      Intent -> Action validation, allowlists, what needs a Yes, audit log
crates/settings    load, validate and save user settings; merge into the allowlist
crates/actions     executes Actions through an OS adapter; reads the installed-app list
crates/voice       recording, offline speech recognition (whisper.cpp) and text to speech
crates/llm         cloud model interface, Groq adapter and API key storage
crates/core        state machine and the command pipeline
tools              fetch-whisper.ps1 and fetch-voice.ps1, the one-time voice setup scripts
src-tauri          Tauri shell: island and Settings windows, tray, commands
ui                 React: the island and the Settings screen
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). License: [MIT](LICENSE).
