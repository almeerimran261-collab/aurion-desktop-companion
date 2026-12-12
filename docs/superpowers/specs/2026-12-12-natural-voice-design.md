# Natural voice design (2026-12-12)

Status: approved by the team on 2026-12-12. Builds on the island branch.

## Why
Milo's spoken replies use the Windows system voice, which sounds robotic. The team wants a human-sounding voice that works offline on an 8 GB laptop with no GPU, with 2 to 3 choices.

## Decisions
- **Engine:** the official `sherpa-onnx` Rust crate (Apache-2.0, 2.0.x, which no longer contains the GPL espeak-ng), linked into Milo so the model stays loaded.
- **Model:** Kokoro-82M int8 (`kokoro-int8-multi-lang-v1_0`, Apache-2.0, 132 MB download). The `espeak-ng-data` folder in its archive is NOT installed and NOT used (GPL-3.0). Pronunciation comes from the shipped `lexicon-us-en.txt` and `lexicon-gb-en.txt`.
- **Voices (a setting):** Heart (US woman, speaker 3), Adam (US man, speaker 11), Emma (UK woman, speaker 21). Default Heart.
- **Fallback:** if the model files are not installed or fail to load, Milo keeps the Windows system voice and Settings says so and why. Never pretend the natural voice is in use.
- **Install:** `tools/fetch-voice.ps1`, like `fetch-whisper.ps1`: downloads the model archive over HTTPS, checks size and SHA-256 (`72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653`, 132353410 bytes), extracts only the needed files into `%APPDATA%\dev.milo.desktop\voice\kokoro\`, runs nothing it downloaded.
- **Settings window:** Voice dropdown, Preview button, one status line. Only the Settings window may use the voice commands; the island and the language model may not.
- **Licences:** a third-party notice for Kokoro and sherpa-onnx (both Apache-2.0).

## Non-goals
More voices, speed or pitch controls, in-app download, streaming playback, other languages.

## Known risks
Speed after the first load is unmeasured (report it). The lexicon-only pronouncer may skip unusual words. The crate downloads a prebuilt library at build time (set `SHERPA_ONNX_LIB_DIR` or `SHERPA_ONNX_ARCHIVE_DIR` to build offline).

## Safety
Speech stays optional, stoppable (`stop`, Esc, hide) and bounded by the existing 300 character cap. No new way to run commands. The voice name is a closed list, never free text.
