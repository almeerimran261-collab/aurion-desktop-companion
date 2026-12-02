# AURION — Design Document (v0.1, for approval)

Date: 2026-12-02 · Status: **Draft awaiting team approval — no code is written until approved**

## 1. Intent and why

AURION is a personal AI desktop companion for Windows. Primary purpose: **daily personal use by the three of us**. Secondary: strong portfolio project for job applications. Course grading is not a driver.

Because it is for real daily use, **reliability beats feature count**: a command that works every time is worth more than an impressive feature that works sometimes. The assistant must never claim an action succeeded when it failed.

## 2. Team and constraints (from the team)

- Three developers, comfortable with programming, ML and GitHub. **No Rust experience; the team chose to learn Rust on this project** (decision is final — do not revisit).
- Windows 11 only. 16 GB DDR5 RAM per laptop, no discrete GPU. Project lives on `D:\destop_buddy`.
- Free-tier cloud LLM APIs are acceptable. Local Ollama is optional (CPU-only, small models).
- Deadline: none fixed; **hard ceiling of ~3 months**. Assumed ~10 h/week each (**to be confirmed**; if ~5–6 h, the realistic estimate becomes ~20 weeks and scope drops to Scope B).

## 3. Goals, non-goals, anti-goals

**Goals (Scope B+, ~12 weeks):**
1. V1 Desktop Buddy: global shortcut, text + voice commands, open apps/files/folders/sites, spoken replies, state display (Idle/Listening/Processing/Speaking/Error), cancel, configurable apps/commands. Works offline with no LLM.
2. V2-core: LLM provider abstraction + one free-tier cloud adapter, conversational answers, validated tool calling, confirmation/permission layer, VS Code extension that sends selected code for plain-language explanation.
3. V3-lite: a deterministic 2D visualizer (linked list, sorting) with a step player. Stretch.

**Non-goals (after the 3 months):** 3D/VRM avatar, trees/graphs/memory visualizations, wake word, web search, long-term memory, line highlighting in the editor, Ollama adapter (kept possible by the provider trait).

**Anti-goals (a failure even if it "works"):**
- Any path where an LLM output runs a shell command or reaches the OS without validation.
- Hidden mic use or hidden context capture; continuous screen capture.
- Secrets in git; reporting success on a failed action.
- One person being the only one who understands the system.

## 4. Approaches considered

| Approach | Trade-off | Decision |
|---|---|---|
| **Tauri 2 + Rust core + React/TS UI** | Steeper learning curve, but small footprint, memory-safe OS/security code, strong portfolio signal | **Chosen by the team** |
| Electron + TypeScript | Fastest for the team, higher RAM, weaker "systems" story | Rejected by the team |
| Add Python for STT/ML | Easy ML libraries, but ships a Python runtime, large installer, extra process boundary | **Not in the product**; Python allowed only in `tools/` for benchmarks and test-data scripts |

Speech-to-text options: whisper.cpp **sidecar executable** (chosen: avoids a C++/CMake build on Windows) vs `whisper-rs` crate (possible later swap behind the same trait).

Scope options A (V1 only), **B+ (chosen)**, C (all three versions — does not fit in 3 months).

## 5. Architecture

```
React/TS UI  <—— typed Tauri commands & events ——>  Rust backend
  panel · tray · settings · visualizer              core (event bus + state machine)
                                                    ├ input: shortcut · text · voice(STT sidecar)
                                                    ├ router: deterministic text → Intent
                                                    ├ safety: validate Intent → Action, permissions, confirmations, audit log
                                                    ├ actions: launcher (apps/files/folders/URLs)
                                                    ├ output: TTS
                                                    └ (V2) llm providers · tool registry · editor bridge (loopback WS)
VS Code extension (TS) ——authenticated loopback WebSocket——> editor bridge
```

**Principle:** the core (input → router → safety → actions → output) never depends on the LLM, the editor bridge, or the visualizer. If any of those fail or are disabled, basic commands still work.

### Cargo workspace layout (Rust crates)

| Crate | Responsibility | Pure/testable? |
|---|---|---|
| `contracts` | Shared types: `AssistantEvent`, `Intent`, `Action`, `ActionResult`, errors. TS types generated from these (e.g. `ts-rs`) so both sides cannot drift | yes |
| `core` | Event bus, assistant state machine (Idle→Listening→Processing→Speaking→Error, cancel from any state) | yes |
| `router` | Deterministic phrase → `Intent` (open app/folder/site, stop, help) | yes |
| `safety` | Intent→Action validation, path normalization, URL scheme allowlist (http/https only), app allowlist, risk levels, confirmation requirement, audit log | yes |
| `actions` | Windows launcher behind a trait (`OsAdapter`), so tests use a mock | OS adapter mocked |
| `voice` | `SttEngine` / `TtsEngine` traits; whisper sidecar and `tts` crate implementations | traits yes |
| `llm` (V2) | `LlmProvider` trait, cloud adapter, tool registry with JSON-schema validation | yes |
| `src-tauri` | Tauri shell: tray, window, global shortcut, IPC wiring | integration only |

### Key rules
- **Fixed action vocabulary:** only registered action types exist; there is no "run command" action.
- App launching resolves a spoken name through an allowlist (Start Menu shortcuts + user config), never through a raw string passed to the OS.
- Every action returns `ActionResult::{Ok, Failed(reason)}`; the UI and TTS report exactly that.
- Cancel is a global event: stops STT, any in-flight LLM request, and TTS, and returns to Idle.
- Mic and context indicators are always visible while active. API keys live in Windows Credential Manager, never in the repo or config files.
- Text from the editor, files, or the web is **untrusted data**: it is placed in the model prompt as quoted context and can never trigger an action without passing `safety`.

## 6. Technology summary

Rust + Tauri 2, React + TypeScript (Vite), whisper.cpp sidecar, `tts` crate, `reqwest` for HTTP, Windows Credential Manager (`keyring` crate), Vitest + `cargo test`, GitHub Actions CI (`cargo fmt/clippy/test`, `pnpm lint/test`). VS Code extension in TypeScript. Python only in `tools/` for dev scripts.

Prerequisites per machine: Rust (rustup), Visual Studio C++ Build Tools, Node + pnpm. WebView2 ships with Windows 11.

## 7. Work division

| Member | V1 | Later |
|---|---|---|
| **A — Desktop & Systems** | Tauri shell, tray, shortcut, `actions` launcher, `safety`, audit log, packaging | Editor bridge security, permissions UI hooks |
| **B — AI & Voice** | `router`, `core` state machine, `voice` (STT/TTS), cancel handling | `llm` providers, tool calling, coding explainer |
| **C — UI & Visuals** | React panel, state indicators, settings, tray UI | VS Code extension, explanation panel, 2D visualizer |

Shared: code review (every PR gets one reviewer who does not own the module), testing, docs, demo. Each member pairs on one task outside their area per milestone.

## 8. Timeline (Scope B+, assuming 10 h/week each)

| Estimate | Calendar | Person-hours |
|---|---|---|
| Best | ~9 weeks | ~270 |
| **Realistic** | **~12 weeks** | **~360** |
| Conservative | ~16 weeks | ~480 |

| Weeks | Goal |
|---|---|
| 0–1 | Rust ramp-up (Rust Book, Rustlings, parse-command exercise), toolchain, repo, CI, `contracts` |
| 2–3 | Walking skeleton: typed command opens app/folder/site end to end |
| 4–5 | UI, settings, allowlist, cancel, audit log |
| 6–7 | Voice: push-to-talk, whisper sidecar, TTS. **V1 usable.** Checkpoint: cut scope here if behind |
| 8–9 | LLM provider trait, free-tier adapter, conversation, confirmation layer |
| 10 | VS Code extension, explain-selected-code panel |
| 11 | 2D visualizer (linked list, sorting) |
| 12 | Packaging, README, demo video, v1.0 release |

Cut order if behind: visualizer → VS Code extension polish (fallback: paste code) → voice polish (fallback: text only).

## 9. Repository

Name: `aurion-desktop-companion`. License: MIT or Apache-2.0 (team to choose). Protected `main`, feature branches `feature/<area>-<topic>`, PRs with one non-owner review, squash merge, Conventional Commits, Issues + milestones V1/V2/V3, `.gitignore` for `.env`, model files, build output from first commit.

```
apps/ (none)    src-tauri/   ui/   crates/{contracts,core,router,safety,actions,voice,llm}
extensions/vscode/   tools/ (Python dev scripts)   docs/{architecture.md,adr/,roadmap.md,security.md}
.github/{workflows,ISSUE_TEMPLATE,pull_request_template.md}
README.md CONTRIBUTING.md CODE_OF_CONDUCT.md LICENSE CHANGELOG.md
```

## 10. Milestone 1 — Walking Skeleton (weeks 0–3)

Goal: typed text opens an app, a folder, or a website through the real architecture. No voice, no LLM.

| # | Task | Owner | Depends on | Acceptance criteria | Effort | Test |
|---|---|---|---|---|---|---|
| 1 | Toolchain setup guide + repo, workspace, CI (fmt, clippy, test) | A | — | Fresh clone builds on each member's machine; CI green | 8h | CI; teammate follows README cold |
| 2 | `contracts` crate + generated TS types | B (A, C review) | 1 | Types documented; Rust↔TS generation works in CI | 8h | `cargo test`, type-check |
| 3 | Tauri shell with tray, one window, typed IPC | A | 1, 2 | App starts; tray opens the panel; ping command round-trips | 12h | Manual + smoke test |
| 4 | `core` state machine incl. cancel | B | 2 | Every transition tested; cancel from any state → Idle | 10h | `cargo test` (all transitions) |
| 5 | `router` for open app / open folder / open site | B | 2 | 15+ phrasings parse; unknown input yields a clear "not understood" | 10h | Table-driven tests |
| 6 | `safety` + `actions` launcher | A | 2 | Opens Notepad, a folder, a site; rejects `file:`/`javascript:` URLs, bad paths, non-allowlisted apps; failures reported honestly | 16h | Unit tests with mock `OsAdapter` + manual |
| 7 | Panel UI: text box, state indicator, result/error, cancel | C | 2 (mock events) | Shows all five states; keyboard accessible | 12h | Component tests + screenshot |
| 8 | End-to-end wiring + audit log | A, with B and C | 3–7 | "open github" opens the browser, state shown, action logged | 10h | End-to-end test |
| 9 | README draft, CONTRIBUTING, ADR-001 (why Tauri + Rust) | C | 1 | Setup works for a teammate who didn't write it | 6h | Cold-read by a teammate |

Milestone 1 is done when all acceptance criteria pass, CI is green, and every member has reviewed a PR in a module they do not own.

## 11. Open items (team to confirm)

1. Hours per week each (assumed 10).
2. Which free-tier LLM provider (to be checked against current limits when we reach week 8).
3. License choice (MIT vs Apache-2.0).
4. Whether the repo will be public from day one.

## 12. Left to the builder

Exact crate versions, UI component library choice, whisper model size (`base.en` vs `small.en`, decided by measured latency), and file-level layout inside each crate.
