"""Adds two test sets to cases.json: "real" (the user's own recordings, as Parakeet hears them
now, labelled from what the coach had just said) and "wide" (hand-written phrasings unlike the
training templates: tired, rambling, partial, misheard).

usage: python -I add_tests.py <cases.json>
"""
import json
import sys

WORK = "Set in progress: Floor press, set 1 of 3, target 8-10 reps each side, 8 kg"
WORK_WARM = "Set in progress: Glute bridge, warm-up, target 10 reps"
WORK_SWING = "Set in progress: Two-hand swing, set 2 of 4, target 12-15 reps, 16 kg"
WORK_TIMED = "Set in progress: Suitcase carry, right side, 40 s"
REST = "Resting after Floor press set 1 of 3. Next: Floor press set 2 of 3"
REST_SQ = "Resting after Goblet squat set 2 of 3. Next: Goblet squat set 3 of 3"
REST_NEW = "Resting after Kettlebell swing set 4 of 4. Next: Goblet squat set 1 of 3"
READY = "Ready: Glute bridge, warm-up, target 10 reps"
READY_TGU = "Ready: Turkish get-up set 1 of 2, target 3 reps each side, 12 kg"
PAUSED = "Paused during Floor press set 3 of 3"
DONE = "Finished workout. Asking how hard it was, 1 to 10"

# (screen, heard, want). Heard text is exactly what Parakeet wrote for the saved clip.
REAL = [
    (READY, "Stop.", "pause"),
    (READY, "Start.", "start"),
    (WORK_WARM, "Stun.", "end_set"),
    (REST, "Undo.", "undo"),
    (REST, "Next.", "start"),
    (REST, "Skip.", "skip"),
    (REST, "Start.", "start"),
    (WORK, "Pause.", "pause"),
    (PAUSED, "Second X to leave a hot day.", "not_for_coach"),
    (WORK, "You should run away, didn't mine?", "not_for_coach"),
    (WORK, "One, two, three.", "not_for_coach"),
    (WORK, "Done.", "end_set"),
    (REST, "Start the next one.", "start"),
    (WORK, "Okay.", "not_for_coach"),
    (WORK, "Mm.", "not_for_coach"),
    (WORK, "Hmm.", "not_for_coach"),
    (WORK, "Snake Deep.", "not_for_coach"),
    (WORK, "Stop.", "pause"),
    (PAUSED, "End the session.", "end_workout"),
    (PAUSED, "And end.", "end_workout"),
    # From the earlier logs (Moonshine-era text, re-said the same way).
    (WORK, "Done, 12 reps.", "end_set"),
    (REST, "Give me another minute.", "more_rest"),
    (REST, "I did ten with the twenty.", "log"),
    (REST, "Skip it.", "skip"),
]

WIDE = [
    # Set in progress
    (WORK_SWING, "and that's the lot", "end_set"),
    (WORK_SWING, "fourteen, that's me", "end_set"),
    (WORK_SWING, "finished, finally", "end_set"),
    (WORK_SWING, "I'm finished", "end_set"),
    (WORK_SWING, "dumb", "end_set"),
    (WORK_SWING, "that's twelve, I'm out", "end_set"),
    (WORK_SWING, "okay done done done", "end_set"),
    (WORK_SWING, "no more, I'm cooked", "end_set"),
    (WORK_SWING, "hang on, my grip's going", "pause"),
    (WORK_SWING, "wait, wait, someone's calling", "pause"),
    (WORK_SWING, "hold up a sec", "pause"),
    (WORK_SWING, "can we stop for a second", "pause"),
    (WORK_SWING, "skip these, my back's sore", "skip"),
    (WORK_SWING, "not doing swings today", "skip"),
    (WORK_SWING, "let's move on from these", "skip"),
    (WORK_TIMED, "swapping to the left", "switch_side"),
    (WORK_TIMED, "other hand now", "switch_side"),
    (WORK_TIMED, "change arms", "switch_side"),
    (WORK_SWING, "how many am I meant to do", "tell_current_exercise"),
    (WORK_SWING, "what was the target again", "tell_current_exercise"),
    (WORK_SWING, "is this the sixteen", "tell_current_exercise"),
    (WORK_SWING, "what comes after swings", "tell_whats_next"),
    (WORK_TIMED, "how long's left on this", "tell_time_left"),
    (WORK_TIMED, "how many seconds to go", "tell_time_left"),
    (WORK_SWING, "eleven, twelve, thirteen", "not_for_coach"),
    (WORK_SWING, "come on, come on", "not_for_coach"),
    (WORK_SWING, "oh god", "not_for_coach"),
    (WORK_SWING, "no, I said the red one", "not_for_coach"),
    (WORK_SWING, "can you turn the music up", "not_for_coach"),
    (WORK_SWING, "I'm going to stop now, end it", "end_workout"),
    (WORK_SWING, "forget it, I'm finishing the workout", "end_workout"),
    (WORK_SWING, "shut up for a bit", "stop_listening"),
    (WORK_SWING, "stop hearing me", "stop_listening"),
    # Resting
    (REST_SQ, "eleven that time", "log"),
    (REST_SQ, "I only managed eight", "log"),
    (REST_SQ, "put twelve down", "log"),
    (REST_SQ, "I swapped to the twelve kilo", "log"),
    (REST_SQ, "it was ten not twelve", "log"),
    (REST_SQ, "I used a heavier one, the twenty", "log"),
    (REST_SQ, "alright let's go again", "start"),
    (REST_SQ, "okay ready for the next", "start"),
    (REST_SQ, "let's get it done", "start"),
    (REST_SQ, "go on then", "start"),
    (REST_SQ, "starting now", "start"),
    (REST_SQ, "I need longer", "more_rest"),
    (REST_SQ, "give us a bit more", "more_rest"),
    (REST_SQ, "not yet, still breathing hard", "more_rest"),
    (REST_SQ, "thirty more", "more_rest"),
    (REST_SQ, "one more minute please", "more_rest"),
    (REST_SQ, "skip the last set", "skip"),
    (REST_SQ, "I'll leave the third one", "skip"),
    (REST_SQ, "pause the rest timer", "pause"),
    (REST_SQ, "wait, don't count yet", "pause"),
    (REST_SQ, "no that's not what I did", "undo"),
    (REST_SQ, "go back, wrong", "undo"),
    (REST_SQ, "undo the last one", "undo"),
    (REST_SQ, "what's coming up", "tell_whats_next"),
    (REST_NEW, "what's after the swings", "tell_whats_next"),
    (REST_SQ, "how long have I got left", "tell_time_left"),
    (REST_SQ, "how much rest is there", "tell_time_left"),
    (REST_SQ, "is my rest nearly over", "tell_time_left"),
    (REST_SQ, "what weight was that", "tell_current_exercise"),
    (REST_SQ, "which set am I on", "tell_current_exercise"),
    (REST_SQ, "yeah no I'm at the gym", "not_for_coach"),
    (REST_SQ, "pass me the water", "not_for_coach"),
    (REST_SQ, "phew", "not_for_coach"),
    (REST_SQ, "that's enough for today", "end_workout"),
    (REST_SQ, "I'm stopping the workout here", "end_workout"),
    (REST_SQ, "can you switch the microphone off", "stop_listening"),
    # Ready
    (READY_TGU, "right, here goes", "start"),
    (READY_TGU, "okay, off we go", "start"),
    (READY_TGU, "commence", "start"),
    (READY_TGU, "goal", "start"),
    (READY_TGU, "let's do it", "start"),
    (READY_TGU, "skip get-ups", "skip"),
    (READY_TGU, "I'm not doing this one", "skip"),
    (READY_TGU, "how many reps is this", "tell_current_exercise"),
    (READY_TGU, "what weight do I need", "tell_current_exercise"),
    (READY_TGU, "what's after this one", "tell_whats_next"),
    (READY_TGU, "hold on, let me get the bell", "pause"),
    (READY_TGU, "where's my towel", "not_for_coach"),
    (READY_TGU, "abandon the workout", "end_workout"),
    # Paused
    (PAUSED, "sorted, I'm here again", "resume"),
    (PAUSED, "let's keep at it", "resume"),
    (PAUSED, "let's pick it up again", "resume"),
    (PAUSED, "unpause it", "resume"),
    (PAUSED, "resumé", "resume"),
    (PAUSED, "skip this exercise", "skip"),
    (PAUSED, "what was I doing", "tell_current_exercise"),
    (PAUSED, "sorry, I'm on the phone", "not_for_coach"),
    (PAUSED, "I'm done, end it", "end_workout"),
    (PAUSED, "let's finish here", "end_workout"),
    # Finished
    (DONE, "eight I'd say", "effort"),
    (DONE, "pretty easy, three", "effort"),
    (DONE, "nine, I'm wrecked", "effort"),
    (DONE, "a solid seven", "effort"),
    (DONE, "five", "effort"),
    (DONE, "fairly hard, like a seven", "effort"),
    (DONE, "thanks coach", "not_for_coach"),
    (DONE, "no wait, revert the last thing", "undo"),
]


def main():
    path = sys.argv[1]
    cases = json.load(open(path))
    for name, rows in (("real", REAL), ("wide", WIDE)):
        cases[name] = [dict(screen=s, heard=h, want=w) for s, h, w in rows]
    json.dump(cases, open(path, "w"), indent=1)
    print({k: len(v) for k, v in cases.items()})


if __name__ == "__main__":
    main()
