# Third-party software and models

Dekiru's own code is MIT (see [LICENSE](LICENSE)). It builds on the following.

## Libraries

Rust dependencies are listed in `Cargo.lock`. `cargo deny check licenses` (see `deny.toml`, run in
CI) keeps every one of them on the allowed list. The main ones:

| Library | Licence | Used for |
|---|---|---|
| [Rune](https://github.com/anomalyco/rune) | MIT | Native UI, video, audio and the voice unit. |
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | Apache-2.0 | Speech recognition, text to speech, voice activity detection. |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) (linked by sherpa-onnx) | MIT | Runs every model. |
| [ort](https://github.com/pykeio/ort) | MIT OR Apache-2.0 | Runs the command model on that ONNX Runtime. |
| [tokenizers](https://github.com/huggingface/tokenizers) | Apache-2.0 | The command model's tokenizer. |
| [rusqlite](https://github.com/rusqlite/rusqlite) with bundled SQLite | MIT, public domain | Storage. |

## Models

The app doesn't contain any of these. It downloads them when you set up voice or choose a voice,
and each download includes its own licence or model card. The command model is built by
`tools/commands` and isn't distributed yet.

| Model | Licence (per its download) | Role |
|---|---|---|
| NVIDIA Parakeet TDT 0.6B v2 (sherpa-onnx int8 export) | CC BY 4.0 | Speech to text. |
| Silero VAD | MIT | Finding speech. |
| Piper voices | Per voice: see each voice's `MODEL_CARD`. They range from public domain and CC BY 4.0 to licences limited to non-commercial use (for example Ryan, CC BY-NC-SA 4.0; Lessac, the Blizzard 2013 licence). | Text to speech. |
| Kokoro multi-lang v1.0 (and its lexicons) | Apache-2.0 | Text to speech, and the pronunciation dictionary used with Piper. |
| Supertonic 3 | OpenRAIL-M (model), MIT (sample code) | Text to speech. |
| Laya (`convaiinnovations/laya`, multilingual) | Apache-2.0 | Base of the command model, `kb-commands-v1`. |

The command model's training data includes speech made with Piper (Amy, Lessac, Alan),
Supertonic 3 and Kokoro voices, then transcribed by Parakeet (see
[docs/command-model.md](docs/command-model.md)). Check those voices' terms before using a model
trained this way commercially.
