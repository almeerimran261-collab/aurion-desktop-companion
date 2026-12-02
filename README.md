# AURION — Personal AI Desktop Companion

A Windows desktop assistant built with **Tauri 2 + Rust** and a **React/TypeScript** UI. Status: early development (Milestone 1).

Design: [docs/superpowers/specs/2026-12-02-aurion-design.md](docs/superpowers/specs/2026-12-02-aurion-design.md)

## Setup (Windows 11)

1. **C++ build tools:** install Visual Studio (or Build Tools) with the *Desktop development with C++* workload (MSVC + one Windows 11 SDK).
2. **Rust:** `winget install --id Rustlang.Rustup -e`, then open a new terminal.
3. **Node + pnpm:** install Node LTS, then `npm.cmd install -g pnpm`.
   If PowerShell blocks `npm`/`pnpm` ("running scripts is disabled"), use the `.cmd` forms (`npm.cmd`, `pnpm.cmd`) instead of changing your execution policy.
4. Check: `rustc --version; cargo --version; pnpm.cmd --version`

## Build and test

```powershell
cargo test --workspace
pnpm.cmd -C ui install
pnpm.cmd -C ui test
```

CI runs `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `pnpm lint` and `pnpm test` on every pull request.
