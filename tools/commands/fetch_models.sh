#!/bin/sh
# Downloads the speech models the training round trip speaks and listens with, into <dir>/tts and
# <dir>/asr (about 1 GB), and writes <dir>/tts/piper-lexicon.txt. See docs/command-model.md.
#   usage: fetch_models.sh <dir>
set -eu
DIR=${1:?usage: fetch_models.sh <dir>}
HERE=$(cd "$(dirname "$0")" && pwd)
PY=${PY:-$HERE/.venv/bin/python}
REL=https://github.com/k2-fsa/sherpa-onnx/releases/download
mkdir -p "$DIR/tts" "$DIR/asr"

get() { # <release folder> <name> <into>
  if [ -d "$3/$2" ]; then return; fi
  echo "downloading $2"
  curl -fL --retry 3 "$REL/$1/$2.tar.bz2" | tar -xj -C "$3"
}

get asr-models sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8 "$DIR/asr"
for v in en_US-amy-medium en_US-lessac-medium en_GB-alan-medium; do
  get tts-models "vits-piper-$v" "$DIR/tts"
done
get tts-models sherpa-onnx-supertonic-3-tts-int8-2026-05-11 "$DIR/tts"
get tts-models kokoro-int8-multi-lang-v1_0 "$DIR/tts"
# v1_1 only for its lexicon, which piper-lexicon.txt was made from.
get tts-models kokoro-int8-multi-lang-v1_1 "$DIR/tts"
"$PY" -I "$HERE/piper_lexicon.py" "$DIR/tts/kokoro-int8-multi-lang-v1_1" "$DIR/tts/vits-piper-en_US-lessac-medium" "$DIR/tts/piper-lexicon.txt"
