# Milo: the island window (design)

Date: 2026-12-12 · Status: implemented on branch `feature/island-window`, awaiting hand check · Builds on `2026-12-08-easier-commands-design.md`

Items marked **(proposed)** were filled in by the writer and are open to correction. Everything else was decided by the team.

## 1. Intent and why

Milo's window is an ordinary Windows window (420 by 360, title bar, heading, Settings button) that looks like a notes app. The team wants a small, minimal, friendly pill at the top of the screen, like an iPhone's Dynamic Island, that appears when summoned, shows only what matters, and gets out of the way.

## 2. Goals, non-goals, anti-goals

**Goals**
1. A small borderless "island" replaces the main window for typing, listening, results, answers and Yes/No questions.
2. Nothing is on screen until summoned or busy.
3. It looks like frosted glass and stays readable on any background.
4. Settings moves to its own normal window.

**Non-goals:** new voices, a different voice key, moving or resizing the island by hand, a second island on other screens, new commands, any change to what Milo can do or to which actions ask first.

**Anti-goals (a failure even if it looks good)**
- The microphone being on without the island showing the microphone indicator.
- A question waiting where nobody can see it, or a Yes/No that no longer shows the full detail.
- Any part of the island's window that is invisible but still catches clicks meant for other apps.
- Keyboard-only use no longer working.
- Settings becoming reachable by the model. Only the UI changes settings, as today.

## 3. Decisions made by the team

| Question | Decision |
|---|---|
| When is it visible? | **Summoned only.** Nothing on screen at rest. Shown by `Ctrl+Alt+A`, hold-to-talk, or the tray icon |
| Settings | **A separate normal window**, opened from a ⚙ on the island or from the tray menu |
| Look | **Frosted glass** (translucent, light, readable) |
| Must keep | Visible microphone indicator, full detail in Yes/No questions, `Esc` to cancel, keyboard access |

## 4. Approaches considered

**When visible:** A summoned only (chosen); B always-there dot; C peeks when something happens. A matches how Milo works today and never covers other windows.

**Settings:** a separate window (chosen) against growing the island into a settings panel. The panel looks smoother but is much more work and awkward for a long form.

**Look:** black island, frosted glass (chosen), soft card. Black was the closest to the real Dynamic Island; the team preferred glass.

**Glass technique (proposed):** a CSS blur only blurs the island's own window, not the desktop behind it, and Windows' real blur (acrylic) fills a rectangle so a pill would have square corners. Clipping the window to a pill shape is possible but fiddly. So: a **mostly opaque milky tint** (about 85 to 90 percent), soft shadow, thin white edge, dark text. Real blur is an optional extra if it behaves.

## 5. Behaviour

### 5.1 Window
- One borderless, transparent window, always on top, with no taskbar button and no title bar. It keeps the label `main` so everything that hides, shows or checks it keeps working **(proposed)**.
- Placed at the top centre of the screen that holds the mouse pointer, a small gap below the top edge **(proposed)**. Not movable.
- The window is always exactly the size of what is drawn, so no invisible area blocks clicks. When the content grows or shrinks the window is resized to match.
- Light and dark text colours follow the Windows setting **(proposed)**; the glass tint stays light.

### 5.2 States (what is drawn)
```
Summoned    [ Milo ›  type a command…                  ⚙ ]
Listening   [ ● Microphone is on · release to send       ]
Working     [ ◌ Opening…                                 ]
Done        [ ✓ Opened Notepad ]  then shrinks away
Failed      [ ✕ reason ]          stays until Esc or the next command  (proposed)
Question    [ Open this system tool?  Command Prompt     ]
            [                   [ Yes ]  [ No ]          ]
Answer      taller card, "From the cloud model (Groq)", the text, Clear chat
```
- The Yes/No question keeps today's rules: buttons only, No focused, 60 seconds, the full detail shown (never shortened), held Enter ignored.
- The answer text is untrusted and shown as plain text only.
- Speaking is shown quietly (a small "Speaking…").

### 5.3 Appearing and disappearing
- Typing focuses the command box at once. `Enter` sends. `Esc` cancels what is running, otherwise hides.
- A **Done** result hides after about 4 seconds **(proposed)**. The island never hides by timer while a question, an answer, a failure or the microphone indicator is showing.
- Clicking another window hides the island only when it is idle (nothing running, no question, no answer, no failure). Otherwise it stays **(proposed)**.
- Every hide still goes through `window::hide_main`, so the microphone stops and an open question is dropped first, exactly as today.
- Growing and shrinking is animated briefly; the animation is switched off when Windows asks for reduced motion **(proposed)**.

### 5.4 Settings window
- A normal, resizable, titled window (label `settings`) holding today's settings screen unchanged in content.
- Opened by the ⚙ on the island and by a new "Settings" item in the tray menu; only one at a time, and a second request brings it to the front.
- Closing it only closes it; Milo keeps running. It never contains the microphone indicator or questions.
- It needs its own capability entry; the island's capability must not widen **(proposed)**.

### 5.4a Two windows together (proposed, settled after the builder check)
- **Scope:** hiding, minimizing, closing and "seen" apply to `main` (the island) only. The settings window never counts as "seen" for the microphone or for questions, and closing it never stops the microphone or drops a question.
- **Settings opening:** if the island is idle, opening Settings may hide it (it lost focus). If the island is busy (question, answer, failure, microphone) it stays visible beside Settings.
- **Who listens:** only the island subscribes to assistant events. The settings window shows no questions. A question is therefore only ever shown on the island.
- **Clear chat:** the island's answer card keeps its Clear chat button. When chat is cleared from Settings, the island drops any answer it shows (the builder picks the mechanism, for example a small app event).
- **Commands:** the settings window gets the settings commands; the island must not be able to save settings, as far as Tauri's capability system allows.
- **Quit** closes everything. Hiding from the tray or `Esc` affects the island only.

### 5.4b Focus (proposed)
- Showing the island still asks Windows for focus, best effort, as today. If Windows refuses, the island is still shown and counts as summoned, the summon key still toggles it, and a visible **Cancel** button on the island works with the mouse. An island that never had focus is not hidden by losing focus.
- No new global keys are added for `Esc`.
- The builder must confirm by hand that hold-to-talk and the summon key show a focusable island, and tell the team if they cannot.

### 5.4c Warning at start, and long answers (proposed)
- A settings-file or shortcut warning found at start is shown on the island at the next summon as a failure-style line, once, and also stays in Settings.
- The island is at most 60 percent of the work-area height. Beyond that the answer or the question's detail scrolls inside; the Yes and No buttons stay pinned in view and the detail is never shortened.

### 5.5 What does not change
Shortcuts, tray icon and Quit, the state machine, the safety rules, the audit log, and the cloud rules.

## 6. Shape of the code (proposed)

- `tauri.conf.json`: the main window becomes borderless, transparent, always on top, not in the taskbar, not resizable by the user, hidden at start.
- A small Rust helper decides the island's position from the pointer's monitor and the window size (pure function, unit tested), and resizes the window when the UI reports its content height.
- `ui`: `App.tsx` splits into an island view and a settings view; the existing hook `useAssistant` and the components keep their behaviour. Which view loads depends on the window.
- `src-tauri`: a command opens or focuses the settings window; the tray menu gets "Settings".
- Docs: README and architecture notes describe the island; screenshots are retaken.

## 7. Testing and done

- Unit tests (UI): every state in 5.2 renders as drawn; the done timer never hides while a question, answer, failure or microphone indicator is showing; `Esc` behaviour; the question still shows full detail and starts with No focused.
- Unit tests (Rust): position and size helper; hide order unchanged.
- By hand: summon with the shortcut and by voice; type `open notepad`; a Yes/No question; a long Groq answer; failure; click elsewhere when idle and when a question is open; the microphone indicator while listening; two monitors; Windows reduced motion on; Settings opens from the island and the tray; Quit works; the window leaves no invisible click-blocking area.
- Done when those pass, CI is green, and the documents describe the island.

## 8. Left to the builder

The exact sizes, colours, fonts and animation timings; how the window is clipped or resized without flicker; whether real blur is attempted; message wording; the split into pull requests.
