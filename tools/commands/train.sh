#!/bin/sh
# Rebuilds the command model folder kb-commands-v1 from scratch. See docs/command-model.md.
#
#   tools/commands/train.sh                 # from the committed training data (about 20 min on an M-series Mac)
#   FRESH_DATA=1 tools/commands/train.sh    # also regenerate it: templates, then speak and transcribe (+40 min)
#
# Writes $OUT/kb-commands-v1 (OUT defaults to target/command-model). Copy that folder into the
# app's models folder (~/Library/Application Support/app.dekiru/models) to use it.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
OUT=${OUT:-$ROOT/target/command-model}
PY=$HERE/.venv/bin/python
CARGO=${CARGO:-$( [ -x "$HOME/.cargo/bin/cargo" ] && echo "$HOME/.cargo/bin/cargo" || echo cargo )}
# The shipped model uses the short prompt (terse option descriptions): every step must agree.
export SHORT=1 USE_TF=0 PYTORCH_ENABLE_MPS_FALLBACK=1
export HF_HOME="${HF_HOME:-$OUT/hf}"
mkdir -p "$OUT"

if [ ! -x "$PY" ]; then
  uv venv --python 3.12 "$HERE/.venv"
  uv pip install --python "$PY" -r "$HERE/requirements.txt"
fi

if [ "${FRESH_DATA:-0}" = 1 ]; then
  "$HERE/fetch_models.sh" "$OUT/models"
  "$PY" -I "$HERE/gen.py" "$OUT/train-text.tsv" 1
  "$CARGO" run --release -p roundtrip -- "$OUT/models/tts" "$OUT/models/asr" "$OUT/train-text.tsv" "$OUT/train-heard.tsv"
else
  cp "$HERE/data/train-text.tsv" "$HERE/data/train-heard.tsv" "$OUT/"
fi
# Template phrases as written, plus the same phrases as Parakeet heard them spoken.
{ cat "$OUT/train-text.tsv"; cut -f1-3 "$OUT/train-heard.tsv"; } > "$OUT/train-both.tsv"

"$PY" -I "$HERE/finetune_laya.py" "$OUT/train-both.tsv" laya-multi "$OUT/ckpt" 3
"$PY" -I "$HERE/eval.py" "$OUT/ckpt"

LEX=$OUT/lexicon-us-en.txt
[ -f "$LEX" ] || curl -fL --retry 3 -o "$LEX" https://huggingface.co/csukuangfj/kokoro-multi-lang-v1_0/resolve/main/lexicon-us-en.txt
"$PY" -I "$HERE/export_small.py" "$OUT/ckpt" "$OUT/onnx" "$LEX" "$OUT/train-both.tsv"
"$PY" -I "$HERE/bundle.py" "$OUT/ckpt" "$OUT/onnx" "$OUT/kb-commands-v1"
echo "Built $OUT/kb-commands-v1"
