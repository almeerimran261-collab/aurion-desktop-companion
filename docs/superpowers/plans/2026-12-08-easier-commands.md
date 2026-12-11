# Easier Commands Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Open things at once (asking only for system tools and installers), understand drives and This PC, and open installed apps by name.

**Architecture:** `router` learns drive phrases; `safety` matches names against an installed-app list and says which actions need a Yes; `actions` reads that list from Windows and launches from it; `core` runs or asks, for typed, spoken and cloud requests alike.

**Tech Stack:** Rust, Tauri 2, `windows` / `windows-sys` crates, React/TypeScript.

**Spec:** `docs/superpowers/specs/2026-12-08-easier-commands-design.md`

## Global Constraints

- No shell, no "run a command" action, no arguments passed to an app.
- `safety::validate` stays the only maker of `Action`s.
- A model reply can only name something; it is never run as a path to a program.
- The installed-app list is never sent to the cloud, written to the audit log or put in settings.
- Two matching apps: open nothing, name at most five.
- Unchanged: file type allowlist, http/https only, no network paths, hidden-character refusal, Yes/No by button only, 60 s expiry, No focused.
- Keyboard shortcuts do not change.
- `contracts` is the source of truth; regenerate `ui/src/generated/` by running `cargo test`.
- Windows: run `pnpm.cmd`; link errors with exit code 1102 mean memory, rerun with `cargo test -j 2`.
- Branch `feature/easier-commands` from `main`; the spec and this plan are its first commit.

## Review Focus

1. Whisper writes "Open D-drive." or "open the d drive": it opens D, not an app search. (Task 1)
2. An ambiguous name with cloud on: the names are shown and nothing is sent to Groq. (Task 4)
3. A system tool reached by a cloud reply or by voice still asks. (Task 4)
4. The app list is still loading or failed to load: built-in and Settings apps work, and the message does not claim the app is not installed. (Task 4)
5. Saving settings keeps the installed-app list. (Task 4)

---

### Task 1: Drives and This PC

**Files:**
- Modify: `crates/contracts/src/lib.rs`, `crates/router/src/lib.rs`, `crates/safety/src/validate.rs`
- Test: `crates/router/tests/`, `crates/safety/tests/` (existing test files)

**Interfaces:**
- Produces: `Intent::OpenThisPc`, `Action::OpenThisPc`; drives are `Intent::OpenFolder { path: "D:\\" }` (upper-case letter).

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn drive_phrases_open_the_drive_root() {
    let d = Intent::OpenFolder { path: r"D:\".into() };
    for text in ["open D drive", "open the d drive", "open drive D", "open d:",
                 "go to D drive", "Open D-drive.", "open the D drive folder"] {
        assert_eq!(parse(text), d, "{text}");
    }
}

#[test]
fn this_pc_phrases() {
    for text in ["open this pc", "open This PC.", "open my computer"] {
        assert_eq!(parse(text), Intent::OpenThisPc, "{text}");
    }
}

#[test]
fn other_words_are_not_drives() {
    for text in ["open google drive", "open onedrive", "open ab drive"] {
        assert!(!matches!(parse(text), Intent::OpenFolder { .. }), "{text}");
    }
}

// safety
#[test]
fn this_pc_needs_no_path() {
    assert_eq!(validate(&Intent::OpenThisPc, &SafetyConfig::default()), Ok(Action::OpenThisPc));
}

#[test]
fn the_system_drive_root_is_a_folder() {
    let path = format!("{}\\", std::env::var("SystemDrive").unwrap());
    assert!(matches!(validate(&Intent::OpenFolder { path }, &SafetyConfig::default()),
                     Ok(Action::OpenPath { .. })));
}
```

- [ ] **Step 2: Run them; expect failures** — `cargo test -p router -p safety`
- [ ] **Step 3: Implement.** In `parse_trimmed`, check these before the generic verbs, ignoring trailing `.`, `!`, `?`. `actions::execute` and `Shown::of` get a placeholder arm for `Action::OpenThisPc` that fails with "not supported yet" until Tasks 3 and 4.
- [ ] **Step 4: `cargo test --workspace`; expect pass**
- [ ] **Step 5: Commit** `feat: understand drive letters and This PC`

### Task 2: Installed-app matching and the confirmation rule

**Files:**
- Modify: `crates/contracts/src/lib.rs`, `crates/safety/src/{config,validate,lib}.rs`
- Create: `crates/safety/src/confirm.rs`
- Test: `crates/safety/tests/installed.rs`

**Interfaces:**
- Produces:
  - `contracts::InstalledApp { name: String, id: String, target: Option<PathBuf> }` (not exported to TypeScript)
  - `SafetyConfig.installed: Arc<Vec<InstalledApp>>` (empty by default)
  - `Action::LaunchInstalled { id: String, name: String, target: Option<PathBuf> }`
  - `SafetyError::AmbiguousApp(String)` — message `Several apps match: A, B. Say the full name.`
  - `safety::needs_confirmation(action: &Action) -> bool`

- [ ] **Step 1: Write the failing tests** (`app(name)` builds an entry with `id = name`, no target)

```rust
// order: Settings and built-in apps, then sites, then installed apps
assert_eq!(launched("notepad", &cfg_with(&["Notepad"])), Action::LaunchApp { .. });
// exact name wins over a longer one
assert_eq!(installed_name("word", &["Word", "Word Viewer"]), "Word");
// every asked word must be a whole word of the name
assert_eq!(installed_name("chrome", &["Google Chrome"]), "Google Chrome");
assert!(is_unknown("note", &["Sticky Notes"]));
// several matches: nothing is picked, at most five names, sorted
assert_eq!(error("studio", &six_studio_apps),
           "Several apps match: Studio A, Studio B, Studio C, Studio D, Studio E. Say the full name.");
// the same name twice is one app
assert_eq!(installed_name("paint", &["Paint", "Paint"]), "Paint");

for name in ["Command Prompt", "Windows PowerShell", "Terminal", "Git Bash",
             "Registry Editor", "Task Manager", "Task Scheduler", "Services",
             "Disk Management", "Computer Management", "Event Viewer",
             "System Configuration", "Run", "Uninstall Foo", "Foo Setup",
             "Foo Installer", "Install Foo"] {
    assert!(needs_confirmation(&installed(name, None)), "{name}");
}
for target in ["cmd.exe", "powershell.exe", "pwsh.exe", "wt.exe", "bash.exe", "wsl.exe",
               "regedit.exe", "mmc.exe", "msconfig.exe", "diskpart.exe", "taskmgr.exe",
               "x.msc", "x.cpl", "x.bat", "x.cmd", "x.ps1", "x.vbs", "x.reg",
               "unins000.exe", "uninstall.exe", "setup.exe"] {
    assert!(needs_confirmation(&installed("Friendly Name", Some(target))), "{target}");
}
for name in ["Google Chrome", "Calculator", "Settings", "Word", "Spotify"] {
    assert!(!needs_confirmation(&installed(name, None)), "{name}");
}
// everything that is not an installed app runs at once
for action in [launch_app, open_path, open_url, Action::OpenThisPc] {
    assert!(!needs_confirmation(&action));
}
```

- [ ] **Step 2: `cargo test -p safety --test installed`; expect compile failure**
- [ ] **Step 3: Implement.** Words are compared lower-case, split on anything not alphanumeric. Name rules: contains "command prompt", "powershell", "terminal", "registry editor", "task manager", "task scheduler", "disk management", "computer management", "event viewer", "system configuration"; equals "run" or "services"; or has a word `bash`, `shell`, `uninstall`, `uninstaller`, `setup`, `install`, `installer`. Placeholder arms as in Task 1.
- [ ] **Step 4: `cargo test --workspace`; expect pass**
- [ ] **Step 5: Commit** `feat(safety): match installed apps and say which need a Yes`

### Task 3: Read and launch installed apps on Windows

**Files:**
- Create: `crates/actions/src/installed.rs`
- Modify: `crates/actions/src/{adapter,windows,lib}.rs`, `crates/actions/Cargo.toml`
- Test: `crates/actions/tests/` (existing mock-adapter tests), unit tests in `installed.rs`

**Interfaces:**
- Consumes: `InstalledApp`, `Action::LaunchInstalled`, `Action::OpenThisPc`
- Produces:
  - `OsAdapter::launch_installed(&self, id: &str) -> io::Result<()>`, `OsAdapter::open_this_pc(&self) -> io::Result<()>`
  - `actions::installed_apps() -> io::Result<Vec<InstalledApp>>`
  - Success messages `Launched {name}` and `Opened This PC`

- [ ] **Step 1: Write the failing tests**

```rust
// execute() calls the right adapter method and reports its error honestly
assert_eq!(run(LaunchInstalled { id: "A!App", name: "Notes", .. }), ok("Launched Notes"));
assert_eq!(mock.calls, ["launch_installed A!App"]);
assert_eq!(run_failing(Action::OpenThisPc), failed_starting_with("Couldn't open This PC:"));

// installed.rs: pure filter
assert!(!keep("Docs site", "https://example.com", None));
for t in ["a.url", "a.htm", "a.html", "a.chm", "a.txt", "a.pdf", "a.md", "a.rtf"] {
    assert!(!keep("Read me", "{id}", Some(Path::new(t))), "{t}");
}
assert!(keep("Chrome", "Chrome", Some(Path::new(r"C:\x\chrome.exe"))));
assert!(keep("Calculator", "Microsoft.WindowsCalculator_x!App", None));
assert!(!keep("  ", "x", None));

// real Windows list: at least one entry, every name and id non-empty
let apps = installed_apps().unwrap();
assert!(!apps.is_empty() && apps.iter().all(|a| !a.name.is_empty() && !a.id.is_empty()));
```

- [ ] **Step 2: `cargo test -p actions`; expect failure**
- [ ] **Step 3: Implement.** Enumerate `FOLDERID_AppsFolder` with the shell COM interfaces (name: `SIGDN_NORMALDISPLAY`; id: `SIGDN_PARENTRELATIVEPARSING`; target: `PKEY_Link_TargetParsingPath`, absent for Store apps), initialising COM on the calling thread. Launch `shell:AppsFolder\<id>` and `shell:MyComputerFolder` with `ShellExecuteExW` (no verb, no parameters) so a failure is returned. No PowerShell.
- [ ] **Step 4: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`; expect pass**
- [ ] **Step 5: Commit** `feat(actions): list and open installed apps`

### Task 4: Run at once or ask

**Files:**
- Modify: `crates/core/src/{pipeline,cloud,fallback,lib}.rs`, `crates/llm/src/prompt.rs`
- Test: `crates/core/tests/{pipeline,cloud}.rs`, `crates/llm/tests/prompt.rs`

**Interfaces:**
- Consumes: `safety::needs_confirmation`, `SafetyConfig.installed`, `actions::installed_apps`
- Produces:
  - `Assistant::with_app_lister(self, lister: Box<dyn Fn() -> io::Result<Vec<InstalledApp>> + Send + Sync>) -> Self`
  - `Assistant::refresh_apps(&self)`
  - Audit `decision` value `auto` for a cloud action run at once
  - Question text for a tool: `Open this system tool?`

- [ ] **Step 1: Write the failing tests**
  - `a_cloud_suggestion_runs_at_once` — reply `open_folder Downloads` → result `Ok`, message ends `(suggested by Groq)`, mock opened it once, no `ConfirmRequested` event, audit `source cloud, decision auto`.
  - `a_system_tool_asks_however_it_arrives` — `open powershell` typed, spoken, and as a cloud reply → `NeedsConfirmation`, nothing launched; `confirm(id)` launches once.
  - `a_late_suggestion_is_not_run` — cancel during the request, cloud turned off during it, window hidden when it returns → nothing opened in each.
  - `an_ambiguous_name_is_not_sent_to_the_cloud` — two matches, cloud on → the `Several apps match` message, provider asked 0 times.
  - `an_unknown_name_rereads_the_list_once` — lister returns the app only on its second call → it launches; a still-unknown name calls the lister once more, not in a loop.
  - `a_failed_list_does_not_claim_the_app_is_missing` — lister errors → built-in apps still work; unknown name gives `I couldn't read your installed apps, so I can't open "x".`
  - `changing_settings_keeps_the_installed_apps` — `set_config`, then an installed app still opens.
  - `installed_names_are_not_sent` — request `app_names` equals the Settings and built-in names only.
  - prompt test — instructions contain `any app on this PC, named as the user said it` and no longer contain `asks the user before`.
- [ ] **Step 2: `cargo test -p milo-core -p llm`; expect failures**
- [ ] **Step 3: Implement.** Hold the list beside the config and add it in `current_config()`. Make the pending question work without a cloud exchange, so the built-in path can ask too. For a cloud action that needs no Yes, repeat today's guards (still owner, cloud still on, window visible) immediately before executing, and remember the exchange with outcome `opened`. `needs_model` treats only an unknown app or site as a reason to ask, never `AmbiguousApp`. Existing tests that expect a question for a folder, file, site or address are changed to expect it to open; the question-lifecycle tests move to a system-tool suggestion.
- [ ] **Step 4: `cargo test --workspace`; expect pass**
- [ ] **Step 5: Commit** `feat(core)!: open at once, ask only for system tools and installers`

### Task 5: App wiring, screens and documents

**Files:**
- Modify: `src-tauri/src/lib.rs`, `ui/src/components/CloudSettings.tsx` and its test, `README.md`, `docs/architecture.md`, `CHANGELOG.md`

**Interfaces:**
- Consumes: `Assistant::with_app_lister`, `Assistant::refresh_apps`, `actions::installed_apps`

- [ ] **Step 1:** Update any UI test that expects the wording "asks before" and run `pnpm.cmd -C ui test`; expect failure if the notice says it.
- [ ] **Step 2:** Give the assistant `actions::installed_apps` and call `refresh_apps` on a new thread at startup.
- [ ] **Step 3:** Reword every promise that a suggestion always waits for Yes. README gets the new rule, the drive phrases, installed apps, and a manual check list: `open D drive`, `open this pc`, a desktop app, a Store app, an ambiguous name, `open powershell` (must ask), one spoken command, `open banana`.
- [ ] **Step 4:** `cargo fmt --all --check`, clippy, `cargo test --workspace`, `pnpm.cmd -C ui lint`, `typecheck`, `test`; expect pass.
- [ ] **Step 5: Commit** `feat(app): load installed apps; docs for easier commands`
