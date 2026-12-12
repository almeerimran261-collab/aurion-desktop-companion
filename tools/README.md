# Tools

## fetch-whisper.ps1: set up offline voice

Milo recognizes your speech on your own computer using whisper.cpp. The program and the speech model are not stored in the repo (they are large). This script fetches them for you, once.

### What it does

1. Downloads two files over HTTPS into a temporary folder: the whisper.cpp program (about 9 MB) and the speech model `ggml-base.en.bin` (about 148 MB). About 160 MB in total, one time.
2. Checks each file's size and SHA-256 fingerprint against values written in the script. If either differs, it deletes the download, stops with an error, and installs nothing.
3. Only after both files check out, it copies `whisper-cli.exe`, its DLLs and the model into `%APPDATA%\dev.milo.desktop\voice\`.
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
- `-Model small.en` installs the larger `ggml-small.en.bin` (about 488 MB, more accurate) next to the base model. Milo currently reads `ggml-base.en.bin` only, so the small model is not used until the app is changed to look for it.

### The manual check

After a real run, a person confirms it worked:

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.ps1 -VerifyOnly
```

It should print `OK` for the model and `whisper-cli.exe`, then a line saying the model is verified and `whisper-cli.exe` is present (the exe and DLLs are not hash-checked). You can also compare by hand:

```
Get-FileHash "$env:APPDATA\dev.milo.desktop\voice\ggml-base.en.bin" -Algorithm SHA256
```

The result must equal the `Sha256` for `base.en` at the top of `fetch-whisper.ps1`.

### Updating to a newer version

Edit the one marked block at the top of `fetch-whisper.ps1` (URL, size, SHA-256). Nothing else needs to change. The URLs, sizes and hashes can never come from parameters or environment variables, on purpose. (The only environment variable the script reads is `MILO_VOICE_DIR`, which just chooses the folder to install into.)

### Self-test

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-whisper.tests.ps1
```

Uses local fixtures and temporary folders only; no network, and it never touches your real voice folder. (Setting the `MILO_VOICE_DIR` environment variable points the script at a different voice folder; the self-test uses it.)

## fetch-voice.ps1: set up the natural speaking voice

Milo can speak with Kokoro, a small voice model that runs on your own computer. Without it, Milo uses the Windows voice. The model is not stored in the repo. This script fetches it for you, once.

### What it does

1. Downloads one archive over HTTPS into a temporary folder: `kokoro-int8-multi-lang-v1_0.tar.bz2` from the sherpa-onnx releases (132,353,410 bytes, about 132 MB).
2. Checks its size and SHA-256 fingerprint against values written in the script. If either differs, it deletes the download, stops with an error, and installs nothing.
3. Lists the archive with Windows' built-in `tar.exe` and refuses the whole archive if any entry name is absolute, contains `..` or contains a drive colon.
4. Extracts only six files by name and checks each one's size: `model.int8.onnx` (114,202,993 bytes), `voices.bin` (28,200,960 bytes), `tokens.txt` (687 bytes), `lexicon-us-en.txt` (5,956,885 bytes), `lexicon-gb-en.txt` (6,366,635 bytes) and `LICENSE` (11,358 bytes). It installs them into `%APPDATA%\dev.milo.desktop\voice\kokoro\`.
5. Deletes `%APPDATA%\dev.milo.desktop\voice\kokoro-loading.marker` if it is there (see below), deletes the temporary folder and prints `Voice is set up.`

If Milo was closed or crashed while it was loading the natural voice, it leaves `kokoro-loading.marker` in the voice folder and keeps the Windows voice at its next start, so a damaged install cannot stop Milo from starting. Settings then says so. Running this script again (successfully) deletes the marker; deleting the file by hand also lets Milo try the natural voice again.

The install is all or nothing: files already there are set aside first, and if anything fails they are all put back and any new file is removed. It looks for `tar.exe` before downloading, so a missing one stops it at once. It never runs anything it downloaded. The archive also holds an `espeak-ng-data` folder (GPL-3.0); it is never extracted or copied, and Milo does not use it.

### How to run it

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-voice.ps1
```

Then pick a voice in Milo's Settings.

Options:

- `-VerifyOnly` checks the six installed files' sizes and downloads nothing. Exit code 1 means something is missing or wrong. Only the downloaded archive is hash-checked (at install); the installed files are checked by size.

### Updating to a newer version

Edit the one marked block at the top of `fetch-voice.ps1` (URL, size, SHA-256, file sizes), and the matching sizes in `PINNED_SIZES` in `crates/voice/src/kokoro.rs` (Milo refuses files of any other size). As with `fetch-whisper.ps1`, none of these can come from parameters or environment variables. (The only environment variable the script reads is `MILO_VOICE_DIR`, which chooses the voice folder; the files go in its `kokoro` subfolder.)

### Self-test

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-voice.tests.ps1
```

Uses small local fixture archives (built with `tar.exe`) and temporary folders only; no network, and it never touches your real voice folder.
