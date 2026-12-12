# Contributing to Milo

## Workflow

- `main` is always working. Never commit to it directly.
- Branch from `main`: `feature/<area>-<topic>` (areas: `shell`, `core`, `router`, `safety`, `actions`, `ui`, `voice`, `llm`, `docs`, `infra`).
- Open a pull request. At least one reviewer who does **not** own the changed module must approve it, and CI must be green.
- Squash-merge. Delete the branch afterwards.
- (GitHub only enforces review on private repos with a paid plan or on public repos, so until then this is a team rule.)

```powershell
git switch main; git pull
git switch -c feature/ui-settings-panel
# ...work, commit...
git push -u origin feature/ui-settings-panel
gh pr create --fill
```

## Commits

Use [Conventional Commits](https://www.conventionalcommits.org/): `feat(router): parse "open the X folder"`, `fix(safety): reject trailing-dot executables`, `docs: ...`, `test: ...`, `chore: ...`.

## Rules that protect users

- There is no "run a command" action and no shell passthrough, and there must never be one.
- Everything the user (or later, an LLM) asks for becomes an `Intent`, and only `safety::validate` turns an `Intent` into an `Action`. New action types need tests for the dangerous inputs first.
- Every action returns `ActionResult::Ok` or `Failed`; never report success for something that failed.
- `core` must not depend on LLM, editor or visualizer code.
- Never commit secrets, `.env` files, API keys, or model files.

## Tests

Write the failing test first. Run `cargo test --workspace` and `pnpm.cmd -C ui test` before pushing. If you change a type in `crates/contracts`, run `cargo test -p contracts` and commit the regenerated files in `ui/src/generated/`.

## Building: the sherpa-onnx download

The natural voice uses the `sherpa-onnx` crate, which links a prebuilt static library. On the first build its build script downloads that library from the sherpa-onnx GitHub releases (about 125 MB to download, about 1 GB unpacked, kept under `target/sherpa-onnx-prebuilt/`). A `cargo clean` deletes it and the next build downloads it again. To build offline or to avoid the download, point the build at a local copy:

- `SHERPA_ONNX_LIB_DIR`: a folder that already holds the unpacked libraries (the `lib` folder, with `sherpa-onnx-c-api.lib`, `onnxruntime.lib` and the rest).
- `SHERPA_ONNX_ARCHIVE_DIR`: a folder that holds the downloaded archive (for this version `sherpa-onnx-v2.0.4-win-x64-static-MT-Release-lib.tar.bz2`), which the build unpacks instead of downloading it.

Linking these libraries takes a lot of memory, so CI builds with `-j 2`; do the same (`cargo test --workspace -j 2`) if a local build runs out of memory.

## Code review checklist

Bugs, security risks (especially in `safety`), missing tests, error messages a user can act on, and whether the change keeps modules independent.
