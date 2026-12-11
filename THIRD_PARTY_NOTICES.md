# Third-party notices

Milo's own code is covered by this repository's licence. The natural speaking voice uses the following projects. Their files are not stored in this repo; `tools/fetch-voice.ps1` downloads the model on your computer.

## Kokoro-82M

- What: the text-to-speech model and voices (installed as `model.int8.onnx`, `voices.bin`, `tokens.txt` and the lexicons, from the sherpa-onnx `kokoro-int8-multi-lang-v1_0` package).
- Author: hexgrad
- Licence: Apache-2.0
- Source: https://huggingface.co/hexgrad/Kokoro-82M

The package's own `LICENSE` file is installed next to the model in `%APPDATA%\dev.milo.desktop\voice\kokoro\`.

## sherpa-onnx

- What: the runtime that runs the model on your computer.
- Author: the k2-fsa project
- Licence: Apache-2.0
- Source: https://github.com/k2-fsa/sherpa-onnx

## espeak-ng (deliberately not used)

The model package also contains an `espeak-ng-data` folder. espeak-ng is licensed under the GPL, so Milo does not install it, ship it or load it. Pronunciation comes from the Apache-2.0 lexicon files instead, which is why a few unusual words may be respelled or skipped.
