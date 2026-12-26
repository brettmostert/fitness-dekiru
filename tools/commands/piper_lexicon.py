"""Write the word -> phoneme list `roundtrip` speaks Piper with.

Usage: python3 -I piper_lexicon.py <kokoro dir> <piper voice dir> <out piper-lexicon.txt>

Kokoro's lexicon (misaki shorthand) is mapped to espeak IPA, the symbols Piper voices are
trained on, and words with a symbol the voice doesn't know are dropped. The app does the same
mapping at run time (`app/src/phonemes.rs`); this file is only for the training round trip.
Used with kokoro-int8-multi-lang-v1_1 and vits-piper-en_US-lessac-medium.
"""

import collections
import sys

kokoro, piper, out_path = sys.argv[1:4]
toks = {line.rsplit(" ", 1)[0] for line in open(f"{piper}/tokens.txt", encoding="utf-8")}
MISAKI = {"A": "eɪ", "I": "aɪ", "W": "aʊ", "Y": "ɔɪ", "O": "oʊ", "Q": "əʊ", "ʤ": "dʒ", "ʧ": "tʃ", "ᵊ": "ə",
          "T": "ɾ", "i": "iː", "u": "uː", "ɑ": "ɑː", "ɔ": "ɔː", "ɜ": "ɜː"}
missing = collections.Counter()
out = []
for line in open(f"{kokoro}/lexicon-us-en.txt", encoding="utf-8"):
    word, *phones = line.split()
    sounds = [c for p in phones for c in MISAKI.get(p, p)]
    bad = [c for c in sounds if c not in toks]
    if bad:
        missing.update(bad)
        continue
    out.append(word + " " + " ".join(sounds))
with open(out_path, "w", encoding="utf-8") as f:
    f.write("\n".join(out) + "\n")
print(len(out), "words kept; missing symbols:", missing.most_common(10))
