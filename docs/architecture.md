# AURION Architecture

See the full design: [specs/2026-12-02-aurion-design.md](superpowers/specs/2026-12-02-aurion-design.md).

## Shared types (`crates/contracts`)

Rust is the source of truth. `cargo test -p contracts` regenerates the TypeScript in `ui/src/generated/`; CI fails if the generated files are out of date, so the Rust and TypeScript sides cannot drift.

| Type | Meaning |
|---|---|
| `AssistantState` | `Idle`, `Listening`, `Processing`, `Speaking`, `Error`: what the assistant is doing now |
| `Intent` | A parsed, still-untrusted request from the router (`OpenApp`, `OpenFolder`, `OpenFile`, `OpenSite`, `Cancel`, `Unknown`) |
| `Action` | A validated operation safe to execute (`LaunchApp`, `OpenPath`, `OpenUrl`); only the safety layer creates one |
| `ActionResult` | The honest outcome: `Ok { message }` or `Failed { reason }` |
| `AssistantEvent` | Events sent to the UI: `StateChanged`, `CommandReceived`, `Finished` |
| `UserSettings`, `AppEntry`, `SiteEntry`, `SettingsSnapshot` | User configuration (shortcut, extra apps and sites) and the settings in force plus any startup warning |

## Flow

`text → router::parse → Intent → safety::validate → Action → actions::execute → ActionResult`, with every step reported through `AssistantEvent`s and recorded in the audit log.
