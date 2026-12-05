# Tools

## fetch-whisper.ps1: set up offline voice

AURION recognizes your speech on your own computer using whisper.cpp. The program and the speech model are not stored in the repo (they are large). This script fetches them for you, once.

### What it does

1. Downloads two files over HTTPS into a temporary folder: the whisper.cpp program (about 9 MB) and the speech model `ggml-base.en.bin` (about 148 MB). About 160 MB in total, one time.
2. Checks each file's size and SHA-256 fingerprint against values written in the script. If either differs, it deletes the download, stops with an error, and installs nothing.
3. Only after both files check out, it copies `whisper-cli.exe`, its DLLs and the model into `%APPDATA%\dev.aurion.desktop\voice\`.
4. Deletes the temporary folder and prints `Voice is set up.`

It never runs anything it downloaded, and it only unpacks `whisper-cli.exe` and `.dll` files from the zip (an archive with odd paths such as `..` is refused outright).

### How to run it

Windows blocks `.ps1` scripts by default, so a plain double-click or `.\tools\fetch-whisper.ps1` may be refused. This command allows just this one run, without changing any system setting:

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.ps1
```

(`pwsh -NoProfile -File tools\fetch-whisper.ps1` also works if you have PowerShell 7.)

Options:

- `-VerifyOnly` checks the files already in the voice folder against the pinned values and downloads nothing. Exit code 1 means something is missing or wrong.
- `-Model small.en` installs the larger `ggml-small.en.bin` (about 488 MB, more accurate) next to the base model. AURION currently reads `ggml-base.en.bin` only, so the small model is not used until the app is changed to look for it.

### The manual check

After a real run, a person confirms it worked:

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.ps1 -VerifyOnly
```

It should print `OK` for the model and `whisper-cli.exe`, then a line saying the model is verified and `whisper-cli.exe` is present (the exe and DLLs are not hash-checked). You can also compare by hand:

```
Get-FileHash "$env:APPDATA\dev.aurion.desktop\voice\ggml-base.en.bin" -Algorithm SHA256
```

The result must equal the `Sha256` for `base.en` at the top of `fetch-whisper.ps1`.

### Updating to a newer version

Edit the one marked block at the top of `fetch-whisper.ps1` (URL, size, SHA-256). Nothing else needs to change. The URLs, sizes and hashes can never come from parameters or environment variables, on purpose. (The only environment variable the script reads is `AURION_VOICE_DIR`, which just chooses the folder to install into.)

### Self-test

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.tests.ps1
```

Uses local fixtures and temporary folders only; no network, and it never touches your real voice folder. (Setting the `AURION_VOICE_DIR` environment variable points the script at a different voice folder; the self-test uses it.)
