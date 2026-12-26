# tools/commands

Builds `kb-commands-v1`, the model that works out which voice command was meant. The design, the
results and the full walkthrough are in [docs/command-model.md](../../docs/command-model.md).

```sh
tools/commands/train.sh                 # from the committed data, about 20 minutes on an M-series Mac
FRESH_DATA=1 tools/commands/train.sh    # regenerate the data as well (downloads ~1 GB of speech models, +40 minutes)
```

| File | Role |
|---|---|
| `train.sh` | The whole pipeline, start to finish. |
| `requirements.txt` | The exact Python 3.12 environment the shipped model was trained in. |
| `common.py` | The prompt: commands for each screen, their descriptions, how state and question are written (`SHORT=1`: terse). |
| `gen.py` | Template training phrases, balanced per screen and command, with test-set phrases removed. |
| `fetch_models.sh` | Downloads the speech models the round trip uses, and writes `piper-lexicon.txt` with `piper_lexicon.py`. |
| `roundtrip/` | Rust: speaks each phrase with the app's voices, adds noise, and writes down what Parakeet hears. A workspace member, so CI keeps it building. |
| `data/train-text.tsv`, `data/train-heard.tsv` | The training data the shipped model was trained on (`screen`, `heard`, `want`; the heard file adds the original phrase and the voice). |
| `finetune_laya.py` | Fine-tunes Laya (pinned revision) on the data. |
| `eval.py` | Scores a checkpoint, or a baseline, on the `cases.json` test sets. |
| `export_small.py` | Cuts the vocabulary to English, and exports fp32, 8-bit and 4-bit ONNX. |
| `bundle.py` | Writes the folder the app loads: `model.onnx`, `tokenizer.json`, `vocab_map.bin`, `decider.json`. |
| `cases.json`, `add_tests.py` | The test sets (`tune`, `held`, `real`, `wide`), and the script that regenerates `real` and `wide`. |
| `finetune_nli.py` | The ModernBERT NLI baseline the decision model was compared against. |

Run Python with `-I`, as the scripts do, so nothing from the current directory gets imported.
