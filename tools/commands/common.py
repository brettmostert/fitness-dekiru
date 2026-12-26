"""What the decision model is asked (SHORT=1: terse descriptions, for speed): the commands per phase, their descriptions, and how the
state and question are written. Shared by training and evaluation so both see the same thing."""

import os as _os

DESC = {
    "end_set": "finished the set they are doing",
    "log": "is telling how many reps they did or which kettlebell weight they used",
    "start": "wants to start the next set",
    "pause": "wants to pause or hold on for a moment",
    "resume": "wants to carry on after a pause",
    "skip": "wants to skip this set or exercise",
    "undo": "wants to undo or take back the last action",
    "more_rest": "wants more rest time",
    "switch_side": "wants to switch to the other side",
    "effort": "is saying how hard the workout felt",
    "tell_whats_next": "is asking what comes next",
    "tell_time_left": "is asking how much time or rest is left",
    "tell_current_exercise": "is asking about the current exercise, its reps or weight, or wants it said again",
    "end_workout": "wants to end or quit the whole workout session",
    "stop_listening": "wants the coach to stop listening or turn the microphone off",
    "not_for_coach": "is talking to someone else, or it is noise, not meant for the workout coach",
}
SHORT_DESC = {
    "end_set": "finished set", "log": "says reps or weight", "start": "start next set", "pause": "pause",
    "resume": "resume", "skip": "skip it", "undo": "undo last", "more_rest": "more rest", "switch_side": "switch side",
    "effort": "rates effort", "end_workout": "end workout", "tell_whats_next": "asks what's next",
    "tell_time_left": "asks time left", "tell_current_exercise": "asks current exercise or repeat",
    "stop_listening": "stop listening", "not_for_coach": "not for coach",
}

SHORT = bool(_os.environ.get("SHORT"))
COMMON = ["end_workout", "undo", "tell_whats_next", "tell_time_left", "tell_current_exercise", "stop_listening", "not_for_coach"]
PHASE = {
    "Set in progress": ["end_set", "pause", "skip", "switch_side"],
    "Resting": ["log", "start", "pause", "skip", "more_rest"],
    "Ready": ["start", "skip"],
    "Paused": ["resume", "skip"],
    "Finished": ["effort"],
}


def phase_of(screen):
    for p in PHASE:
        if screen.startswith(p):
            return p
    raise ValueError(screen)


def options(screen):
    return PHASE[phase_of(screen)] + COMMON


def state(screen, heard):
    if SHORT:
        return f'{screen}. Heard: "{heard}"'
    return f'Kettlebell workout. On screen: {screen}. Speech recognition heard the person say: "{heard}"'


def question(screen):
    if SHORT:
        return {"type": "choice", "instructions": "Which command?",
                "criteria": {o: SHORT_DESC[o] for o in options(screen)}}
    return {
        "type": "choice",
        "instructions": "Which command did the person mean for the workout coach? Recognition can mishear words.",
        "criteria": {o: "The person " + DESC[o] for o in options(screen)},
    }
