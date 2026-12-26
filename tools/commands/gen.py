"""Training phrases for the command decision, per phase, from templates.

usage: python -I gen.py <out.tsv> [seed]
Writes screen<TAB>heard<TAB>want. Exercise names differ from the test set's, and any phrase that
matches a test phrase is dropped, so the test stays held out.
"""
import json
import os
import random
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from common import PHASE  # noqa: E402

WORDS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
         "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"]
TENS = {20: "twenty", 24: "twenty four", 28: "twenty eight", 32: "thirty two", 30: "thirty", 40: "forty", 45: "forty five", 60: "sixty", 90: "ninety"}


def say(n, r):
    if r.random() < 0.5:
        return str(n)
    return WORDS[n] if n <= 20 else TENS.get(n, str(n))


EXERCISES = ["Deadlift", "Single-arm row", "Halo", "Reverse lunge", "Windmill", "Snatch", "Overhead press", "Front squat",
             "Floor press", "High pull", "Figure eight", "Bottoms-up press", "Russian twist", "Farmer carry", "Sumo squat",
             "Gorilla row", "Racked march", "Push press"]
BELLS = [8, 10, 12, 14, 16, 18, 20, 24, 28, 32]

FILLERS = ["", "", "", "", "um ", "uh ", "okay ", "okay so ", "right ", "alright ", "yeah ", "erm ", "oh ", "phew ", "ugh "]
TAILS = ["", "", "", "", " please", " thanks", " mate", " okay", " I think", " yeah"]

# {n}: reps, {kg}/{kg2}: bells, {s}: seconds, {e}: effort 1-10. Written as a tired person might say them.
PHRASES = {
    "end_set": ["done", "finished", "that's it", "that's the set", "I'm done", "all done", "finished that", "got {n}",
                "that's {n}", "{n} done", "did {n}", "{n} reps", "done with {n}", "done done", "finished, {n}",
                "I'm finished with this set", "that's all I've got", "I'm out, that's it", "complete", "set done",
                "that'll do", "can't do another one", "no more, done", "I'm spent", "end the set", "that was {n}",
                "{n}, done", "and that's {n}", "okay that was the last one", "finito", "I'm cooked, done",
                "that's all of them", "done, that was {n}", "made it, {n}", "there we go, done", "{n} and done"],
    "log": ["{n}", "I did {n}", "got {n} that time", "only {n}", "managed {n}", "it was {n}", "used the {kg}",
            "with the {kg}", "{kg} kilos", "the {kg} kg bell", "I did {n} with the {kg}", "{n} on the {kg}",
            "put me down for {n}", "log {n}", "record {n} reps", "make that {n}", "actually it was {n}",
            "I used the {kg} not the {kg2}", "{n} reps with {kg} kilos", "only managed {n}", "I got to {n}",
            "{n} that round", "it was the {kg}", "{kg} this time", "I think {n}", "about {n}", "{n} I reckon"],
    "start": ["go", "let's go", "start", "ready", "okay I'm ready", "next set", "let's do the next one", "begin",
              "start the set", "here we go", "alright let's do this", "I'm good to go", "go go go", "start the timer",
              "let's get going", "okay next", "next please", "let's get this over with", "fine, let's go", "ready now",
              "let's start", "begin the set", "time to go", "on to the next", "I'm ready for the next one", "let's crack on"],
    "pause": ["pause", "wait", "hang on", "hold on a moment", "one sec", "give me a second", "stop the timer", "pause it",
              "hold it", "freeze", "pause please", "hang on, someone's at the door", "wait wait", "stop stop",
              "hold on, I need to get something", "pause for a sec", "just a moment", "hang on a minute, phone"],
    "resume": ["resume", "continue", "carry on", "keep going", "unpause", "okay I'm back", "I'm back", "start again",
               "let's continue", "go on", "right, I'm back now", "on we go", "back to it", "okay let's keep going",
               "sorry, carry on", "resume please", "let's get back to it"],
    "skip": ["skip", "skip it", "skip this", "next exercise", "pass", "not doing this one", "skip this set", "I'll skip",
             "move on", "skip ahead", "I can't do this one", "my wrist hurts, skip", "don't want to do this one",
             "nah, skip", "skip that", "let's skip", "no, skip this one", "jump to the next one", "skip please",
             "I'm skipping this", "not this one"],
    "undo": ["undo", "go back", "take that back", "that's wrong", "no that's not right", "oops", "undo that",
             "cancel that", "wrong one", "mistake, go back", "no no no", "revert that", "I didn't mean that",
             "back one step", "that was a mistake", "scratch that", "no, undo", "change that back"],
    "more_rest": ["more rest", "a bit more", "another minute", "extra thirty seconds", "I need more time",
                  "can I rest longer", "give me a minute", "two more minutes", "I need a breather", "longer rest please",
                  "more time", "I'm not ready yet", "not yet", "I need more rest", "add {s} seconds", "{s} more seconds",
                  "a little longer", "I need a bit more rest", "can I have another minute", "let me catch my breath",
                  "not ready", "I'm still puffing, more rest"],
    "switch_side": ["switch", "switch sides", "other arm", "change sides", "left side now", "right side", "swap",
                    "other hand", "change hands", "now the other side", "switching", "swap sides", "other leg",
                    "doing the left now", "time to switch"],
    "effort": ["{e}", "about {e}", "a {e}", "{e} out of ten", "I'd say {e}", "it was easy, {e}", "pretty hard, {e}",
               "brutal, {e}", "maybe {e}", "{e} I think", "medium, {e}", "that was a {e}", "solid {e}", "a hard {e}",
               "probably {e}", "oh, {e}", "{e}, it was tough", "an easy {e}", "felt like a {e}"],
    "tell_whats_next": ["what's next", "what's coming", "what comes after", "what's the next exercise", "what do I do next",
                        "next exercise?", "what is after this", "what's after this set", "what's coming up next",
                        "what are we on next", "and then what", "what's after that"],
    "tell_time_left": ["how long", "how much time", "how long left", "how much rest left", "time left?", "how many seconds",
                       "how long have I got", "how long till the next set", "how much longer", "how many seconds left",
                       "is it time yet", "how long now"],
    "tell_current_exercise": ["what's this", "what am I doing", "what exercise is this", "how many reps", "what's the target",
                              "what weight", "which bell", "repeat that", "say again", "what did you say", "pardon",
                              "come again", "which set is this", "how many more", "what was that", "how many reps is it",
                              "what's the weight", "which one is this", "say it again", "sorry, what"],
    "end_workout": ["end the workout", "end the session", "finish the workout", "quit", "I'm done for today",
                    "stop the workout", "that's it for today", "end session", "I'm calling it", "stop the session",
                    "finish workout", "I want to stop", "let's call it a day", "quit the workout", "I've had enough today",
                    "end it", "wrap it up", "we're done for today", "cancel the workout", "end workout now"],
    "stop_listening": ["stop listening", "mute", "mic off", "turn off voice", "don't listen", "be quiet",
                       "stop the voice commands", "turn the mic off", "leave me alone", "disable voice", "quiet please",
                       "no more listening", "stop listening to me", "voice off"],
    "not_for_coach": ["can you pass me the towel", "yes I'll be there in a minute", "what's for dinner", "hello",
                      "I'm working out, call you later", "no not now", "the dog is barking again", "uh huh", "yeah",
                      "okay", "mm", "hmm", "ha ha", "I'm on the phone", "hey alexa play some music", "call me back later",
                      "where are my keys", "did you feed the cat", "and in other news today", "the weather tomorrow is",
                      "so I was thinking", "who's at the door", "turn the TV down", "love you too", "no, the blue one",
                      "I'll get it", "can you hear me", "what time is dinner", "mum, not now", "shh", "ow", "oof",
                      "stop it, Max", "come here, buddy", "it's in the kitchen", "I told you already", "thanks love",
                      "see you later", "yep, sounds good", "hey siri what's the weather"],
}

# Which commands each phase can produce (common ones everywhere); effort only at the end.
ALLOWED = {p: set(o) | {"end_workout", "undo", "tell_whats_next", "tell_time_left", "tell_current_exercise", "stop_listening", "not_for_coach"}
           for p, o in PHASE.items()}


def screen(phase, r):
    ex, ex2 = r.choice(EXERCISES), r.choice(EXERCISES)
    n = r.choice([2, 3, 4, 5])
    k = r.randint(1, n)
    lo = r.choice([5, 6, 8, 10, 12])
    hi = lo + r.choice([0, 2, 3, 5])
    kg = r.choice(BELLS)
    if phase == "Set in progress":
        if r.random() < 0.25:
            return f"Set in progress: {ex}, {r.choice(['left', 'right'])} side, {r.choice([20, 30, 40, 45, 60])} s"
        return f"Set in progress: {ex}, set {k} of {n}, target {lo}-{hi} reps, {kg} kg"
    if phase == "Resting":
        return f"Resting after {ex} set {k} of {n}. Next: {ex2 if r.random() < 0.4 else ex} set {min(k + 1, n)} of {n}"
    if phase == "Ready":
        return f"Ready: {ex} set {k} of {n}, target {lo}-{hi} reps{' each side' if r.random() < 0.2 else ''}, {kg} kg"
    if phase == "Paused":
        return f"Paused during {ex} set {k} of {n}"
    return "Finished workout. Asking how hard it was, 1 to 10"


def fill(t, r):
    kg, kg2 = r.sample(BELLS, 2)
    return (t.replace("{n}", say(r.randint(3, 20), r)).replace("{kg2}", say(kg2, r)).replace("{kg}", say(kg, r))
            .replace("{s}", say(r.choice([10, 15, 20, 30, 45, 60, 90]), r)).replace("{e}", say(r.randint(1, 10), r)))


def norm(s):
    return re.sub(r"[^a-z0-9 ]", "", s.lower()).strip()


def main():
    out = sys.argv[1]
    r = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
    cases = json.load(open(os.path.join(HERE, "cases.json")))
    test = {norm(c["heard"]) for s in cases.values() for c in s}
    rows, seen = [], set()
    for phase in PHASE:
        for want in sorted(ALLOWED[phase]):
            # The same number of each command in each phase, so none is learned as the default.
            target = 60 if want != "not_for_coach" else 90
            got, tries = 0, 0
            while got < target and tries < target * 20:
                tries += 1
                t = r.choice(PHRASES[want])
                heard = (r.choice(FILLERS) + fill(t, r) + r.choice(TAILS)).strip()
                heard = heard[0].upper() + heard[1:] if r.random() < 0.6 else heard
                if r.random() < 0.5:
                    heard += r.choice([".", "?", "!", ",", "..."]) if want.startswith("tell_") else "."
                key = (phase, norm(heard))
                if norm(heard) in test or key in seen:
                    continue
                seen.add(key)
                rows.append((screen(phase, r), heard, want))
                got += 1
    r.shuffle(rows)
    with open(out, "w") as f:
        for row in rows:
            f.write("\t".join(row) + "\n")
    from collections import Counter
    print(len(rows), "rows;", dict(Counter(w for _, _, w in rows)))


if __name__ == "__main__":
    main()
