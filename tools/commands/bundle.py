"""Bundle a trained command model for the app: the folder the app downloads as kb-commands-v1.

usage: [SHORT=1] python -I bundle.py <checkpoint_dir> <onnx_dir> <out_dir>
Writes model.onnx (the 4-bit export), tokenizer.json (no baked-in truncation), vocab_map.bin
(int32 little-endian) and decider.json (the prompt as trained, commands per screen, temperature).
Run with the same SHORT setting the model was trained with.
"""
import json
import os
import shutil
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import common  # noqa: E402


def main():
    ckpt, onnx_dir, out = sys.argv[1], sys.argv[2], sys.argv[3]
    os.makedirs(out, exist_ok=True)
    shutil.copy(os.path.join(onnx_dir, "laya.w4.onnx"), os.path.join(out, "model.onnx"))
    tok = json.load(open(os.path.join(ckpt, "tokenizer", "tokenizer.json"), encoding="utf-8"))
    tok["truncation"] = None
    json.dump(tok, open(os.path.join(out, "tokenizer.json"), "w", encoding="utf-8"), ensure_ascii=False)
    np.load(os.path.join(onnx_dir, "vocab_map.npy")).astype("<i4").tofile(os.path.join(out, "vocab_map.bin"))
    cfg = json.load(open(os.path.join(ckpt, "rl_agent_config.json")))
    q = common.question("Resting")
    state = common.state("{screen}", "{heard}")
    descs = common.SHORT_DESC if common.SHORT else {k: "The person " + v for k, v in common.DESC.items()}
    decider = {
        "state": state,
        "instructions": q["instructions"],
        "options": descs,
        "phases": [[p, opts] for p, opts in common.PHASE.items()],
        "common": common.COMMON,
        "temperature": cfg["temperature"][0],
    }
    json.dump(decider, open(os.path.join(out, "decider.json"), "w"), indent=1)
    for f in sorted(os.listdir(out)):
        print(f"{f}: {os.path.getsize(os.path.join(out, f)) / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
