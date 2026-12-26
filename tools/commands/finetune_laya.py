"""Fine-tune a Laya checkpoint on the generated command phrases.

usage: python -I finetune_laya.py <train.tsv> <base: laya | laya-multi> <out_dir> [epochs]
"""
import json
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from common import question, state  # noqa: E402

# The Laya weights kb-commands-v1 was trained from.
LAYA_REVISION = "ed6524f5ce8961e6b8dbd25004fa9b8ac8e80ec5"


def to_jsonl(tsv, path):
    with open(tsv) as f, open(path, "w") as out:
        for line in f:
            screen, heard, want = line.rstrip("\n").split("\t")
            out.write(json.dumps({"state": state(screen, heard), "questions": {"command": question(screen)},
                                  "expected": {"command": want}}) + "\n")


def main():
    tsv, base, out = sys.argv[1], sys.argv[2], sys.argv[3]
    epochs = int(sys.argv[4]) if len(sys.argv) > 4 else 3
    from huggingface_hub import snapshot_download
    from laya.train import TrainConfig, finetune

    sub = {"laya": None, "laya-multi": "multilingual"}[base]
    root = snapshot_download("convaiinnovations/laya", revision=LAYA_REVISION,
                             allow_patterns=None if sub is None else [f"{sub}/*"])
    model_dir = root if sub is None else os.path.join(root, sub)
    data = out + ".jsonl"
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    to_jsonl(tsv, data)
    cfg = TrainConfig(epochs=epochs, micro_batch=8, grad_accum=2, loss="soft-ce",
                      shuffle_options=("choice",), log_every=50)
    t = time.time()
    summary = finetune(data, model_dir, out, cfg, device="mps")
    print(json.dumps({k: v for k, v in summary.items() if not isinstance(v, (list, dict)) or k in ("eval",)},
                     indent=1, default=str)[:3000])
    print(f"trained in {time.time() - t:.0f} s -> {out}")


if __name__ == "__main__":
    main()
