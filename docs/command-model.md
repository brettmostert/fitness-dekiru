# Command model

When the coach hears something, Parakeet turns it into text. A small **decision model** then
picks which command was meant, out of the commands that make sense on the screen at that moment,
and says how sure it is. This is what lets a tired "that's me, I'm done" end a set, and lets
"Alexa, play some music" be ignored.

The model is `kb-commands-v1`: [Laya](https://huggingface.co/convaiinnovations/laya)
(multilingual, built on mmBERT-base, Apache-2.0) fine-tuned on workout commands, cut down to an
English vocabulary and quantized to 4 bits. It's 174 MB and answers in about 125 ms on 4 CPU
threads.

All the code that builds it is in [`tools/commands/`](../tools/commands). This page explains the
design, then how to rebuild it step by step.

## Why a decision model rather than an LLM

A decision model only ranks the options it's given. It can't produce free text, and it gives a
calibrated confidence. That suits voice commands: a small fixed set of actions, a need to know
when to ask "did you mean…?" rather than act, and a budget of phone hardware with no network.
Small LLMs and NLI classifiers (ModernBERT zero-shot) were compared on the same test sets before
choosing Laya. `finetune_nli.py` and the `nli-*` options in `eval.py` are kept so that comparison
can be repeated.

## How the model is asked

Each request is one sequence in Laya's layout:

```
[CLS] choice question: Which command? [SEP] [MASK] key: description [MASK] key: description … [SEP] state [SEP]
```

- **The options** are the commands for the current phase (`common.PHASE`), plus the ones valid
  everywhere (`common.COMMON`), each with a short description (`common.SHORT_DESC`). Examples:
  `end_set` (finished set), `log` (says reps or weight), `start`, `pause`, `resume`, `skip`,
  `undo`, `more_rest`, `switch_side`, `effort`, `end_workout`, `tell_whats_next`,
  `tell_time_left`, `tell_current_exercise`, `stop_listening`, `not_for_coach`.
- **The state** is `{screen}. Heard: "{heard}"`. The screen description comes from
  `dekiru_core::coach::screen_line`, for example
  `Set in progress: Two-hand swing, set 2 of 4, target 12-15 reps, 16 kg`. **The model learned
  these exact sentence shapes: if you change `screen_line`, regenerate the data and retrain.**
  A test in `dekiru-core` pins the current shapes.
- **The outputs** are a score for each `[MASK]`. Softmax with the temperature from `decider.json`
  gives the probabilities. The app then acts, asks, or ignores (thresholds in
  [voice.md](voice.md#from-words-to-a-command)).

The app reads the prompt pieces from `decider.json` in the model folder, so the runtime always
asks exactly as the model was trained.

## Training data

- **`gen.py`** writes template phrases per screen and command, balanced across phases and
  commands: plain commands, tired and rambling ones, numbers said in words and digits, side
  chatter, and things meant for someone else. It uses different exercise names from the test
  set, and drops any phrase that matches a test phrase, so the test stays held out. Seed 1 gave
  3,090 phrases (`data/train-text.tsv`).
- **`roundtrip`** (a small Rust tool in the workspace) speaks every phrase with the app's own
  voices and writes down what Parakeet hears back, so the model learns real recognition mistakes
  ("start" heard as "stun", "set" as "said"). Each phrase gets one random voice from:
  - Piper Amy, Lessac and Alan;
  - Supertonic 3 (random speaker);
  - Kokoro v1.0 (random speaker);

  at speed 0.85 to 1.2, at a random volume, with background noise from 8 dB to 40 dB SNR. The
  output is `data/train-heard.tsv`, with the original phrase and the voice recorded for each line.
- The two together (6,180 lines) are the training set. Both files are committed, so retraining
  doesn't need the 40-minute round trip.

## Test sets (`cases.json`)

| Set | Size | What it is |
|---|---|---|
| `tune` | 24 | Phrases used while choosing models and prompts. |
| `held` | 30 | Held-out phrases of the same kind. |
| `real` | 24 | Real recordings from using the app, as Parakeet heard them, labelled from what the coach had just said. |
| `wide` | 100 | Hand-written phrasings unlike the templates: tired, rambling, partial, misheard. |

`add_tests.py` regenerates `real` and `wide`.

## Fine-tuning

`finetune_laya.py` uses Laya's own trainer:

- base: the `multilingual` checkpoint of `convaiinnovations/laya`, pinned to revision
  `ed6524f5ce8961e6b8dbd25004fa9b8ac8e80ec5`;
- 3 epochs, micro-batch 8 with gradient accumulation 2, soft cross-entropy;
- options shuffled in every example, so the model can't learn positions;
- runs on Apple's GPU (`mps`), about 15 minutes on an M-series Mac.

`SHORT=1` selects the short prompt (terse option descriptions). It halves the time per decision
compared with full sentences, with the same accuracy. Every step (`gen`, `finetune`, `eval`,
`export`, `bundle`) must run with the same `SHORT` setting. `train.sh` sets it.

## Export for phones (`export_small.py`)

1. **Cut the vocabulary.** mmBERT's 256k-token vocabulary is mostly other languages. The export
   keeps the special and byte tokens, every token that English words from the Kokoro lexicon use
   (plain, after a space, after `"` or `(`, with trailing punctuation), and every token in the
   training text and prompts. That leaves about 93k. The tokenizer stays as it is: `vocab_map`
   maps its ids to the kept embedding rows, and dropped ids go to unk.
2. **Quantize the weights only, to 4 bits**, in blocks of 32 (ONNX `MatMulNBits` for the
   matrices, `GatherBlockQuantized` for the embeddings), keeping the decision head at fp32.
   Plain dynamic int8 quantization (activations too) lost up to 9 points of accuracy. Weight-only
   quantization is lossless, and 4-bit is as good as 8-bit.

`bundle.py` then writes the folder the app loads:

| File | What |
|---|---|
| `model.onnx` | The 4-bit export. |
| `tokenizer.json` | The tokenizer, with the 48-token truncation the checkpoint had baked in removed (it silently cut off options). |
| `vocab_map.bin` | Tokenizer id to kept row, little-endian int32. |
| `decider.json` | The prompt as trained (state template, question, option descriptions), the commands for each screen, and the temperature. |

## Running it in the app (`app/src/decide.rs`)

- ONNX Runtime comes from sherpa-onnx's static build (1.28.2, which has the `MatMulNBits` and
  `GatherBlockQuantized` ops), not from a second copy. `ort` 2.0.0-rc.15 is built with its own
  linking turned off (`alternative-backend`): the app passes it `OrtGetApiBase()` from the
  already-linked library. The crate has to `use sherpa_onnx` so the linker keeps it.
- ONNX Runtime allows one environment per process. It's created once and shared, because the
  coach restarts when the voice changes or the audio device comes back.
- `tokenizers` is built in pure Rust (`fancy-regex`, no Oniguruma), so it cross-compiles for
  Android.
- The option heads are cached for each set of options. Only the state part changes per phrase.

## Results (`kb-commands-v1`)

| | tune | held | real | wide | 4 threads | 1 thread |
|---|---|---|---|---|---|---|
| ONNX, 4-bit, CPU | 88% | 90% | 75% | 81% | 125 ms | 415 ms |
| PyTorch checkpoint | 92% | 90% | 75% | 84% | | |

Rust and Python give identical scores on the same inputs.

Known weaknesses:

- Counting out loud ("one, two, three") can read as `end_set`.
- Some phrasings fall outside the templates: "thirty more" is taken as `log`, and "is my rest
  nearly over" as `more_rest`.

More varied templates and more real recordings in `cases.json` are the way to improve it.

## Rebuilding it

You need Python 3.12 and [uv](https://docs.astral.sh/uv/). The whole pipeline is one script:

```sh
tools/commands/train.sh                 # uses the committed data/train-*.tsv
FRESH_DATA=1 tools/commands/train.sh    # also regenerates the data
```

It creates `tools/commands/.venv` from `requirements.txt` (the exact environment the shipped
model was built in), works in `target/command-model/` (override with `OUT=`), and ends with
`target/command-model/kb-commands-v1`. Step by step, it does this:

```sh
cd tools/commands
uv venv --python 3.12 .venv && uv pip install --python .venv/bin/python -r requirements.txt
export SHORT=1 USE_TF=0 PYTORCH_ENABLE_MPS_FALLBACK=1 OUT=../../target/command-model

# Data (or copy data/train-text.tsv and data/train-heard.tsv to $OUT):
./fetch_models.sh $OUT/models                           # Parakeet, 3 Piper voices, Supertonic 3, Kokoro; piper-lexicon.txt
.venv/bin/python -I gen.py $OUT/train-text.tsv 1        # templates, seed 1
cargo run --release -p roundtrip -- $OUT/models/tts $OUT/models/asr $OUT/train-text.tsv $OUT/train-heard.tsv
{ cat $OUT/train-text.tsv; cut -f1-3 $OUT/train-heard.tsv; } > $OUT/train-both.tsv

# Model:
.venv/bin/python -I finetune_laya.py $OUT/train-both.tsv laya-multi $OUT/ckpt 3
.venv/bin/python -I eval.py $OUT/ckpt                   # prints tune / held / real / wide
.venv/bin/python -I export_small.py $OUT/ckpt $OUT/onnx lexicon-us-en.txt $OUT/train-both.tsv
.venv/bin/python -I bundle.py $OUT/ckpt $OUT/onnx $OUT/kb-commands-v1
```

Training on the GPU isn't bit-for-bit deterministic, so a rebuilt model can score a point or two
differently. Check `eval.py`'s numbers against the table above. The shipped bundle's SHA-256
sums, for checking a copy:

```
4805f09bb5f04eb67c400e3b2f36fa246e038240e8c225427c414f7659e4106b  model.onnx
e977adcc6faffc532cb774decca6a9e4f44ad6075930d625dee7cb1ac3aa6121  tokenizer.json
1e73e73d7012c66ae1e2ca61f085dbbfc76daa1ac57c0a8e1c70701d3e3faffb  vocab_map.bin
427812e5695d4bbca4f6c550a8e86d50a2a6f087e2ce78e4ed0272b1e3ece221  decider.json
```

## Installing it

Copy the folder into the app's models folder, then restart voice (or the app):

```sh
cp -R target/command-model/kb-commands-v1 "$HOME/Library/Application Support/app.dekiru/models/"
cargo test -p dekiru -- --ignored understands_tired_phrasing   # with DEKIRU_MODELS pointing at that folder
```

`voice.log` says `models loaded … with the command model` when it's picked up. Without the model,
the coach falls back to the `dekiru-core` grammar, which handles the plain commands.

**Not done yet:** hosting the bundle somewhere the app can download it, like the speech models.
Until then it has to be built or copied in by hand.
