"""Zero-shot command decisions on the workout test set.

usage: python -I eval.py <model> [set]   model: nli-base | nli-large | laya | laya-multi | laya-typed
Prints each case, accuracy, latency, and how confidence separates right from wrong.
"""
import json
import os
import statistics
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
CASES = json.load(open(os.path.join(HERE, "cases.json")))

sys.path.insert(0, HERE)
from common import DESC, options, question  # noqa: E402
from common import state as make_state


def nli(name):
    import torch
    from transformers import pipeline
    repo = {"nli-base": "MoritzLaurer/ModernBERT-base-zeroshot-v2.0", "nli-large": "MoritzLaurer/ModernBERT-large-zeroshot-v2.0"}.get(name, name)
    clf = pipeline("zero-shot-classification", model=repo, device="cpu", torch_dtype=torch.float32)

    def decide(screen, heard):
        opts = options(screen)
        premise = (f'During a kettlebell workout ({screen}), the person said: "{heard}"' if not os.environ.get("BARE")
                   else f'During a kettlebell workout, the person said: "{heard}"')
        r = clf(premise, [DESC[o] for o in opts], hypothesis_template="The person {}.", multi_label=False)
        back = {DESC[o]: o for o in opts}
        probs = {back[l]: s for l, s in zip(r["labels"], r["scores"], strict=True)}
        best = max(probs, key=probs.get)
        return best, probs[best], probs

    return decide


def laya_model(name):
    import laya
    if os.environ.get("ONNX"):
        import onnxruntime as ort
        from laya.onnx_agent import ONNXAgent
        agent = ONNXAgent(name, onnx_path=os.environ["ONNX"])
        if os.environ.get("THREADS"):
            so = ort.SessionOptions()
            so.intra_op_num_threads = int(os.environ["THREADS"])
            so.inter_op_num_threads = 1
            agent.session = ort.InferenceSession(os.environ["ONNX"], sess_options=so, providers=["CPUExecutionProvider"])
        vm = os.path.join(os.path.dirname(os.environ["ONNX"]), "vocab_map.npy")
        if os.path.exists(vm):
            import numpy as np
            vmap, inner = np.load(vm), agent.session

            class Remap:
                def run(self, names, feed, *a, **k):
                    feed = dict(feed, input_ids=vmap[feed["input_ids"]])
                    return inner.run(names, feed, *a, **k)

                def __getattr__(self, n):
                    return getattr(inner, n)

            agent.session = Remap()
    elif os.path.isdir(name):
        agent = laya.load(name)
    else:
        sub = {"laya": None, "laya-multi": "multilingual", "laya-typed": "typed-decisions"}[name]
        agent = laya.load("convaiinnovations/laya") if sub is None else laya.load("convaiinnovations/laya", subfolder=sub)

    def decide(screen, heard):
        scr = screen.split(". Next:")[0] if os.environ.get("NONEXT") else screen
        state = make_state(scr, heard)
        q = {"command": question(screen)}
        r = agent.predict(state, q)
        a = r["answers"]["command"]
        probs = a.get("probabilities") or a.get("probs") or {}
        best = a["choice"]
        conf = a.get("answer_confidence", probs.get(best, 0.0))
        return best, conf, {**probs, "_route": a.get("route"), "_abstain": a.get("abstain")}

    return decide


def main():
    name = sys.argv[1]
    sets = sys.argv[2].split(",") if len(sys.argv) > 2 else [k for k in CASES]
    t = time.time()
    is_nli = name.startswith("nli") or os.path.isfile(os.path.join(name, "config.json")) and not os.path.isfile(os.path.join(name, "rl_agent_config.json"))
    decide = nli(name) if is_nli else laya_model(name)
    print(f"{name}: loaded in {time.time() - t:.1f} s")
    decide(CASES["tune"][0]["screen"], "warm up")
    for s in sets:
        ok, times, right_conf, wrong_conf = 0, [], [], []
        for c in CASES[s]:
            t = time.perf_counter()
            best, conf, probs = decide(c["screen"], c["heard"])
            ms = (time.perf_counter() - t) * 1000
            times.append(ms)
            good = best == c["want"]
            ok += good
            (right_conf if good else wrong_conf).append(conf)
            extra = "" if good else f"  (want {c['want']})"
            route = probs.get("_route")
            print(f"{'ok ' if good else 'BAD'} {ms:5.0f} ms  conf {conf:.2f}{' ' + str(route) if route else ''}  {c['heard']!r} -> {best}{extra}")
        n = len(CASES[s])

        def mean(v):
            return statistics.mean(v) if v else float("nan")

        print(f"== {name} {s}: {ok}/{n} = {100 * ok / n:.0f}%, median {statistics.median(times):.0f} ms, "
              f"mean confidence right {mean(right_conf):.2f} / wrong {mean(wrong_conf):.2f}\n")


if __name__ == "__main__":
    main()
