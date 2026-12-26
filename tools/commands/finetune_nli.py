"""Fine-tune a ModernBERT zero-shot (NLI) model on the generated command phrases.

Each phrase becomes premise/hypothesis pairs: the right command is "entailment", the others in
that phase "not_entailment". The model stays a zero-shot classifier, so new commands can still
be described in words later.

usage: python -I finetune_nli.py <train.tsv> <nli-base | nli-large> <out_dir> [epochs]
"""
import os
import random
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import torch
from common import DESC, options  # noqa: E402
from transformers import AutoModelForSequenceClassification, AutoTokenizer

REPO = {"nli-base": "MoritzLaurer/ModernBERT-base-zeroshot-v2.0", "nli-large": "MoritzLaurer/ModernBERT-large-zeroshot-v2.0"}


def premise(screen, heard):
    return f'During a kettlebell workout ({screen}), the person said: "{heard}"'


def hypothesis(opt):
    return f"The person {DESC[opt]}."


def main():
    tsv, base, out = sys.argv[1], sys.argv[2], sys.argv[3]
    epochs = int(sys.argv[4]) if len(sys.argv) > 4 else 2
    negatives = 4
    r = random.Random(0)
    tok = AutoTokenizer.from_pretrained(REPO[base])
    model = AutoModelForSequenceClassification.from_pretrained(REPO[base])
    ent = model.config.label2id.get("entailment", 0)
    not_ent = 1 - ent
    pairs = []
    for line in open(tsv):
        screen, heard, want = line.rstrip("\n").split("\t")
        p = premise(screen, heard)
        pairs.append((p, hypothesis(want), ent))
        others = [o for o in options(screen) if o != want]
        for o in r.sample(others, min(negatives, len(others))):
            pairs.append((p, hypothesis(o), not_ent))
    print(f"{len(pairs)} pairs, entailment label {ent}")
    dev = torch.device("mps" if torch.backends.mps.is_available() else "cpu")
    model.to(dev).train()
    opt = torch.optim.AdamW(model.parameters(), lr=2e-5 if base == "nli-base" else 1e-5, weight_decay=0.01)
    batch = 16
    steps = epochs * (len(pairs) + batch - 1) // batch
    sched = torch.optim.lr_scheduler.LambdaLR(opt, lambda s: min(1.0, s / (0.06 * steps)) * max(0.0, 1 - s / steps))
    t, step = time.time(), 0
    for ep in range(epochs):
        r.shuffle(pairs)
        total = 0.0
        for i in range(0, len(pairs), batch):
            chunk = pairs[i:i + batch]
            enc = tok([a for a, _, _ in chunk], [b for _, b, _ in chunk], padding=True, truncation=True,
                      max_length=128, return_tensors="pt").to(dev)
            labels = torch.tensor([c for _, _, c in chunk], device=dev)
            loss = model(**enc, labels=labels).loss
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
            sched.step()
            opt.zero_grad()
            total += loss.item()
            step += 1
            if step % 200 == 0:
                print(f"epoch {ep + 1} step {step}/{steps} loss {total / (i // batch + 1):.4f} {time.time() - t:.0f} s", flush=True)
    model.save_pretrained(out)
    tok.save_pretrained(out)
    print(f"trained in {time.time() - t:.0f} s -> {out}")


if __name__ == "__main__":
    main()
