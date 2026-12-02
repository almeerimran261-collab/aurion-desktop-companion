# AURION Milestone 1 — Walking Skeleton Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. (Team members implementing by hand follow the same steps.)

**Goal:** Typed text such as "open github" opens an app, folder or website on Windows through the real architecture (router → safety → actions), with a visible assistant state, cancel, and an audit log. No voice, no LLM.

**Architecture:** A Cargo workspace of small, mostly pure Rust crates (`contracts`, `core`, `router`, `safety`, `actions`) wrapped by a Tauri 2 shell. A React/TypeScript panel talks to the backend over typed Tauri commands and events; TS types are generated from the Rust `contracts` crate so the two sides cannot drift. OS calls sit behind an `OsAdapter` trait so everything except the thin Windows implementation is unit-testable.

**Tech Stack:** Rust (stable), Tauri 2, React + TypeScript (Vite), pnpm, `ts-rs` (type generation), `serde`/`serde_json`, `thiserror`, `open` crate, Vitest + React Testing Library, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-02-aurion-design.md`

## Global Constraints

- Windows 11 only; Rust + Tauri 2; React + TypeScript UI; Python only in `tools/`, never shipped.
- Fixed action vocabulary: there is no "run command" action and no shell passthrough anywhere.
- URLs: http/https only. App launching resolves names through an allowlist, never a raw string.
- Every action returns `ActionResult::{Ok, Failed(reason)}`; the UI reports exactly that, and never reports success on failure.
- Cancel works from any state and returns to Idle.
- `core` must not depend on any LLM, editor-bridge or visualizer code.
- Git: protected `main`, branches `feature/<area>-<topic>`, PR with one reviewer who does not own the module, squash merge, Conventional Commits. No secrets, `.env`, model files or build output committed.
- CI runs `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `pnpm lint`, `pnpm test`.

## Review Focus

Inputs the spec implies but does not enumerate, most likely first. Each has a pinning test in the owning task.

1. **Opening a file that is really a program:** `open file C:\x\setup.exe`, `.bat`, `.ps1`, `.lnk`, `.msi` must be rejected, not executed. (Task 6)
2. **URL tricks:** `javascript:alert(1)`, `file:///C:/Windows`, `data:` URLs, `https://github.com@evil.com`, uppercase `HTTPS://`. Only plain http/https to the typed host passes. (Task 6)
3. **Messy paths:** quoted paths (`"D:\my folder"`), trailing spaces, relative paths with `..`, nonexistent paths, and UNC paths (`\\server\share`). Must give a clear error, never a panic or silent success. (Task 6)
4. **Messy text:** empty string, whitespace only, mixed case, 10,000-character input, non-ASCII text. Must yield `Intent::Unknown`, never a panic. (Task 5)
5. **Re-entrancy and failure honesty:** submitting while Processing is rejected; cancel while Idle is a no-op; an OS launch failure produces `Failed` plus the Error state, not `Ok`. (Tasks 4, 7, 9)

---

## File Structure

```
Cargo.toml                      workspace root
crates/contracts/src/lib.rs     shared types (+ generated TS)
crates/core/src/{lib,state,pipeline}.rs
crates/router/src/lib.rs
crates/safety/src/{lib,config,validate,audit}.rs
crates/actions/src/{lib,adapter,windows}.rs
src-tauri/                      Tauri shell (main.rs, commands.rs, tray.rs)
ui/                             React app; ui/src/generated/ holds generated TS types
.github/workflows/ci.yml
docs/{architecture.md,adr/0001-tauri-rust.md}
README.md CONTRIBUTING.md CODE_OF_CONDUCT.md LICENSE CHANGELOG.md .gitignore
```

Tasks 1–2 come first. After Task 2, tasks 4, 5, 6, 7 and 8 can proceed in parallel; Task 9 integrates them.

---

### Task 1: Toolchain, repository and CI (Owner: A, ~8h)

**Files:**
- Create: `Cargo.toml` (workspace), `.gitignore`, `.github/workflows/ci.yml`, `README.md` (setup section), `ui/package.json`
- Modify: none

**Interfaces:**
- Produces: a workspace that builds with `cargo build --workspace` and `pnpm -C ui install`; the CI workflow every later task relies on.

- [ ] **Step 1: Install prerequisites on each machine** — Rust via rustup (stable, MSVC target), Visual Studio C++ Build Tools, Node LTS and pnpm. Document exact steps in `README.md`. Verify: `rustc --version`, `cargo --version`, `pnpm --version` all print versions.
- [ ] **Step 2: Initialise git and create the GitHub repo** `aurion-desktop-companion` (the team chooses the license and visibility); create `main` with protection requiring a PR and one review. Commands go in `CONTRIBUTING.md`.
- [ ] **Step 3: Create the workspace `Cargo.toml`** listing members `crates/*` and `src-tauri`; `.gitignore` covers `target/`, `node_modules/`, `.env`, `*.bin`, `*.gguf`, `ui/dist/`.
- [ ] **Step 4: Write `ci.yml`** on `windows-latest` running the five commands from Global Constraints (skip the Rust steps until the first crate exists by using `--workspace` with an empty-but-valid member).
- [ ] **Step 5: Verify** a PR from `feature/infra-ci` shows a green CI run, and a second teammate builds from a fresh clone following only the README.
- [ ] **Step 6: Commit** `chore: scaffold workspace and CI`.

### Task 2: `contracts` crate and generated TS types (Owner: B; A and C review; ~8h)

**Files:**
- Create: `crates/contracts/src/lib.rs`, `crates/contracts/tests/ts_export.rs`, `ui/src/generated/` (generated output)
- Test: `crates/contracts/tests/serde_roundtrip.rs`

**Interfaces:**
- Produces (all `Serialize + Deserialize + Clone + Debug + PartialEq` and `ts_rs::TS`):
  - `enum AssistantState { Idle, Listening, Processing, Speaking, Error }`
  - `enum Intent { OpenApp { name: String }, OpenFolder { path: String }, OpenFile { path: String }, OpenSite { target: String }, Cancel, Unknown { raw: String } }`
  - `enum Action { LaunchApp { exe: PathBuf }, OpenPath { path: PathBuf }, OpenUrl { url: String } }` — `PathBuf` is exported to TS as `string`.
  - `enum ActionResult { Ok { message: String }, Failed { reason: String } }`
  - `enum AssistantEvent { StateChanged { state: AssistantState }, CommandReceived { text: String }, Finished { result: ActionResult } }`

- [ ] **Step 1: Write the failing test `intent_roundtrips_through_json`** asserting `serde_json::from_str(&serde_json::to_string(&Intent::OpenApp{name:"notepad".into()})?)? == Intent::OpenApp{name:"notepad".into()}`; add the same for `ActionResult::Failed`.
- [ ] **Step 2: Run** `cargo test -p contracts` — expect FAIL (types missing).
- [ ] **Step 3: Implement the types above** in `lib.rs` with `#[serde(tag = "type")]` on every enum.
- [ ] **Step 4: Run** `cargo test -p contracts` — expect PASS.
- [ ] **Step 5: Add test `ts_files_are_generated`** asserting `ui/src/generated/AssistantState.ts` and `Intent.ts` exist after `cargo test -p contracts`. Make types export there via `#[ts(export, export_to = "../../ui/src/generated/")]`. Commit the generated files; CI fails if `git diff --exit-code ui/src/generated` is dirty after tests.
- [ ] **Step 6: Document each type in `docs/architecture.md`** (one line per type). Commit `feat(contracts): add shared types with TS generation`.

### Task 3: Tauri shell with tray and typed IPC (Owner: A; ~12h; depends on 1, 2)

**Files:**
- Create: `src-tauri/{Cargo.toml,tauri.conf.json,src/main.rs,src/commands.rs,src/tray.rs}`
- Test: `src-tauri/tests/ping.rs`

**Interfaces:**
- Consumes: `contracts::{ActionResult, AssistantEvent}`.
- Produces: Tauri commands `ping() -> String` (returns `"pong"`; removed in Task 9), later `submit_command(text: String) -> ActionResult` and `cancel() -> ()`; event name constant `pub const EVENT_NAME: &str = "assistant://event"` carrying `AssistantEvent`.

- [ ] **Step 1: Write the failing test `ping_returns_pong`** calling `commands::ping()` directly, asserting `"pong"`.
- [ ] **Step 2: Run** `cargo test -p aurion-app` — expect FAIL.
- [ ] **Step 3: Implement** `ping` as a `#[tauri::command]`; scaffold the Tauri 2 app with one window (hidden on close, not quit), and `tray.rs` with a tray icon whose click shows/hides the window and menu items **Show** and **Quit**.
- [ ] **Step 4: Run** `cargo test -p aurion-app` — expect PASS. Then `pnpm -C ui tauri dev` and confirm manually: the window opens, the tray icon appears, clicking it toggles the window, and Quit exits the process.
- [ ] **Step 5: Commit** `feat(shell): tauri window, tray and ping command`.

### Task 4: `core` state machine (Owner: B; ~10h; depends on 2)

**Files:**
- Create: `crates/core/src/state.rs`; re-export in `lib.rs`
- Test: `crates/core/src/state.rs` (unit tests module)

**Interfaces:**
- Consumes: `contracts::AssistantState`.
- Produces:
  - `enum StateInput { StartListening, BeginProcessing, ResponseReady, ActionSucceeded, ActionFailed, Cancel, Reset }`
  - `struct StateMachine` with `fn new() -> Self`, `fn state(&self) -> AssistantState`, `fn handle(&mut self, input: StateInput) -> Result<AssistantState, TransitionError>` (`TransitionError` via `thiserror`; state is unchanged on error).

Transition table to implement:

| From | Input | To |
|---|---|---|
| Idle | StartListening | Listening |
| Idle, Listening | BeginProcessing | Processing |
| Processing | ResponseReady | Speaking |
| Processing | ActionSucceeded | Idle |
| Processing, Speaking | ActionFailed | Error |
| Speaking | ActionSucceeded | Idle |
| any | Cancel | Idle |
| Error | Reset | Idle |
| anything else | any other input | `TransitionError` |

- [ ] **Step 1: Write failing tests** named `idle_to_processing_on_begin`, `processing_to_idle_on_success`, `processing_to_error_on_failure`, `error_resets_to_idle`, `cancel_from_every_state_returns_idle` (loop over all five states), `begin_while_processing_is_rejected_and_state_unchanged`, `cancel_while_idle_is_noop_ok`.
- [ ] **Step 2: Run** `cargo test -p aurion-core` — expect FAIL.
- [ ] **Step 3: Implement** `StateMachine::handle` as a single `match (state, input)` mirroring the table.
- [ ] **Step 4: Run** the tests — expect PASS. Also run `cargo clippy -p aurion-core -- -D warnings`.
- [ ] **Step 5: Commit** `feat(core): assistant state machine with cancel`.

### Task 5: `router` crate (Owner: B; ~10h; depends on 2)

**Files:**
- Create: `crates/router/src/lib.rs`
- Test: `crates/router/tests/parse.rs` (table-driven)

**Interfaces:**
- Consumes: `contracts::Intent`.
- Produces: `pub fn parse(text: &str) -> Intent` — pure, total (never panics).

Supported forms, case-insensitive, extra whitespace ignored, surrounding quotes stripped from paths: `open <app>`, `launch <app>`, `start <app>`, `open folder <path>`, `open the <path> folder`, `open file <path>`, `go to <site>`, `open <site>` when `<site>` contains a dot or is a known alias (resolved later by `safety`), `stop`, `cancel`, `never mind`.

- [ ] **Step 1: Write the failing table test `parses_supported_phrasings`** with at least 15 rows, e.g. `"open notepad" → OpenApp{name:"notepad"}`, `"  OPEN   Notepad "` → same, `"launch calculator"`, `"open folder D:\\work"` → `OpenFolder{path:"D:\\work"}`, `"open folder \"D:\\my files\""` → path without quotes, `"go to youtube"` → `OpenSite{target:"youtube"}`, `"open github.com"` → `OpenSite{target:"github.com"}`, `"cancel"` → `Cancel`, `"stop"` → `Cancel`.
- [ ] **Step 2: Write the failing test `unsupported_input_is_unknown`** for `""`, `"   "`, `"what's the weather"`, a 10,000-character string, and `"打开记事本"`; assert `Intent::Unknown{raw}` and that `raw` is the trimmed input (truncated to 200 chars).
- [ ] **Step 3: Run** `cargo test -p router` — expect FAIL.
- [ ] **Step 4: Implement `parse`** by normalising (trim, collapse whitespace, lowercase for matching only, preserve original casing for paths) then matching prefixes in a fixed order (folder/file forms before the generic app form).
- [ ] **Step 5: Run** the tests — expect PASS. Commit `feat(router): deterministic intent parser`.

### Task 6: `safety` crate — validation (Owner: A; ~10h; depends on 2)

**Files:**
- Create: `crates/safety/src/{lib,config,validate}.rs`
- Test: `crates/safety/tests/validate.rs`

**Interfaces:**
- Consumes: `contracts::{Intent, Action}`.
- Produces:
  - `struct SafetyConfig { apps: HashMap<String, PathBuf>, sites: HashMap<String, String> }` with `SafetyConfig::default_windows()` (notepad, calculator → full System32 paths; github, youtube, google → https URLs).
  - `enum SafetyError { UnknownApp(String), UnknownSite(String), BadPath(String), BlockedExtension(String), BadUrl(String), Unsupported }` (`thiserror`, human-readable messages).
  - `pub fn validate(intent: &Intent, cfg: &SafetyConfig) -> Result<Action, SafetyError>` — `Cancel` and `Unknown` return `Unsupported`.

Rules: app names resolve only through `cfg.apps` (lowercased key); site targets resolve through `cfg.sites`, else a bare host like `github.com` becomes `https://github.com`; URLs must be http/https with a plain host and no `@`, no whitespace; paths must be absolute, canonicalised, and existing; UNC paths (`\\...`) rejected; folders must be directories; files with extensions in `exe, bat, cmd, com, ps1, vbs, js, msi, scr, lnk` rejected.

- [ ] **Step 1: Write failing tests**, named: `known_app_resolves_to_launch_action`, `unknown_app_is_rejected`, `site_alias_resolves_to_https_url`, `bare_domain_becomes_https`, `rejects_javascript_file_and_data_urls`, `rejects_userinfo_url_trick` (`https://github.com@evil.com`), `uppercase_scheme_is_accepted_as_https`, `rejects_executable_and_script_files` (one case per blocked extension, using temp files), `existing_folder_is_allowed`, `nonexistent_folder_is_rejected_with_message`, `relative_and_dotdot_paths_rejected`, `unc_path_rejected`, `quoted_and_trailing_space_path_is_trimmed`, `cancel_and_unknown_are_unsupported`.
- [ ] **Step 2: Run** `cargo test -p safety` — expect FAIL.
- [ ] **Step 3: Implement `validate`**, one private function per intent kind (`resolve_app`, `resolve_site`, `resolve_folder`, `resolve_file`) in `validate.rs`.
- [ ] **Step 4: Run** the tests — expect PASS. Commit `feat(safety): validate intents into actions`.

### Task 7: `actions` crate — launcher (Owner: A; ~8h; depends on 2)

**Files:**
- Create: `crates/actions/src/{lib,adapter,windows}.rs`
- Test: `crates/actions/tests/execute.rs`

**Interfaces:**
- Consumes: `contracts::{Action, ActionResult}`.
- Produces:
  - `trait OsAdapter { fn launch(&self, exe: &Path) -> io::Result<()>; fn open_path(&self, p: &Path) -> io::Result<()>; fn open_url(&self, url: &str) -> io::Result<()>; }`
  - `pub fn execute(action: &Action, os: &dyn OsAdapter) -> ActionResult`
  - `struct WindowsAdapter` implementing `OsAdapter` (`launch` uses `std::process::Command::new(exe)` with no arguments and no shell; `open_path` and `open_url` use the `open` crate).
  - Test-only `struct MockOs` that records calls and can be told to fail.

- [ ] **Step 1: Write failing tests** `execute_launch_calls_adapter_and_reports_ok`, `execute_open_url_calls_adapter`, `adapter_error_becomes_failed_result_with_reason` (mock returns `io::ErrorKind::NotFound`; assert `ActionResult::Failed` whose reason contains "not found").
- [ ] **Step 2: Run** `cargo test -p actions` — expect FAIL.
- [ ] **Step 3: Implement `execute`** as a match on `Action` mapping `io::Error` to `Failed { reason }`; implement `WindowsAdapter`.
- [ ] **Step 4: Run** the tests — expect PASS. Manual check: a one-off `cargo run --example smoke` that launches Notepad via `WindowsAdapter` shows the real window (delete the example afterwards or keep it under `examples/`).
- [ ] **Step 5: Commit** `feat(actions): os adapter and execute`.

### Task 8: Panel UI (Owner: C; ~12h; depends on 2; uses mocked events)

**Files:**
- Create: `ui/src/{App.tsx,components/StateBadge.tsx,components/CommandInput.tsx,components/ResultView.tsx,hooks/useAssistant.ts}`, `ui/src/tauriApi.ts`
- Test: `ui/src/components/*.test.tsx`

**Interfaces:**
- Consumes: generated `AssistantState`, `ActionResult` from `ui/src/generated/`.
- Produces: `tauriApi.ts` exporting `submitCommand(text: string): Promise<ActionResult>`, `cancel(): Promise<void>`, `onAssistantEvent(cb: (e: AssistantEvent) => void): Promise<() => void>` (thin wrappers over `invoke`/`listen`, replaced by a mock in tests); `useAssistant(): { state, lastResult, submit, cancel }`.

- [ ] **Step 1: Write failing tests** `StateBadge shows label for each of the five states`, `CommandInput submits trimmed text on Enter and clears the box`, `CommandInput ignores empty submissions`, `CommandInput is disabled while state is Processing`, `Cancel button calls cancel and is visible only when not Idle`, `ResultView shows failure reason in an error style and success message otherwise`.
- [ ] **Step 2: Run** `pnpm -C ui test` — expect FAIL.
- [ ] **Step 3: Implement the components and hook**; state badge uses text plus colour (not colour alone); the input is focusable via keyboard with visible focus style.
- [ ] **Step 4: Run** `pnpm -C ui test` and `pnpm -C ui lint` — expect PASS. Take a screenshot of the panel in each state for the README.
- [ ] **Step 5: Commit** `feat(ui): command panel with state and cancel`.

### Task 9: Pipeline, audit log and end-to-end wiring (Owner: A, with B and C pairing; ~10h; depends on 3–8)

**Files:**
- Create: `crates/core/src/pipeline.rs`, `crates/safety/src/audit.rs`
- Modify: `src-tauri/src/{main,commands}.rs` (replace `ping`), `ui/src/tauriApi.ts` (use real invoke)
- Test: `crates/core/tests/pipeline.rs`, `crates/safety/tests/audit.rs`, `ui/e2e/open-github.spec.ts`

**Interfaces:**
- Consumes: `router::parse`, `safety::{validate, SafetyConfig}`, `actions::{execute, OsAdapter}`, `core::StateMachine`.
- Produces:
  - `struct AuditEntry { timestamp: String, input: String, intent: Intent, outcome: ActionResult }` and `struct AuditLog` with `fn new(path: PathBuf) -> Self`, `fn record(&self, e: &AuditEntry) -> io::Result<()>` appending one JSON line per entry.
  - `struct Assistant { /* state machine, config, os, audit, event sink */ }` with `fn new(cfg: SafetyConfig, os: Box<dyn OsAdapter + Send + Sync>, audit: AuditLog, emit: Box<dyn Fn(AssistantEvent) + Send + Sync>) -> Self`, `fn submit(&mut self, text: &str) -> ActionResult`, `fn cancel(&mut self)`. It emits `CommandReceived`, `StateChanged` and `Finished` events in that order.
  - Tauri commands `submit_command(text: String) -> ActionResult` and `cancel() -> ()`, which forward events on `EVENT_NAME`.

- [ ] **Step 1: Write failing tests** `submit_open_notepad_launches_and_returns_ok_and_ends_idle`, `submit_unknown_text_returns_failed_not_understood_and_ends_in_error_then_idle` (uses `Intent::Unknown`), `os_failure_returns_failed_and_state_error` (mock fails), `submit_while_processing_is_rejected`, `cancel_while_idle_is_noop`, `events_are_emitted_in_order`, and for audit `record_appends_one_json_line_per_entry` plus `audit_write_failure_does_not_hide_action_result`.
- [ ] **Step 2: Run** `cargo test -p aurion-core -p safety` — expect FAIL.
- [ ] **Step 3: Implement `Assistant::submit`** as: begin processing → `router::parse` → `safety::validate` (map `SafetyError` to `Failed`) → `actions::execute` → audit record → state `Idle` or `Error`, then emit events. The audit file lives under the app data dir (`%APPDATA%\aurion\audit.jsonl`).
- [ ] **Step 4: Run** the tests — expect PASS.
- [ ] **Step 5: Wire Tauri commands** to a single shared `Assistant` behind a mutex and remove `ping`. Add Playwright (or Tauri WebDriver) test `typing_open_github_reports_success` using the mock adapter via an env flag `AURION_MOCK_OS=1`.
- [ ] **Step 6: Manual acceptance** on a real machine: type `open github` (browser opens), `open notepad` (Notepad opens), `open folder D:\destop_buddy` (Explorer opens), `open file C:\Windows\notepad.exe` (rejected with a clear message), `javascript:alert(1)` (rejected); each appears in `audit.jsonl`.
- [ ] **Step 7: Commit** `feat: wire end-to-end pipeline with audit log`.

### Task 10: Docs (Owner: C; ~6h; depends on 1)

**Files:**
- Create/Modify: `README.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `docs/architecture.md`, `docs/adr/0001-tauri-rust.md`, `LICENSE`, `CHANGELOG.md`

- [ ] **Step 1: Write the README** with what AURION is, setup steps from Task 1, how to run and test, and the screenshot from Task 8.
- [ ] **Step 2: Write `CONTRIBUTING.md`** with the branching, PR and commit rules from Global Constraints.
- [ ] **Step 3: Write ADR-0001** (context, decision, consequences) recording why Tauri + Rust was chosen over Electron.
- [ ] **Step 4: Verify** a teammate who did not write the docs sets up and runs the app using only the README. Commit `docs: readme, contributing and adr-0001`.

---

## Milestone 1 Done When

All ten tasks pass their steps, CI is green on `main`, the Task 9 manual acceptance list passes on every member's machine, and each member has reviewed at least one PR in a module they do not own.

## Self-Review Notes

- **Spec coverage:** Milestone 1 table rows 1–9 map to Tasks 1–10 (spec row 6 split into Tasks 6 and 7 so safety and launcher can be reviewed separately).
- **Calls made by me:** `OpenFile` intent added to cover "open files" from the V1 requirements; the `Assistant` pipeline lives in the `core` crate (the spec lists only the event bus and state machine for `core`, so this widens it slightly); audit log lives under `%APPDATA%`; the settings file is deferred to the Weeks 4–5 plan (defaults only here).
- **Later plans needed:** Milestone 2 (UI settings, shortcut, allowlist config), Milestone 3 (voice), Milestone 4 (LLM), Milestone 5 (VS Code, visualizer, release).
