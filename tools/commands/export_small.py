"""Export a fine-tuned Laya checkpoint for phones: English-only vocabulary, int8 transformer.

usage: python -I export_small.py <checkpoint_dir> <out_dir> <lexicon.txt> <text files...>

- The vocabulary is cut to the tokens that English words, our phrases and prompts use. The
  tokenizer stays as it is; vocab_map.npy maps its ids to the kept rows (dropped ones -> unk).
- laya.onnx: fp32. laya.w8.onnx / laya.w4.onnx: weight-only 8 / 4 bit in blocks of 32 (embeddings
  too), decision head fp32. laya.q8all.onnx: plain dynamic int8 (activations too), for comparison.
"""
import os
import sys

import numpy as np
import torch
from laya.train import load_checkpoint

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)


class Wrap(torch.nn.Module):
    def __init__(self, m):
        super().__init__()
        self.m = m

    def forward(self, input_ids, attention_mask, marker_pos, marker_mask, qtype):
        return self.m(input_ids, attention_mask, marker_pos, marker_mask, qtype)


def kept_ids(tok, lexicon, texts):
    keep = set(tok.all_special_ids)
    for t in tok.convert_tokens_to_ids([f"<0x{b:02X}>" for b in range(256)]):
        if t is not None and t != tok.unk_token_id:
            keep.add(t)
    words = [l.split(" ", 1)[0] for l in open(lexicon, encoding="utf-8") if l.strip()]
    words += [str(n) for n in range(1000)] + list(".,?!;:'\"()-–—…/&%+*=#@")
    batch = []
    for w in words:
        # Start of text, after a space, and straight after a quote or bracket (a different token).
        for v in (w, w.capitalize()):
            batch += [v, " " + v, '"' + v, "(" + v, v + '."', v + '?"', v + '!"', v + ',"', v + "...", v + "…"]
    for path in texts:
        batch += [l.rstrip("\n") for l in open(path, encoding="utf-8")]
    import common
    from common import DESC, PHASE, SHORT_DESC, question, state
    for short in (False, True):
        common.SHORT = short
        for p in PHASE:
            screen = p
            batch.append(state(screen, "x"))
            q = question(screen)
            batch += [q["instructions"], *q["criteria"].keys(), *q["criteria"].values()]
    batch += list(DESC.values()) + list(SHORT_DESC.values())
    for i in range(0, len(batch), 4096):
        for ids in tok(batch[i:i + 4096], add_special_tokens=False)["input_ids"]:
            keep.update(ids)
    # The head's own marker/separator tokens are added by laya at encode time; keep them all.
    for name in tok.get_vocab():
        if name.startswith("[") and name.endswith("]") or name.startswith("<") and name.endswith(">") and len(name) < 24:
            keep.add(tok.convert_tokens_to_ids(name))
    return sorted(keep)


def main():
    ckpt, out, lexicon, texts = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
    os.makedirs(out, exist_ok=True)
    model, tok, cfg = load_checkpoint(ckpt)
    model.eval()
    keep = kept_ids(tok, lexicon, texts)
    emb = model.encoder.embeddings.tok_embeddings
    old = emb.weight.shape[0]
    unk = keep.index(tok.unk_token_id) if tok.unk_token_id in keep else 0
    vmap = np.full(old, unk, dtype=np.int64)
    vmap[keep] = np.arange(len(keep))
    np.save(os.path.join(out, "vocab_map.npy"), vmap)
    small = torch.nn.Embedding(len(keep), emb.weight.shape[1])
    small.weight.data = emb.weight.data[keep].clone()
    model.encoder.embeddings.tok_embeddings = small
    total = sum(p.numel() for p in model.parameters())
    print(f"vocabulary {old} -> {len(keep)}; parameters {total / 1e6:.0f} M")

    n, L, K = 1, 96, 4
    args = (torch.randint(5, 1000, (n, L)), torch.ones(n, L, dtype=torch.long), torch.tensor([[10, 20, 30, 40]]),
            torch.ones(n, K, dtype=torch.bool), torch.zeros(n, dtype=torch.long))
    fp32 = os.path.join(out, "laya.onnx")
    torch.onnx.export(
        Wrap(model), args, fp32, dynamo=False, opset_version=17,
        input_names=["input_ids", "attention_mask", "marker_pos", "marker_mask", "qtype"],
        output_names=["logits", "act_logits"],
        dynamic_axes={"input_ids": {0: "n", 1: "len"}, "attention_mask": {0: "n", 1: "len"},
                      "marker_pos": {0: "n", 1: "k"}, "marker_mask": {0: "n", 1: "k"}, "qtype": {0: "n"},
                      "logits": {0: "n", 1: "k"}, "act_logits": {0: "n"}},
    )
    import onnx
    from onnxruntime.quantization import QuantType, quantize_dynamic
    g = onnx.load(fp32)
    head = [nd.name for nd in g.graph.node if nd.op_type in ("MatMul", "Gemm") and "/encoder/" not in nd.name]
    print(f"{len(head)} MatMul/Gemm nodes outside the encoder kept fp32")
    quantize_dynamic(fp32, os.path.join(out, "laya.q8all.onnx"), weight_type=QuantType.QInt8)
    # Weight-only: weights stored in blocks of 32 at 8 or 4 bits, maths stays in float.
    from onnxruntime.quantization.matmul_nbits_quantizer import DefaultWeightOnlyQuantConfig, MatMulNBitsQuantizer
    for bits in (8, 4):
        cfg = DefaultWeightOnlyQuantConfig(block_size=32, is_symmetric=True, bits=bits, op_types_to_quantize=("MatMul", "Gather"))
        q = MatMulNBitsQuantizer(onnx.load(fp32), nodes_to_exclude=head, algo_config=cfg)
        q.process()
        q.model.save_model_to_file(os.path.join(out, f"laya.w{bits}.onnx"), use_external_data_format=False)
    for f in sorted(os.listdir(out)):
        print(f"{f}: {os.path.getsize(os.path.join(out, f)) / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
