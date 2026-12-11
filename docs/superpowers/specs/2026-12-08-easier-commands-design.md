# Milo: easier commands (design)

Date: 2026-12-08 · Status: approved 2026-12-08, with the voice-key change left out · Builds on `2026-12-07-m4-cloud-llm-design.md`

Items marked **(proposed)** were filled in by the writer and are open to correction. Everything else was decided by the team.

## 1. Intent and why

Using Milo takes too many steps. It asks Yes/No for things that are harmless, does not understand "open D drive", and knows only two apps. A command should simply happen, with a question kept for things that can change the system.

## 2. Goals, non-goals, anti-goals

**Goals**
1. A command or cloud suggestion to open something runs at once, except for system tools and uninstallers.
2. "Open D drive" and "open This PC" work without the cloud.
3. Installed apps can be opened by name without adding them in Settings.

**Non-goals:** the Dynamic Island window, new voices, a different voice key, web search, volume or media controls, closing apps, changing any system setting.

**Anti-goals (a failure even if it works)**
- Any shell or "run a command" action, or passing arguments to an app.
- The model's words being run as a path to a program. It can only name something Milo then looks up.
- The list of installed apps being sent to the cloud.
- Guessing between two apps.

## 3. Decisions made by the team

| Question | Decision |
|---|---|
| What runs without asking? | **Option B:** folders, drives, ordinary apps, sites, web addresses and allowed file types. Ask only for system tools and uninstallers |
| Voice key | **Unchanged** (`Ctrl+Alt+V`). Holding `Ctrl+Win` was considered, then left out for now |

Option B replaces the Milestone 4 rule "a suggested action runs only after the user confirms it".

## 4. Approaches considered

**Confirmation:** A, ask also for files and unfamiliar addresses; **B, chosen**; C, ask for most cloud suggestions. B is the fastest and accepts that a wrong guess opens at once.

**Finding apps (proposed):**
| Way | Trade-off |
|---|---|
| **Windows' own Start apps list** | Covers desktop and Store apps with the names people see. **Proposed** |
| Read Start menu shortcut files | Simple, but misses Store apps (47 of 158 entries on the first test PC are Store-style) |
| Search program folders for `.exe` files | Finds helpers and installers nobody means to open |

## 5. Behaviour

### 5.1 What runs at once
- Everything today's safety check accepts. Its limits do not change: only the listed document, picture, audio and video file types, only http and https, no network paths.
- This applies to typed commands, spoken commands and cloud suggestions.
- The result says what was opened. For a cloud suggestion it also says it was suggested by Groq **(proposed)**.
- A cloud suggestion is still **not** run if the request was cancelled, cloud use was turned off meanwhile, or the window was hidden or minimized when the reply arrived **(proposed)**.
- A suggestion containing hidden or direction-changing characters is still refused.

### 5.2 What still asks
Yes/No, with the current rules (buttons only, No focused, 60 seconds, checked again on Yes):
- **System tools:** command windows and shells (Command Prompt, PowerShell, Terminal, WSL, Git Bash), Registry Editor, management consoles (`.msc`), Task Scheduler, Services, Disk Management, System Configuration **(proposed list)**.
- **Uninstallers and installers:** an entry whose name or target says uninstall, setup or install **(proposed)**.

This holds however the request arrived. Apps the user added in Settings keep running at once, because the user chose them **(proposed)**.

The list is a block list and cannot be complete. Opening a program changes nothing by itself, and Windows still shows its own permission prompt for administrator actions.

### 5.3 Drives and This PC
- Understood locally: `open D drive`, `open the D drive`, `open drive D`, `open D:` **(proposed wording)**, with the same for other letters.
- `open this pc`, `open my computer`.
- A drive that does not exist is reported as not found.

### 5.4 Installed apps
- Order: apps and sites from Settings and the built-ins first, then installed apps.
- Match **(proposed)**: the exact name ignoring case; otherwise the one app whose name contains every word asked for ("chrome" finds "Google Chrome").
- Several matches: Milo names them (at most five) and opens nothing.
- No match: as today (ask the cloud if it is on, otherwise say so). A cloud reply naming an app is matched the same way, on this PC.
- Entries that are web links or documents are left out **(proposed)**.
- Speed **(proposed)**: the list is read in the background when Milo starts (measured on the first test PC: 0.25 to 0.5 s for 159 entries) and kept in memory, so a lookup takes no noticeable time.
- A name that is not in the list makes Milo read it again once, so newly installed apps work without a restart **(proposed)**.

### 5.5 Audit log
Records, as today, plus whether an action ran at once or after Yes.

## 6. Shape of the code (proposed)

- `router` recognises drives and This PC.
- `safety` stays the only maker of `Action`s; it gets the installed-app list as part of its configuration and says whether an action needs confirmation.
- Listing installed apps is behind a small interface so tests use a fake list.
- The model's instructions and the cloud privacy notice are updated to the new rule. Before this change both said Milo asks before opening anything; now both say a suggestion that passes the safety check opens at once, and Milo asks first only for system tools and installers.
- README, architecture notes and the safety notes are updated; they currently promise a Yes for every suggestion.

## 7. Testing and done

- Unit tests for every rule in section 5, with a fake app list.
- By hand: `open D drive`, `open this pc`, a desktop app, a Store app, an ambiguous name, `open powershell` (must ask), and a spoken command.
- Done when those pass, CI is green and the documents no longer promise the old confirmation rule.

## 8. Left to the builder

How the Start apps list is read and launched, message wording, and the split into pull requests.
