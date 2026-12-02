# ADR 0001: Tauri 2 + Rust core, React/TypeScript UI

Status: accepted (2026-12-02)

## Context

AURION is a Windows desktop assistant that opens apps, files and sites, and later adds voice, an LLM and an editor integration. It must be safe (an LLM must never run arbitrary commands), responsive, and reliable for daily personal use. The team of three knows programming, ML and Git, has no Rust experience, and chose to learn Rust on this project. Laptops have 16 GB RAM and no GPU.

## Options considered

1. **Tauri 2 + Rust + React/TS** (chosen): small footprint, memory-safe OS and security code, strong portfolio signal; steeper learning curve.
2. **Electron + TypeScript**: fastest for the team and one language everywhere, but heavier on RAM and a weaker systems story. Rejected by the team.
3. **Adding Python for speech/ML**: easy ML libraries, but ships a Python runtime and adds another process boundary. Not in the product; Python is allowed only in `tools/` for dev scripts.

## Decision

Core logic (router, safety, actions, state machine, audit) is plain Rust in a Cargo workspace of small crates, behind trait interfaces (`OsAdapter`, later `SttEngine`, `LlmProvider`). Tauri provides the window, tray and IPC. The React/TypeScript UI talks to it through typed commands and events; TypeScript types are generated from the Rust `contracts` crate so the two sides cannot drift.

## Consequences

- Safety-critical code is in Rust, and almost all of it is pure and unit-testable without touching the OS.
- The team pays a Rust learning cost up front; keeping crates small and pure keeps that manageable.
- Tauri's CLI only finds `src-tauri` from the repo root, so the `ui` `tauri` script changes directory first.
- Windows is the only supported platform for now.
