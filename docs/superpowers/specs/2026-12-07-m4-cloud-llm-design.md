# AURION Milestone 4: cloud language model (design)

Date: 2026-12-07 · Status: draft, awaiting approval · Builds on `2026-12-02-aurion-design.md` (weeks 8–9)

Items marked **(proposed)** were filled in by the writer and are open to correction. Everything else was decided by the team.

## 1. Intent and why

Today AURION understands only fixed phrasings. Milestone 4 lets it understand loose phrasing and answer questions, using a cloud model.

The team wanted a local model but one machine has 8 GB of RAM, so a cloud model comes first. A local model replaces or joins it after a RAM upgrade, which the team will announce. That is why the model sits behind an interface.

AURION is for daily personal use, so the earlier priorities hold: reliability over features, never report success for something that failed, and the built-in commands keep working with no model and no internet.

## 2. Goals, non-goals, anti-goals

**Goals**
1. A sentence AURION does not understand can be answered in words, or turned into one suggested action.
2. A suggested action passes the same safety check as a typed command and runs only after the user confirms it.
3. Cloud use is off until the user turns it on, and the app says what is sent.
4. Swapping or adding a provider touches one module and its wiring.

**Non-goals:** local model, streaming replies, more than one action per sentence, tool calling, web search, long-term memory, confirming by voice, a model or provider picker, the VS Code explainer (week 10).

**Anti-goals (a failure even if it works)**
- Model output reaching the OS without `safety::validate` and the user's confirmation.
- Any shell or "run a command" action.
- Text sent to the cloud while cloud use is off.
- The API key in the repository, `settings.json`, the audit log, an error message or the console.
- The model being able to change settings.
- Using the model to get around a safety refusal.

## 3. Constraints

- Windows only; Rust core, React/TypeScript UI. `contracts` is the source of truth for shared types.
- Provider: **Groq**, free tier. Endpoint `https://api.groq.com/openai/v1/chat/completions`.
- Model: `openai/gpt-oss-120b` **(proposed)**, a constant in code.
- Strict structured output requires every field to be required and `additionalProperties: false`. It cannot be combined with streaming or tool use.
- Groq's published table lists 30 requests/min, 1,000 requests/day, 8,000 tokens/min and 200,000 tokens/day for this model, but does not clearly say these are free-plan limits. Third-party reports of a cut on 2026-12-14 are unconfirmed. The design must not assume a particular quota.
- `main` is protected: the work goes on a feature branch and a pull request that one teammate approves.
- CI never calls the real service and needs no key.

## 4. Approaches considered

| Approach | Trade-off | Decision |
|---|---|---|
| **A. One fixed-shape reply** (answer, or one action) | One request per sentence, least code, easy to test; one action at a time, no word-by-word display | **Chosen** |
| B. Tool calling | Grows into multi-step tasks; more malformed cases, cannot use strict shape, uneven in local models | Rejected |
| C. Chat only | Smallest and safest; loose phrasing still fails | Rejected |

## 5. Behaviour

### 5.1 When the model is asked **(proposed)**

The router runs first, exactly as today. The sentence goes to the model only when cloud use is on, a key is saved, and either:
- the router returns `Unknown`, or
- it returns an app or site name that is not in the allowlist (so "open my downloads" is not lost as an unknown app), or
- it returns something that was plainly never a path or address: a folder or file argument with no drive letter or backslash ("open the downloads folder"), or a site target containing spaces ("go to my email").

Safety refusals of any other kind (a real path that is bad or missing, blocked file type, bad address) are final and never go to the model. If the model was asked because of a local refusal and the request fails, both are shown: the local reason, then the cloud problem. "cancel"/"stop" never go to the model. With cloud use off, behaviour is identical to today.

Typed and spoken commands behave the same. For spoken commands only the transcript is sent, never audio.

### 5.2 What is sent **(proposed)**

- The sentence (at most 1,000 characters).
- Up to the last 6 exchanges with the model in this session. An exchange is the sentence sent, the model's reply as it wrote it, and one word for what happened (shown, refused, confirmed, declined, dropped, failed). Built-in commands, resolved paths, safety messages and system errors are never included.
- The **names** of allowed apps and sites. Never their paths or addresses.
- Fixed instructions.

Nothing else: no file contents, screen, clipboard, user name, audit log or settings.

### 5.3 The reply

A strict-schema object with a `kind` and a text `value`:

| kind | value | AURION does |
|---|---|---|
| `answer` | the reply text | shows it |
| `open_app` | an allowed app name | validate, then ask |
| `open_site` | a site name or http(s) address | validate, then ask |
| `open_folder` | a known folder, something inside one, or a full path | validate, then ask |
| `open_file` | a file inside a known folder, or a full path | validate, then ask |

The model can name a file or subfolder inside a known folder, such as `Documents\report.pdf`. The six known folders are Desktop, Documents, Downloads, Pictures, Music and Videos **(proposed)**; AURION turns the first part into the real location on the machine (including redirected folders such as OneDrive), so the model never needs the Windows user name. The rest must be a plain relative path: no `..`, drive letter, colon or leading separator. The result then goes through the same safety check as any typed path. AURION does not search: a name that does not exist is reported as not found.

The reply is untrusted text. Anything that does not match the shape is an error, never guessed at. Answers are shown as plain text (no HTML, no clickable links), capped in length, and labelled as coming from the cloud model, so a model that claims to have done something is not mistaken for AURION reporting it. For spoken commands the answer is read aloud, cut to a sensible length.

### 5.4 Confirmation

- Validation happens **before** asking. If safety refuses, the user sees the refusal and is not asked.
- The question shows exactly what will run: the app name, the full path or the full address.
- Yes and No are on screen and keyboard accessible. No is the default focus **(proposed)**.
- Esc, a new command, push-to-talk, hiding or minimizing the window, or 60 seconds **(proposed)** all drop the question without running anything.
- On Yes, the action is validated again; if the result differs from what was shown, nothing runs.
- Only the UI can confirm. The model cannot, and neither can speech.
- Commands typed in the built-in phrasings still run at once, with no confirmation, as today.
- If the window is hidden or minimized when a suggestion arrives (typed or spoken), it is dropped, the window is not forced up, and the next time it is shown it says a suggestion was dropped.
- For a spoken command the question is also read aloud, naming the app, folder or site host and telling the user to check the window. The screen is the exact record.

### 5.5 Settings and the key

- "Use cloud model" switch, off by default, with a plain statement next to it of what is sent and to whom.
- An API key field: save, replace, delete. Stored in Windows Credential Manager. The UI can never read it back; it only learns whether one is saved.
- The user creates the Groq account and key themselves and types the key into the app.
- The README tells users about Groq's data controls (including zero data retention); turning them on is the user's choice.

### 5.6 Conversation

Kept in memory only, never written to disk. Cleared by quitting, by turning cloud use off, and by a "Clear chat" control **(proposed)**. The window shows the latest exchange only **(proposed)**.

### 5.7 Failures

No internet, rejected key, rate limit, server error, timeout (20 s **(proposed)**) and malformed reply each give a short honest message. No automatic retries. Cancel returns to Idle at once and a late reply is ignored: not shown, spoken, run or remembered.

### 5.8 Audit log

Each entry records whether the intent came from the built-in rules or the cloud model, and for suggestions whether they were refused, confirmed, declined or dropped. Answer text is not logged **(proposed)**.

## 6. Shape of the code **(proposed)**

- New crate `crates/llm`: an `LlmProvider` trait, request and reply types, the Groq adapter, a fake for tests. It cannot see `actions`.
- `crates/core` calls the trait and maps a reply to an `Intent`; `safety` stays the only maker of `Action`s.
- The pending confirmation is part of the assistant state (a new state, e.g. `Confirming`), so cancel and the generation counter cover it.
- The HTTP request is made from Rust, so the UI's content security policy does not change. Fixed HTTPS host, no redirects, response size limit.

## 7. Testing and done

- Unit tests with the fake provider for every row of 5.1, 5.3, 5.4 and 5.7, including cancel and races.
- The Groq adapter is tested against a local fake server.
- A developer-run example sends one real request using the saved key.
- A short list of loose phrasings is tried by hand and the results recorded.
- Done when: with cloud off, all existing behaviour and tests are unchanged; with it on, "can you pull up my downloads" asks to open Downloads and a general question gets an answer; CI is green; README, architecture notes, CHANGELOG and the project vault no longer claim nothing leaves the computer; the pull request is approved.

## 8. Left to the builder

Crate versions, exact wording of prompts and messages, how the cancellable request is implemented, length caps, and UI layout within the existing style.
