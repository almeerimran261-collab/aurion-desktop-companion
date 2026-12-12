# Milo island window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace Milo's boxy main window with a small borderless frosted-glass "island" that appears only when summoned, and move Settings to its own normal window.

**Architecture:** The existing `main` window becomes the island (borderless, transparent, always on top, no taskbar button, sized to its content, placed top-centre on the pointer's screen). A second window `settings` holds today's settings screen. The same React bundle serves both; `main.tsx` picks the view from the window label. The Rust backend, safety rules, state machine and assistant events do not change.

**Tech Stack:** Tauri 2 (Rust), React 19 + TypeScript, vitest + Testing Library, ts-rs generated types (untouched).

**Spec:** `docs/superpowers/specs/2026-12-12-island-window-design.md` (section 5 is binding; 5.4a to 5.4c settle the two-window, focus, warning and long-answer questions). Builds on `docs/superpowers/specs/2026-12-08-easier-commands-design.md`.

## Global Constraints

- Windows only. Run the app with `cd D:\destop_buddy` then `pnpm.cmd -C ui tauri dev`. Use `pnpm.cmd`, never `pnpm`.
- Link error 1102 means out of memory: run Rust tests as `cargo test --workspace -j 2`.
- Source files use CRLF line endings except `ui/src/generated/**` (LF). After `cargo fmt`, check no edited file flipped to LF.
- Shortcuts unchanged: `Ctrl+Alt+A` summon, hold `Ctrl+Alt+V` talk. **No new global keys.**
- The island window keeps the label `main`. Every hide goes through `window::hide_main`. Do not call `window.hide()` elsewhere.
- The microphone must never run behind an island nobody can see; a question must never wait where nobody can see it.
- Question rules unchanged: buttons only, No focused, 60 s, the full detail never shortened, held Enter ignored.
- Answer text from the cloud is untrusted: plain text only, labelled "From the cloud model (Groq)".
- Only the UI changes settings. The model must never be given `save_settings`.
- Island width is fixed at 400 logical pixels; height follows content, capped at 60 percent of the work-area height; top gap 12 logical pixels; Done result hides after 4 seconds.
- A change must keep `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm.cmd -C ui lint`, `typecheck` and `test` green.
- Commit messages end with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.

## Review Focus

1. A question, answer, failure or microphone indicator showing while the island loses focus or the 4 s timer fires: it must not hide (UI tests in Task 6).
2. Closing or hiding the Settings window must not stop the microphone or drop a question (scoping test in Task 1, wiring in Task 2).
3. A second monitor to the left or above the primary one (negative coordinates) and a high-DPI screen: position stays top-centre of that screen (Task 1 tests).
4. A very long answer or a long question detail: height capped at 60 percent, inner scroll, Yes and No still visible (Tasks 1 and 5).
5. The island shown but never given focus by Windows: still usable by mouse (Cancel button), not hidden by blur it never had focus for (Task 6).

---

### Task 1: Placement and scoping helpers (pure Rust)

**Files:**
- Create: `src-tauri/src/island.rs` (declare `pub mod island;` in `src-tauri/src/lib.rs`)
- Modify: `src-tauri/src/window.rs` (add `is_island_label`)
- Test: unit tests inside both files

**Interfaces:**
- Produces, in `island.rs`:
  - `pub struct Rect { pub x: i32, pub y: i32, pub width: u32, pub height: u32 }` (physical pixels; `Clone, Copy, Debug, PartialEq`)
  - `pub const WIDTH: f64 = 400.0; pub const TOP_GAP: f64 = 12.0; pub const MIN_HEIGHT: f64 = 48.0; pub const MAX_HEIGHT_PERCENT: u32 = 60;` (logical pixels, except the percent)
  - `pub fn monitor_index_for_pointer(pointer: (i32, i32), monitors: &[Rect]) -> usize` (the monitor containing the pointer; if none contains it, the nearest by distance to its centre; `0` when the slice is empty is never used, callers check emptiness first)
  - `pub fn island_position(work_area: Rect, window_width: u32, gap: u32) -> (i32, i32)` (horizontally centred in `work_area`, `gap` below its top)
  - `pub fn clamp_height(requested: f64, work_area_height: u32, scale: f64) -> f64` (logical height: at least `MIN_HEIGHT`, at most `MAX_HEIGHT_PERCENT` percent of `work_area_height / scale`; a NaN or negative request gives `MIN_HEIGHT`)
- In `window.rs`: `pub fn is_island_label(label: &str) -> bool` (true only for `"main"`).

- [ ] **Step 1: Write failing tests** in `island.rs` `mod tests`: `pointer_on_second_monitor_picks_it` (monitors `{0,0,1920,1080}` and `{1920,0,1920,1080}`, pointer `(2500,100)` gives 1); `pointer_on_monitor_left_of_primary_with_negative_origin` (monitor `{-1920,0,1920,1080}`, pointer `(-5,10)` gives that index); `pointer_outside_all_monitors_picks_nearest`; `island_is_centred_with_gap` (work area `{0,0,1920,1040}`, width 400, gap 12 gives `(760,12)`); `island_position_respects_work_area_origin` (work area `{-1920,40,1920,1040}` gives `(-1160,52)`); `clamp_height_caps_at_sixty_percent` (request 5000, work height 1000, scale 1.0 gives 600.0); `clamp_height_scales_for_high_dpi` (work height 2000, scale 2.0 gives 600.0); `clamp_height_has_a_floor` (request 10 gives `MIN_HEIGHT`); `clamp_height_rejects_nan_and_negative`. In `window.rs`: `only_the_main_label_is_the_island` (`"main"` true; `"settings"`, `""`, `"Main"` false).
- [ ] **Step 2:** Run `cargo test -p milo-app island window -j 2` (use the real package name from `src-tauri/Cargo.toml`); expect compile failure or failures.
- [ ] **Step 3:** Implement the signatures above. Pure functions only, no Tauri types.
- [ ] **Step 4:** Run the same command; expect all pass. Run `cargo fmt --all` and restore CRLF if flipped.
- [ ] **Step 5:** Commit `feat(app): placement and scoping helpers for the island window`.

---

### Task 2: The main window becomes the island

**Files:**
- Modify: `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/shortcut.rs`, `src-tauri/src/tray.rs`, `src-tauri/src/window.rs`, `src-tauri/src/island.rs` (glue only)

**Interfaces:**
- Consumes: Task 1 helpers.
- Produces:
  - `island::place(app: &AppHandle)` (moves the `main` window to the top centre of the work area of the monitor holding the pointer; falls back to the primary monitor; uses `Monitor::work_area()` if the Tauri version has it, otherwise the monitor rectangle)
  - `island::show(app: &AppHandle)` (place, unminimize, show, best-effort `set_focus`; the single path used by summon, push-to-talk and the tray)
  - Tauri command `resize_island(app: AppHandle, height: f64)` (clamps with `clamp_height`, sets the window's inner size to `WIDTH` by the clamped height in logical pixels, then re-places it; no-op if the window is hidden)
  - `pub const CHAT_CLEARED_EVENT: &str = "milo://chat-cleared"` in `commands.rs`, emitted by `clear_chat`

- [ ] **Step 1: Configure the window.** In `tauri.conf.json` the `main` window becomes: `width 400`, `height 64`, `decorations false`, `transparent true`, `alwaysOnTop true`, `skipTaskbar true`, `resizable false`, `visible false`, `shadow false`, `focus true`, keep `label` and `title`. This also removes the window flash at login noted in the open items.
- [ ] **Step 2: Route every show through `island::show`.** Replace the bodies of `show_window` in `lib.rs`, `show_window` in `tray.rs` and the show branch of `summon_or_hide` in `shortcut.rs` so each calls `island::show` (keep the `FOCUS_EVENT` emit in `summon_or_hide`). Keep `summon_or_hide`'s rule: visible and focused toggles hide; visible but unfocused brings it to front. On a normal launch (no `--hidden` flag) call `island::show` once at the end of `setup`; an autostart launch stays hidden. **(Plan's call: the user launching Milo counts as summoning it; nothing else appears at start.)**
- [ ] **Step 3: Scope window events.** In `on_window_event`, return at once unless `window::is_island_label(window.label())`, so only the island's close, minimize and resize reach `hide_main` and `minimized`.
- [ ] **Step 4: Test the pure part, check the glue by build.** Give `island.rs` a private `fn target(pointer: (i32, i32), work_areas: &[Rect], window_width: u32, gap: u32) -> (i32, i32)` that `place` calls (it uses `monitor_index_for_pointer` then `island_position`). Test it first: `target_uses_the_monitor_under_the_pointer` (pointer on a monitor with origin `-1920`, expects an x inside that monitor) and `target_for_a_single_monitor_matches_island_position`. The Tauri glue in `place` and `show` is checked by the build here and by hand later.
- [ ] **Step 5:** Register `resize_island` in `generate_handler!`. Make `clear_chat` also `app.emit(CHAT_CLEARED_EVENT, ())` (log, never fail, on emit error).
- [ ] **Step 6:** Run `cargo test --workspace -j 2`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build -p <app package> -j 2`. Expected: green. Do not launch the app (a person tries it by hand).
- [ ] **Step 7:** Commit `feat(app): the main window is a borderless island placed on the pointer's screen`.

---

### Task 3: The Settings window, tray item and command permissions

**Files:**
- Modify: `src-tauri/src/lib.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/tray.rs`, `src-tauri/build.rs`
- Create: `src-tauri/capabilities/settings.json`; modify `src-tauri/capabilities/default.json`

**Interfaces:**
- Produces: Tauri command `open_settings(app: AppHandle)` (creates the window `settings` if missing, otherwise unminimizes, shows and focuses it); `pub fn open_settings_window(app: &AppHandle)` in `commands.rs` used by the command and the tray.
- Settings window: label `settings`, title `Milo Settings`, `WebviewUrl::App("index.html".into())`, 480 by 680, resizable, centred, not always on top, in the taskbar.

- [ ] **Step 1: Write the failing test** `settings_window_options_are_a_normal_window` for a small pure function `fn settings_window_spec() -> WindowSpec { label, title, width, height }` returning exactly the values above (no Tauri types), asserting label `"settings"`, not the island label.
- [ ] **Step 2:** Implement `open_settings_window` building the window from that spec with `WebviewWindowBuilder`; closing it uses Tauri's default (destroys it), and `open_settings_window` recreates it next time. Add a tray menu item "Settings" (id `settings`) between Show and Quit calling it.
- [ ] **Step 3: Restrict commands per window, as far as Tauri allows.** In `build.rs` use `tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[...]))` listing every command in `generate_handler!`. Create permissions with the generated `allow-<command>` names. `default.json` (windows `["main"]`): `core:default` plus `allow-submit-command`, `allow-cancel`, `allow-answer-confirmation`, `allow-clear-chat`, `allow-get-settings`, `allow-hide-window`, `allow-resize-island`, `allow-open-settings`. `settings.json` (windows `["settings"]`): `core:default` plus `allow-get-settings`, `allow-save-settings`, `allow-has-api-key`, `allow-set-api-key`, `allow-delete-api-key`, `allow-clear-chat`. If the app-manifest route cannot be made to build, stop and report instead of widening the island's permissions: the island must not be able to call `save_settings`, `set_api_key` or `delete_api_key`.
- [ ] **Step 4:** Run `cargo test --workspace -j 2`, clippy `-D warnings`, `cargo build -j 2`. Expected green.
- [ ] **Step 5:** Commit `feat(app): settings open in their own window; the island cannot change settings`.

---

### Task 4: UI plumbing and the island's mode logic

**Files:**
- Modify: `ui/src/tauriApi.ts`, `ui/src/main.tsx`
- Create: `ui/src/island/mode.ts`, `ui/src/island/mode.test.ts`, `ui/src/SettingsApp.tsx`, `ui/src/SettingsApp.test.tsx`

**Interfaces:**
- Produces in `tauriApi.ts`: `export const CHAT_CLEARED_EVENT = "milo://chat-cleared"` (must match `commands.rs`), `resizeIsland(height: number): Promise<void>` (invoke `resize_island`), `openSettings(): Promise<void>` (invoke `open_settings`), `onChatCleared(cb: () => void): Promise<() => void>`.
- Produces in `mode.ts`: `export type IslandMode = "typing" | "listening" | "working" | "speaking" | "done" | "failed" | "question" | "answer"`; `export function islandMode(input: { state: AssistantState; result: ActionResult | null; pending: Confirmation | null; warning: string | null }): IslandMode`; `export function isIdle(mode: IslandMode): boolean` (true for `typing` and `done`).
- `SettingsApp` renders `<main className="panel settings-window"><SettingsView onClose={closeWindow} /></main>` where closing calls `getCurrentWindow().close()`; it subscribes to no assistant events.

Mode rules, in priority order: `pending` set (state `Confirming`) gives `question`; state `Listening` gives `listening`; `Processing` gives `working`; `Speaking` gives `speaking`; result `Failed` or a non-null `warning` gives `failed`; result `Answer` gives `answer`; any other result gives `done`; else `typing`.

- [ ] **Step 1: Write failing tests** `mode.test.ts`: `a_question_wins_over_everything`; `listening_beats_a_failed_result` (so the mic indicator is never hidden by an old failure); one test per remaining mode; `a_warning_shows_as_failed_when_nothing_else_is_going_on`; `idle_means_typing_or_done_only`. `SettingsApp.test.tsx`: `settings_window_shows_the_settings_screen` (mock `api.getSettings`) and `settings_window_does_not_subscribe_to_assistant_events` (assert `onAssistantEvent` is never called).
- [ ] **Step 2:** Run `pnpm.cmd -C ui test`; expect failures.
- [ ] **Step 3:** Implement. `main.tsx`: `getCurrentWindow().label === "settings"` renders `SettingsApp`, otherwise `Island` (created in Task 5; until then keep rendering the existing `App`). Add `class="island"` to `document.documentElement` for the island so CSS can make its background transparent.
- [ ] **Step 4:** Run `pnpm.cmd -C ui test`, `lint`, `typecheck`; expect green.
- [ ] **Step 5:** Commit `feat(ui): window routing and the island's mode rules`.

---

### Task 5: The island's look and states

**Files:**
- Create: `ui/src/island/Island.tsx`, `ui/src/island/Island.test.tsx`
- Modify: `ui/src/styles.css`, `ui/src/main.tsx`, `ui/src/components/ResultView.tsx` (answer card only if needed), delete `ui/src/App.tsx` and move or delete its tests

**Interfaces:**
- Consumes: `useAssistant()` (unchanged), `islandMode`, existing `CommandInput`, `CancelButton`, `MicIndicator`, `ConfirmView`, `ResultView`, `StateBadge` (the badge is no longer shown; keep the component if other tests use it, else remove it and its test).
- Produces: `export function Island()` with a root element `<main className="island-root" data-mode={mode}>` and a ⚙ button named "Settings" calling `api.openSettings()`.

Rendered per mode (spec 5.2): `typing`: command box plus ⚙; `listening`: microphone indicator (existing text "Microphone is on. Release the key to send.") plus Cancel; `working`: "Working…" plus Cancel; `speaking`: quiet "Speaking…" plus Cancel; `done`: the result message; `failed`: the reason (role alert) or the warning; `question`: `ConfirmView` unchanged; `answer`: the answer card with source label, text and Clear chat.

Style: an always-light glass tint (`rgba(255,255,255,0.88)`, 1px white edge, soft shadow, dark text `#16181d`; the spec's "text follows Windows setting" is reconciled here: the tint never darkens, so text stays dark in both schemes); pill radius for single-line modes, 24px card radius otherwise; `html.island body { background: transparent }`; the question and answer areas get `max-height: calc(60vh - 80px)` with `overflow: auto` while the Yes/No row is `position: sticky; bottom: 0` so it stays visible; transitions of 150 ms switched off under `@media (prefers-reduced-motion: reduce)`. The window never shows a margin around the island root.

- [ ] **Step 1: Write failing tests** (`Island.test.tsx`, mocking `tauriApi` the way `App.test.tsx` does today): `typing_shows_the_command_box_and_settings_button`; `settings_button_opens_the_settings_window`; `listening_shows_the_microphone_indicator_and_cancel`; `a_question_shows_full_detail_with_no_focused` (long detail string appears unshortened; `No` has focus); `an_answer_is_labelled_and_plain_text` (markup in the text is not rendered as HTML); `failed_result_is_an_alert`; `speaking_and_working_offer_cancel`; `data_mode_matches_state` for each mode.
- [ ] **Step 2:** Run tests; expect failures.
- [ ] **Step 3:** Implement `Island.tsx` with the hook, the styles and `main.tsx` switch to `Island`. Port the `App.test.tsx` cases that still apply (question shown, cancel, result shown, clear chat) into `Island.test.tsx`; drop those about Settings inside the main panel.
- [ ] **Step 4:** Run `pnpm.cmd -C ui test`, `lint`, `typecheck`, `build`; expect green.
- [ ] **Step 5:** Commit `feat(ui): the frosted-glass island and its states`.

---

### Task 6: Island behaviour: timers, focus, size, warning

**Files:**
- Create: `ui/src/island/useIslandLifecycle.ts`, `ui/src/island/useIslandLifecycle.test.tsx`
- Modify: `ui/src/island/Island.tsx`, `ui/src/island/Island.test.tsx`

**Interfaces:**
- Consumes: `islandMode`, `isIdle`, `api.hideWindow`, `api.resizeIsland`, `api.onChatCleared`, `api.getSettings`.
- Produces: `useIslandLifecycle(input: { mode: IslandMode; cancel: () => Promise<void>; forgetAnswer: () => void; rootRef: RefObject<HTMLElement | null> }): void` implementing the behaviour below, plus warning handling in `Island`.

Behaviour (spec 5.3, 5.4a to 5.4c):
- `done` hides via `api.hideWindow()` after 4000 ms; any other mode cancels the timer; a new command also does.
- DOM `blur` on `window` hides only when the island is idle and has received a `focus` since it was last shown (`hadFocus`); `hadFocus` resets on hide. Never hides in `listening`, `working`, `speaking`, `question`, `answer`, `failed`.
- `Escape` (document keydown): in `listening`, `working`, `speaking` or `question` call `cancel()`; otherwise call `api.hideWindow()` (same as today's `App`).
- A `ResizeObserver` on `rootRef` reports `api.resizeIsland(Math.ceil(height))` whenever the content height changes (skip repeated equal heights).
- `api.onChatCleared` calls `forgetAnswer()`.
- Start-up warning: `Island` reads `api.getSettings()` once, keeps `warning`, passes it to `islandMode`, and clears it when a command is submitted, Escape is pressed, or the island hides itself.

- [ ] **Step 1: Write failing tests** with fake timers: `done_hides_after_four_seconds`; `done_does_not_hide_at_three_seconds`; `a_new_mode_cancels_the_done_timer`; `blur_hides_an_idle_island_that_had_focus`; `blur_never_hides_an_island_that_never_had_focus`; `blur_does_not_hide_during_a_question` ; `blur_does_not_hide_while_listening`; `blur_does_not_hide_an_answer_or_a_failure`; `timer_does_not_hide_a_question_even_if_done_was_pending` (mode changes from `done` to `question` at 3 s, nothing hides at 4 s); `escape_cancels_while_working_and_hides_when_idle`; `height_changes_are_reported_once_each` (stub `ResizeObserver`); `a_startup_warning_shows_once_and_clears_on_escape`; `chat_cleared_event_drops_the_answer`.
- [ ] **Step 2:** Run tests; expect failures.
- [ ] **Step 3:** Implement the hook and wire it into `Island`; `Island` passes `cancel` and `forgetAnswer` from `useAssistant`, and keeps focusing the command box on `focusSignal` as today.
- [ ] **Step 4:** Run `pnpm.cmd -C ui test`, `lint`, `typecheck`, `build`; expect green.
- [ ] **Step 5:** Commit `feat(ui): island timers, focus rules, size reporting and start-up warning`.

---

### Task 7: Documents and the hand-check list

**Files:**
- Modify: `README.md`, `docs/architecture.md`, `CHANGELOG.md` (follow what each file already does for headings), `docs/superpowers/specs/2026-12-12-island-window-design.md` (status line: implemented, awaiting hand check)

- [ ] **Step 1:** README: describe the island (summoned only; where it appears; Esc; Settings in its own window; tray menu Settings), replace screenshots mentions with "screenshots to be retaken", and add the spec's section 7 manual checks as a checklist. Architecture notes: two windows, capability split, `main` label kept, `is_island_label` scoping, `resize_island`. CHANGELOG: entry for the new window and the Settings move.
- [ ] **Step 2:** Run the whole check list: `cargo test --workspace -j 2`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm.cmd -C ui lint`, `typecheck`, `test`, `build`. Expected all green; the implementer reports counts. Do not launch the app.
- [ ] **Step 3:** Commit `docs: describe the island window and its hand checks`.
