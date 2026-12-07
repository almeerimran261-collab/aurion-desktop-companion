# AURION Milestone 4: Cloud Language Model Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Sentences AURION does not understand can be answered by a cloud model, or turned into one action that runs only after the user confirms it.

**Architecture:** A new `llm` crate holds the provider trait and the Groq adapter. `aurion-core` asks it only when the router cannot handle a sentence, maps the reply to an `Intent`, validates it with `safety`, and holds it in a new `Confirming` state until the UI says Yes.

**Tech Stack:** Rust (workspace), `reqwest` (blocking, rustls), `keyring` (Windows Credential Manager), `dirs` (known folders), Tauri 2, React + TypeScript, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-07-m4-cloud-llm-design.md`

## Global Constraints

- Branch `feature/m4-llm`; Conventional Commits ending `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. Never commit to `main`, never push without being asked.
- Endpoint `https://api.groq.com/openai/v1/chat/completions`; model `openai/gpt-oss-120b`; request timeout 20 s; no automatic retries; no redirects.
- Strict structured output: every field required, `additionalProperties: false`; no streaming, no tools.
- Sentence sent: at most 1,000 characters. History: last 6 exchanges, memory only. Confirmation lifetime: 60 s.
- Cloud use is off by default. With it off, all existing behaviour and tests are unchanged.
- No `Action` is made outside `safety::validate`. No model output runs without the user's confirmation. No shell or "run a command" action.
- The API key is never in the repository, `settings.json`, the audit log, an error message, a log line, or any value returned to the UI.
- `crates/llm` does not depend on `actions`.
- No test calls the real service or touches the real Credential Manager.
- Windows: use `pnpm.cmd`; edit files containing backslashes with the Edit/Write tools, not heredocs; run commands from `D:\destop_buddy`.
- Every task ends green: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; tasks touching `ui/` also `pnpm.cmd -C ui lint`, `typecheck`, `test`.

## Review Focus

1. A suggested value containing control or text-direction characters (for example U+202E) must be refused, not shown in a Yes/No question. (Task 4)
2. A key pasted with spaces or a newline around it is trimmed and works; a key with inner spaces or non-ASCII text is refused with a clear message that does not repeat it. (Task 2)
3. Yes clicked twice, or an old question's id, runs the action at most once. (Task 6)
4. A reply arriving after cancel, while a newer command is running, changes nothing: no state, result, speech or history. (Task 5)
5. An empty or whitespace-only answer is an error message, never a blank box. (Task 1)

---

### Task 1: `llm` crate: types, reply parsing, request body

**Files:** Create `crates/llm/{Cargo.toml,src/lib.rs,src/reply.rs,src/prompt.rs,src/testing.rs}`, `crates/llm/tests/reply.rs`, `crates/llm/tests/prompt.rs`. Dependencies: `serde`, `serde_json`, `thiserror`.

**Interfaces (Produces):**
```rust
pub const MODEL: &str = "openai/gpt-oss-120b";
pub const MAX_SENTENCE_CHARS: usize = 1000;
pub const MAX_HISTORY: usize = 6;
pub const MAX_ANSWER_CHARS: usize = 2000;
pub const MAX_VALUE_CHARS: usize = 2000;
pub struct Exchange { pub user: String, pub reply: String /* model's raw JSON */, pub outcome: &'static str }
pub struct LlmRequest { pub sentence: String, pub history: Vec<Exchange>, pub app_names: Vec<String>, pub site_names: Vec<String> }
pub enum ReplyKind { Answer, OpenApp, OpenSite, OpenFolder, OpenFile }
pub struct LlmReply { pub kind: ReplyKind, pub value: String, pub raw: String }
pub enum LlmError { Offline, BadKey, RateLimited, Server(u16), Timeout, BadReply }
pub trait LlmProvider: Send + Sync {
    fn ready(&self) -> bool;                      // a key is saved
    fn ask(&self, request: &LlmRequest) -> Result<LlmReply, LlmError>;
}
pub fn parse_reply(content: &str) -> Result<LlmReply, LlmError>;
pub fn request_body(request: &LlmRequest) -> serde_json::Value;
// testing.rs
pub struct FakeProvider; // FakeProvider::new(Vec<Result<LlmReply, LlmError>>), ::gated(..) -> (Self, Gate), .requests() -> Vec<LlmRequest>, .set_ready(bool)
pub fn reply(kind: ReplyKind, value: &str) -> LlmReply;
```
`LlmError` display strings, exactly:
`Offline` "I couldn't reach Groq. Check your internet connection." · `BadKey` "Groq rejected the API key. Check it in Settings." · `RateLimited` "Groq's free limit is used up for now. Try again later." · `Server(n)` "Groq had a problem (error {n}). Try again later." · `Timeout` "Groq took too long to answer." · `BadReply` "Groq sent a reply I couldn't use."

`FakeProvider::gated` follows the gated fakes in `crates/voice/src/testing.rs`: `ask` blocks until the test releases the gate.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn parses_each_kind() {
    for (name, kind) in [("answer", ReplyKind::Answer), ("open_app", ReplyKind::OpenApp), ("open_site", ReplyKind::OpenSite), ("open_folder", ReplyKind::OpenFolder), ("open_file", ReplyKind::OpenFile)] {
        let content = format!(r#"{{"kind":"{name}","value":"x"}}"#);
        let reply = parse_reply(&content).unwrap();
        assert_eq!((reply.kind, reply.value.as_str(), reply.raw.as_str()), (kind, "x", content.as_str()));
    }
}

#[test]
fn rejects_anything_else() {
    for bad in ["", "hello", "{}", r#"{"kind":"run","value":"x"}"#, r#"{"kind":"answer"}"#,
        r#"{"kind":"answer","value":"x","extra":1}"#, r#"{"kind":"answer","value":""}"#,
        r#"{"kind":"answer","value":"  \n "}"#, r#"{"kind":"open_app","value":" "}"#] {
        assert_eq!(parse_reply(bad).unwrap_err(), LlmError::BadReply, "{bad}");
    }
}

#[test]
fn long_answers_are_cut_and_long_action_values_refused() {
    let long = "a".repeat(3000);
    let answer = parse_reply(&format!(r#"{{"kind":"answer","value":"{long}"}}"#)).unwrap();
    assert_eq!(answer.value.chars().count(), MAX_ANSWER_CHARS);
    assert!(parse_reply(&format!(r#"{{"kind":"open_site","value":"{long}"}}"#)).is_err());
}

#[test]
fn body_is_strict_and_carries_only_what_the_spec_allows() {
    let request = LlmRequest {
        sentence: "é".repeat(1500),
        history: (0..8).map(|i| Exchange { user: format!("u{i}"), reply: format!("r{i}"), outcome: "shown" }).collect(),
        app_names: vec!["notepad".into()],
        site_names: vec!["github".into()],
    };
    let body = request_body(&request);
    assert_eq!(body["model"], MODEL);
    assert_eq!(body["response_format"]["type"], "json_schema");
    assert_eq!(body["response_format"]["json_schema"]["strict"], true);
    let schema = &body["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["required"], serde_json::json!(["kind", "value"]));
    assert!(body.get("tools").is_none() && body.get("stream").is_none());
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1 + 6 * 2 + 1);           // system, last 6 pairs, sentence
    assert_eq!(messages[1]["content"], "u2");
    assert_eq!(messages[2]["content"], "r2\n[outcome: shown]");
    assert_eq!(messages.last().unwrap()["content"].as_str().unwrap().chars().count(), MAX_SENTENCE_CHARS);
    let system = messages[0]["content"].as_str().unwrap();
    assert!(system.contains("notepad") && system.contains("github"));
}
```

- [ ] **Step 2:** `cargo test -p llm` fails to compile.
- [ ] **Step 3: Implement.** `parse_reply` uses a `#[serde(deny_unknown_fields)]` struct. The body also sets `max_completion_tokens: 2048`, `reasoning_effort: "low"`, `include_reasoning: false`. The system message says: reply with `kind` and `value`; use an `open_*` kind only when the user asks to open something; `open_app` takes one of the listed app names; folders and files may be written as `Desktop|Documents|Downloads|Pictures|Music|Videos`, optionally followed by `\` and a relative path; never claim to have done anything; when unsure, use `answer` and ask.
- [ ] **Step 4:** `cargo test -p llm` passes; workspace checks green.
- [ ] **Step 5:** Commit `feat(llm): provider interface, strict reply parsing and request body`.

---

### Task 2: Groq adapter and key storage

**Files:** Create `crates/llm/src/{groq.rs,secret.rs}`, `crates/llm/examples/ask.rs`, `crates/llm/tests/{groq.rs,secret.rs}`; modify `crates/llm/{Cargo.toml,src/lib.rs,src/testing.rs}`. Add `reqwest` (`default-features = false`, features `blocking`, `json`, `rustls-tls`) and `keyring` 3 (feature `windows-native`).

**Interfaces (Produces):**
```rust
pub trait SecretStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, key: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;          // deleting a missing key is Ok
}
pub struct CredentialStore;                          // service "dev.aurion.desktop", user "groq-api-key"
pub struct MemoryStore;                              // in testing.rs, impl Default
pub fn clean_key(raw: &str) -> Result<String, String>; // trimmed; 1..=200 printable ASCII, no spaces
pub struct Groq;
impl Groq {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self;                        // real endpoint, 20 s
    #[doc(hidden)] pub fn with_endpoint(secrets: Arc<dyn SecretStore>, url: String, timeout: Duration) -> Self; // tests
}
impl LlmProvider for Groq
```
`clean_key` error, exactly: "That doesn't look like an API key. Paste it again without spaces."

- [ ] **Step 1: Write the failing tests.** `tests/groq.rs` uses a one-request fake server on `std::net::TcpListener` (`fn serve(status_line: &str, extra_headers: &str, body: &str) -> (String /*url*/, JoinHandle<String /*request text*/>)`).
  - `success_returns_the_parsed_reply_and_sends_the_key`: body `{"choices":[{"message":{"content":"{\"kind\":\"answer\",\"value\":\"hi\"}"}}]}`; reply value `hi`; request text contains `authorization: Bearer test-key` (case-insensitive header name) and `openai/gpt-oss-120b`.
  - `statuses_map_to_errors`: 401→`BadKey`, 403→`BadKey`, 429→`RateLimited`, 500→`Server(500)`, 400→`Server(400)`.
  - `redirects_are_not_followed`: 302 with a `Location` header → `Server(302)`.
  - `junk_and_oversized_bodies_are_bad_replies`: `not json`; `{"choices":[]}`; a body over 64 KiB → `BadReply`.
  - `nothing_listening_is_offline`; `a_silent_server_times_out` (200 ms timeout) → `Timeout`.
  - `no_key_means_not_ready_and_bad_key_without_a_request`.
  - `errors_never_contain_the_key_or_the_body`: 500 with body `secret test-key`; `format!("{err} {err:?}")` contains neither.
  - `tests/secret.rs`: `clean_key("  gsk_abc123\r\n") == Ok("gsk_abc123")`; `Err` for `""`, `"   "`, `"gsk abc"`, `"gsk_é"`, `"a".repeat(201)`; the message does not contain the input.
- [ ] **Step 2:** `cargo test -p llm` fails.
- [ ] **Step 3: Implement.** Build the `reqwest::blocking::Client` inside `ask` (it must not be created or dropped on an async runtime thread), redirect policy none, `bearer_auth` (marks the header sensitive). Read at most 64 KiB + 1 bytes of the body. Discard `reqwest`'s own error text; map only by kind.
- [ ] **Step 4:** Tests and workspace checks pass.
- [ ] **Step 5:** `examples/ask.rs`: `cargo run -p llm --example ask -- "what is a linked list"` uses `CredentialStore` and prints kind and value or the error; with no saved key it prints "No key saved. Add it in AURION's Settings." Do not run it in this task (it makes a real request).
- [ ] **Step 6:** Commit `feat(llm): Groq adapter and Credential Manager key storage`.

---

### Task 3: Shared types, setting and the `Confirming` state

**Files:** Modify `crates/contracts/src/lib.rs`, `crates/contracts/tests/{ts_export.rs,serde_roundtrip.rs}`, `crates/settings/src/lib.rs` + `tests/settings.rs`, `crates/core/src/{state.rs,pipeline.rs}`, `ui/src/generated/*`, `ui/src/components/ResultView.tsx`, `ui/src/components/SettingsView.test.tsx`, `ui/src/App.test.tsx`.

**Interfaces (Produces):**
```rust
// contracts
enum AssistantState { .., Confirming }
struct Confirmation { pub id: u32, pub question: String, pub detail: String }
enum ActionResult { Ok{..}, Failed{..}, Answer { text: String }, NeedsConfirmation }
enum AssistantEvent { .., ConfirmRequested { confirmation: Confirmation } }
UserSettings { .., pub cloud_enabled: bool /* default false */ }
// core::state
StateInput::AwaitConfirmation
```
New transitions: `(Processing, AwaitConfirmation) -> Confirming`, `(Confirming, BeginProcessing) -> Processing`, `(Confirming, ActionSucceeded) -> Idle`, `(Confirming, ActionFailed) -> Error`. `(_, Cancel)` already covers Cancel.

- [ ] **Step 1: Failing tests.** In `state.rs`: one test per new transition; add `Confirming` to `cancel_from_every_state_returns_idle`; `(Idle, AwaitConfirmation)` and `(Confirming, StartListening)` are errors. In `settings`: a file without `cloud_enabled` loads with `false` and keeps its apps; `cloud_enabled: true` survives save then load. In contracts: round-trip the new variants; add `Confirmation` to `ts_export.rs`.
- [ ] **Step 2:** Run; they fail.
- [ ] **Step 3: Implement**, including `cloud_enabled` in `settings::normalize`. Keep everything compiling with the smallest change: in `pipeline.rs` treat `Answer` as success and `NeedsConfirmation` as unreachable-by-construction without panicking; `ResultView` renders `Answer` as `<p className="result result-ok">{result.text}</p>` and nothing for `NeedsConfirmation`; add `cloud_enabled: false` to UI test fixtures.
- [ ] **Step 4:** `cargo test -p contracts` regenerates TypeScript; all Rust and UI checks pass.
- [ ] **Step 5:** Commit (generated files included) `feat(contracts): types and state for cloud answers and confirmation`.

---

### Task 4: Core helpers: when to ask, known folders, safe suggestions, audit source

**Files:** Create `crates/core/src/{fallback.rs,known_folders.rs}`; modify `crates/core/{Cargo.toml (llm, dirs),src/lib.rs}`, `crates/safety/src/audit.rs` + `tests/audit.rs`, `crates/core/src/pipeline.rs` (fill new audit fields).

**Interfaces (Produces):**
```rust
// fallback.rs
/// None: handle as today. Some(reason): ask the model; `reason` is today's refusal message.
pub fn needs_model(intent: &Intent, cfg: &SafetyConfig) -> Option<String>;
/// A model's open_* reply as an Intent. Err is the refusal message.
pub fn suggested_intent(reply: &LlmReply, folders: &KnownFolders) -> Result<Intent, String>;
// known_folders.rs
pub struct KnownFolders { /* lowercase name -> path */ }
impl KnownFolders { pub fn system() -> Self; pub fn new(entries: Vec<(&str, PathBuf)>) -> Self; pub fn expand(&self, value: &str) -> Result<String, String>; }
// safety::audit
pub enum Source { Rules, Cloud }  // serialises "rules" / "cloud"
AuditEntry { .., pub source: Source, pub decision: Option<String> }
```
`needs_model` returns `Some` for: `Unknown` with non-empty `raw` (reason: the existing not-understood message); `OpenApp` whose name is in neither `apps` nor `sites`; `OpenSite` whose target is not a site alias and either contains whitespace or validates to `UnknownSite`; `OpenFolder`/`OpenFile` whose path has no `\`, `/` or `:`. Everything else is `None`, `Cancel` included.

`suggested_intent` refuses (message "Groq suggested something I won't show.") any value with a control character or one of U+200B–U+200F, U+202A–U+202E, U+2066–U+2069, U+FEFF. `OpenFolder`/`OpenFile` values pass through `expand`. `Answer` is not passed to it.

`expand`: if the first `\`- or `/`-separated part is a known name (case-insensitive), join the rest onto its real path; every remaining part must be non-empty after trimming trailing dots and spaces, not `.` or `..`, and contain no `:`; refusal message "That isn't a safe path inside {name}." (a single trailing separator is ignored). Otherwise return the value unchanged for `safety` to judge. `system()` uses `dirs::{desktop_dir, document_dir, download_dir, picture_dir, audio_dir, video_dir}`, skipping any that are `None`.

- [ ] **Step 1: Failing tests** (table-driven, `#[cfg(test)]` in each module; parse real sentences with `router::parse`).
  - Asked: `"can you pull up my downloads"`, `"open my downloads"`, `"open the downloads folder"`, `"open folder downloads"`, `"go to my email"`, `"go to youtube please"`, `"open file report"`.
  - Not asked: `"cancel"`, `""`, `"open notepad"`, `"open github"`, `"go to github.com"`, `"go to javascript:alert(1)"`, `"open folder D:\\nope"`, `"open folder \\\\server\\share"`, `"open folder //server/share"`, `"open file C:\\x\\setup.exe"`.
  - `expand`: `Downloads` → the folder; `documents\report.pdf` and `Documents/report.pdf` → joined; refused: `Documents\..\x`, `Documents\.. \x`, `Documents\\x` (empty part), `Documents\a:b`; unchanged: `C:\work`, `\Windows`, `Projects\x`.
  - `suggested_intent`: `reply(ReplyKind::OpenFile, "Documents\\\u{202E}fdp.exe")` and a value with `\n` are refused; `OpenApp "Notepad"` → `Intent::OpenApp { name: "notepad" }`.
  - audit: a serialised entry contains `"source":"cloud"` and `"decision":"declined"`.
- [ ] **Step 2:** Run; fail.
- [ ] **Step 3: Implement.** Existing audit calls use `Source::Rules`, `decision: None`.
- [ ] **Step 4:** Checks pass.
- [ ] **Step 5:** Commit `feat(core): decide when to ask the model and resolve known folders`.

---

### Task 5: Core: asking the model, answers, failures, history

**Files:** Modify `crates/core/src/pipeline.rs` (move cloud code to new `crates/core/src/cloud.rs` as a second `impl Assistant` block); create `crates/core/tests/cloud.rs`.

**Interfaces (Consumes):** Tasks 1, 3, 4. **Produces:**
```rust
Assistant::with_cloud(self, provider: Box<dyn LlmProvider>, folders: KnownFolders) -> Self
Assistant::set_cloud_enabled(&self, on: bool)   // off: also clears history
Assistant::clear_chat(&self)
```
Behaviour: after routing, if cloud is enabled, `provider.ready()` and `needs_model` is `Some(reason)`, call `provider.ask` with no lock held; otherwise exactly today's path. `app_names`/`site_names` are the sorted keys of the current config.
- `Answer` → result `ActionResult::Answer { text }`, state succeeds, spoken for voice commands through the existing `speak_reply`; audit `Source::Cloud`, decision `answered`, outcome `Ok { message: "Answered." }` (never the text); history gets outcome `shown`.
- `open_*` → in this task: `Failed` with the `BadReply` message (replaced in Task 6).
- `Err(e)` → `Failed`; reason is `e` alone when the intent was `Unknown`, else `"{reason} {e}"`; audit decision `failed`; nothing added to history.
- If the command no longer owns the state when the reply arrives: no emit, no speech, no history; audit decision `dropped`.
- History keeps the newest 6. `clear_chat` or disabling bumps an epoch; an exchange from an older epoch is not stored.

- [ ] **Step 1: Failing tests** using `FakeProvider`, `MockOs` (copy the fixture style of `tests/pipeline.rs`):
  - `with_cloud_off_nothing_is_asked` and `without_a_key_nothing_is_asked`: result is today's not-understood message; `requests()` is empty.
  - `built_in_commands_are_never_asked`: `open notepad` launches; `requests()` empty.
  - `an_unknown_sentence_gets_an_answer`: result `Answer`, state `Idle`, no OS call, request carries `notepad` and `github` names and no `.exe` or `http` text.
  - `the_audit_never_contains_the_answer`.
  - `failures_are_reported_honestly`: each `LlmError`; `"open banana"` reason contains both `banana` and the cloud message.
  - `history_is_capped_cleared_and_skips_built_ins`: 7 answers then a request whose history has 6; a built-in command in between does not appear; after `clear_chat`, and after off then on, history is empty.
  - `a_late_reply_after_cancel_changes_nothing`: gated provider; cancel; start a second gated command; release the first; assert no `Finished` for it, no speech (`voice::testing::FakeTts`), state still `Processing`, and the next request's history does not contain it.
  - `a_spoken_question_is_answered_aloud`.
- [ ] **Step 2:** Run; fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Checks pass.
- [ ] **Step 5:** Commit `feat(core): ask the cloud model for sentences the rules don't handle`.

---

### Task 6: Core: suggestions and confirmation

**Files:** Modify `crates/core/src/{cloud.rs,pipeline.rs}`, `crates/core/tests/cloud.rs`.

**Interfaces (Produces):**
```rust
Assistant::with_window_visible(self, visible: Box<dyn Fn() -> bool + Send + Sync>) -> Self   // default: always true
Assistant::with_confirm_timeout(self, timeout: Duration) -> Self                             // default 60 s
Assistant::confirm(&self, id: u32) -> ActionResult
Assistant::decline(&self, id: u32) -> ActionResult
Assistant::expire(&self, id: u32)       // drop that question
Assistant::drop_pending(&self)          // drop whatever question is open (window hidden)
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);
```
Rules:
- Suggestion → `suggested_intent` → `safety::validate`. Either error: `Failed` with its message, no question, audit decision `refused`.
- Otherwise store `{id, intent, action, exchange, input, asked_at}` in `Inner`, transition `AwaitConfirmation`, emit `ConfirmRequested`, return `NeedsConfirmation`. No `Finished` yet. Ids increase and are never reused.
- Window not visible (checked with no lock held, before and again after asking): drop, emit `Finished(Failed "I dropped a suggestion because the window was hidden.")`.
- Questions: "Open this app?" detail `"{name}: {exe}"`; "Open this folder?" / "Open this file?" detail the full path; "Open this website?" detail the full URL. Choose by the `Action` and `Intent`.
- Voice: after asking, speak "Open {name}? Check the window." (app name, last path component, or URL host) without changing state, only if that question is still open.
- `confirm`: take the pending only if the id matches (else `Failed "That question is no longer open."`); older than the timeout → dropped, same message; re-validate the intent and require the same `Action`, else `Failed "That changed since I asked, so I didn't run it."`; stop speech; `BeginProcessing`; execute; finish as a normal command. Audit decision `confirmed`.
- `decline`: `Ok "Okay, I didn't open it."`, state `Idle`, decision `declined`, stop speech, emit `Finished`.
- `cancel`, a new `submit`, `start_listening`, `expire`, `drop_pending`, `set_cloud_enabled(false)`: drop the pending, nothing runs, audit decision `dropped`. `expire` and `drop_pending` return to `Idle` and emit `Finished(Failed …)` ("I stopped waiting, so nothing was opened." / the hidden-window message).
- History outcome word: `refused`, `confirmed`, `declined`, `dropped`, or `failed` (confirmed but the action failed).

- [ ] **Step 1: Failing tests:**
  - `a_suggestion_waits_for_yes`: no OS call; state `Confirming`; event detail is the canonical path; after `confirm(id)` exactly one call, state `Idle`.
  - `yes_twice_or_an_old_id_runs_once`.
  - `no_runs_nothing`.
  - `safety_refusals_are_never_asked`: model suggests `open_site javascript:alert(1)`, an unknown app, `Documents\..\x`, a `.exe` file.
  - `cancel_new_command_push_to_talk_hide_expiry_and_cloud_off_drop_the_question` (one assertion block each: no OS call, a later `confirm(id)` fails).
  - `an_expired_question_cannot_be_confirmed` (`with_confirm_timeout(Duration::ZERO)`).
  - `a_changed_target_is_not_run`: `set_config` remaps the app between ask and Yes.
  - `a_hidden_window_gets_no_question`.
  - `a_failed_action_after_yes_is_reported_failed` (`MockOs { fail: true }`).
  - `a_spoken_suggestion_says_the_name_and_still_waits`.
  - `known_folder_files_open_after_yes` (temp dir as `documents`, `Documents\report.pdf`).
- [ ] **Step 2:** Run; fail.
- [ ] **Step 3: Implement.** Take-and-check of the pending happens under one lock acquisition; no lock is held while speaking, executing, calling the provider or the visibility check.
- [ ] **Step 4:** Checks pass.
- [ ] **Step 5:** Commit `feat(core): confirm model suggestions before running them`.

---

### Task 7: Desktop shell wiring

**Files:** Modify `src-tauri/{Cargo.toml (llm),src/lib.rs,src/commands.rs,src/window.rs}`, `ui/src/tauriApi.ts`, `src-tauri/tests/voice_runtime.rs`.

**Interfaces (Produces):** Tauri commands and TypeScript wrappers:
| command | wrapper |
|---|---|
| `answer_confirmation(id: u32, yes: bool) -> ActionResult` (on `spawn_blocking`) | `answerConfirmation(id, yes)` |
| `clear_chat()` | `clearChat()` |
| `has_api_key() -> bool` | `hasApiKey()` |
| `set_api_key(key: String) -> Result<(), String>` (uses `llm::clean_key`) | `setApiKey(key)` |
| `delete_api_key() -> Result<(), String>` | `deleteApiKey()` |

Wiring: one `Arc<CredentialStore>` shared by `Groq` and the commands; `with_cloud(.., KnownFolders::system())`; `with_window_visible(window::is_seen)`; `set_cloud_enabled` at startup and in `save_settings`; `window::stop_mic` also calls `Assistant::drop_pending`; when the event sink sees `ConfirmRequested`, start a thread that sleeps `CONFIRM_TIMEOUT` and calls `expire(id)`. No command returns the key.

- [ ] **Step 1: Failing test** in `tests/voice_runtime.rs`: `push_to_talk_while_a_question_is_open_drops_it_and_listens` (FakeProvider suggestion, then `on_press`; state `Listening`; `confirm(id)` fails; no OS call).
- [ ] **Step 2:** Run; it must pass or fail for a real reason; `src-tauri` needs `llm` as a dev-dependency.
- [ ] **Step 3: Implement** the wiring. `is_seen` may wait on the main thread: confirm no path calls it from the main thread while holding a lock.
- [ ] **Step 4:** Checks pass; `pnpm.cmd -C ui typecheck`.
- [ ] **Step 5:** Commit `feat(app): wire the cloud model, key commands and confirmation timeout`.

---

### Task 8: UI

**Files:** Create `ui/src/components/{ConfirmView.tsx,ConfirmView.test.tsx,CloudSettings.tsx,CloudSettings.test.tsx}`; modify `App.tsx`, `App.test.tsx`, `hooks/useAssistant.ts` + test, `components/{ResultView.tsx,SettingsView.tsx}` + tests, `styles.css`.

**Interfaces (Produces):**
```tsx
ConfirmView({ confirmation, onAnswer }: { confirmation: Confirmation; onAnswer: (yes: boolean) => void })
CloudSettings({ enabled, onChange }: { enabled: boolean; onChange: (on: boolean) => void })  // owns the key field
useAssistant(): { .., pending: Confirmation | null, answer(yes: boolean): Promise<void>, clearChat(): Promise<void> }
```
Copy, exactly:
- Switch: "Use cloud model (Groq)". Beside it: "When on, sentences AURION doesn't understand are sent to Groq, with your last few exchanges and the names of your apps and sites. No audio, files or paths are sent."
- Key: label "Groq API key" (`type="password"`), buttons "Save key", "Delete key", status "A key is saved." / "No key saved."
- Answer label: "From the cloud model (Groq)"; button "Clear chat".

Key save and delete act at once, independent of the settings Save button; the field is emptied after a save and is never pre-filled.

- [ ] **Step 1: Failing tests:** No is focused when the question appears; Yes and No call `onAnswer(true/false)` once and both disable after the first click; question and detail are shown as text. `pending` is set by `ConfirmRequested` and cleared by any `StateChanged` other than `Confirming`. Escape in `Confirming` calls `cancel`, not `hideWindow`. An answer containing `<a href="x">y</a>` renders literally with no link. "Clear chat" calls the API and removes the answer. Key: save calls `setApiKey` and empties the field; the backend's error is shown; delete flips the status; the switch is unchecked by default.
- [ ] **Step 2:** `pnpm.cmd -C ui test` fails.
- [ ] **Step 3: Implement.** The command box stays enabled in `Confirming`.
- [ ] **Step 4:** `lint`, `typecheck`, `test` pass.
- [ ] **Step 5:** Commit `feat(ui): cloud settings, answers and the confirmation question`.

---

### Task 9: Documentation and manual checks

**Files:** Modify `README.md`, `docs/architecture.md`, `CHANGELOG.md`.

- [ ] **Step 1:** README: replace "Nothing leaves your computer…" (line 38) with a statement true for both settings (audio never leaves; text goes to Groq only when the switch is on, listing exactly what); add setup (create a Groq account and key yourself, paste it into Settings, optional zero data retention in Groq's data controls); free-tier limits can change.
- [ ] **Step 2:** `docs/architecture.md`: the `llm` crate, the fallback path, the `Confirming` state, audit `source`/`decision`. `CHANGELOG.md`: an Unreleased entry.
- [ ] **Step 3:** Add to README a "Manual checks (cloud)" list with a result column: "can you pull up my downloads"; "open my downloads"; "open report.pdf in my documents"; "what is a linked list"; "go to my email"; spoken "show me the pictures folder"; network unplugged; wrong key; Esc during a request; hide the window during a request.
- [ ] **Step 4:** Check every claim against the code; run all workspace and UI checks.
- [ ] **Step 5:** Commit `docs: cloud model setup, privacy and manual checks`.

After the last task (controller, not the implementer): whole-branch review; then ask before pushing and opening the pull request; update `D:\AURION-Vault` and make the Milestone 4 PDF after the manual checks, which need the user's own key.
