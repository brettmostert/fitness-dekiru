"""Convert the Claude project's 12-week plan Markdown into kbplan/5 JSON.

Usage: python3 -I tools/convert_plan.py <plan.md> <out.kbplan.json>

Run once; the JSON it writes is what the app ships and what users edit from then on.
Each distinct prescription becomes its own workout, named by convention ("Workout A - L1",
"Red A - L3"): a list of steps and sets, where a set repeats its steps and rests are steps.
Every workout shares one warm-up and one cool-down routine. The plan is its
weeks in order, each with a workout on each training day.
"""

import json
import re
import sys

NAMES = {
    "Deadlift": "deadlift",
    "Goblet Squat": "goblet-squat",
    "Single-Arm Row": "single-arm-row",
    "Floor Press": "floor-press",
    "Overhead Press": "overhead-press",
    "Curl to Overhead Press": "curl-to-press",
    "KB Swing": "two-hand-swing",
}
DAYS = {"Monday": "Mon", "Wednesday": "Wed", "Friday": "Fri"}


def num_range(text):
    nums = [int(n) for n in re.findall(r"\d+", text)]
    return [nums[0], nums[-1]] if nums else None


def bells(text):
    return [int(n) for n in re.findall(r"\d+", text)]


def parse(md):
    weeks, cur_week, cur_session = [], None, None
    lines = md.splitlines()
    for i, line in enumerate(lines):
        m = re.match(r"^# Week (\d+)(?::\s*(\w+))?\s*$", line)
        if m:
            focus = ""
            for nxt in lines[i + 1 : i + 4]:
                fm = re.match(r"^\*\*(.+?)\.?\*\*", nxt)
                if fm:
                    focus = fm.group(1)
                    break
            cur_week = {"week": int(m.group(1)), "variant": m.group(2) or "Basics", "focus": focus, "sessions": []}
            weeks.append(cur_week)
            cur_session = None
            continue
        m = re.match(r"^## (Monday|Wednesday|Friday): (\w+)( circuit)?\s*$", line)
        if m and cur_week:
            label = m.group(2)
            fmt = lines[i + 2] if i + 2 < len(lines) else ""
            s = {"day": DAYS[m.group(1)], "label": label, "items": []}
            if m.group(3):
                cm = re.match(r"(\d+) rounds\. (\d+)s work / (\d+)s rest\. Rest (\d+)s", fmt)
                s.update(mode="circuit", rounds=int(cm.group(1)), work=int(cm.group(2)),
                         rest=int(cm.group(3)), roundRest=int(cm.group(4)))
            else:
                rm = re.search(r"Rest (\d+)(?:–(\d+))?s", fmt)
                s.update(mode="sets", rest=int(rm.group(1)))
                if rm.group(2):
                    s["restMax"] = int(rm.group(2))
            cur_week["sessions"].append(s)
            cur_session = s
            continue
        if line.startswith("# "):
            cur_session = None
            if not line.startswith("# Week"):
                cur_week = None
            continue
        if cur_session and line.startswith("| **"):
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            nm = re.match(r"\*\*(?:\d+\. )?(.+?)\*\*(.*)", cells[0])
            name, extra = nm.group(1), nm.group(2)
            item = {"exercise": NAMES[name]}
            if cur_session["mode"] == "sets":
                sm = re.match(r"(\d+) × (.+)", cells[1])
                item["sets"] = int(sm.group(1))
                item["reps"] = num_range(sm.group(2).replace("/side", ""))
                item["bell"] = bells(cells[2])
                if "/side" in cells[1]:
                    item["perSide"] = True
            else:
                item["bell"] = bells(cells[1])
                if "alt. arms" in extra:
                    item["perSide"] = True
                    item["alternate"] = True
            cur_session["items"].append(item)
    return weeks


def level_key(s):
    keep = {k: v for k, v in s.items() if k not in ("day", "label")}
    return json.dumps(keep, sort_keys=True)


def build(weeks):
    workouts, by_id, schedule = [], {}, []
    for w in weeks:
        slots = []
        for s in w["sessions"]:
            slot = s["label"][0]  # A1 -> A, C -> C
            variant = w["variant"]
            wid = f"{variant.lower()}-{slot}"
            if wid not in by_id:
                name = f"Workout {slot}" if variant == "Basics" else f"{variant} {slot}"
                wk = {"id": wid, "name": name, "slot": slot, "variant": variant, "levels": [], "_keys": {}}
                by_id[wid] = wk
                workouts.append(wk)
            wk = by_id[wid]
            key = level_key(s)
            if key not in wk["_keys"]:
                n = len(wk["levels"]) + 1
                lid = s["label"] if variant == "Basics" else f"{wid}-{n}"
                label = s["label"] if variant == "Basics" else f"{wk['name']}, level {n}"
                level = {"id": lid, "name": label, "firstWeek": w["week"]}
                level.update({k: v for k, v in s.items() if k not in ("day", "label")})
                wk["levels"].append(level)
                wk["_keys"][key] = lid
            slots.append({"day": s["day"], "workout": wid, "level": wk["_keys"][key]})
        schedule.append({"week": w["week"], "rotation": w["variant"], "focus": w["focus"], "slots": slots})
    for wk in workouts:
        del wk["_keys"]
    return workouts, schedule


WARMUP = [("cat-cow", 8, None), ("hip-hinge", 10, None), ("bodyweight-squat", 8, None),
          ("arm-circles", None, 30), ("glute-bridge", 10, None)]
COOLDOWN = [("worlds-greatest-stretch", None, 30), ("hamstring-stretch", None, 30),
            ("chest-opener", None, 30), ("childs-pose", None, 60)]


def reps(lo, hi=None):
    t = {"type": "reps", "min": lo}
    if hi and hi > lo:
        t["max"] = hi
    return t


def simple_steps(kind, items):
    out = []
    for ex, n, secs in items:
        target = reps(n) if n else {"type": "time", "seconds": secs}
        out.append({"type": "step", "kind": kind, "exercise": ex, "target": target})
    return out


def level_name(workout, level):
    """Basics A1 -> Workout A - L1; red-A-3 -> Red A - L3."""
    n = level["id"].split("-")[-1] if "-" in level["id"] else level["id"][1:]
    return f"{workout['name']} - L{n}"


def exercise_step(item, target):
    st = {"kind": "exercise", "exercise": item["exercise"], "target": target}
    if item.get("bell"):
        st["weight"] = {"min": min(item["bell"])}
        if max(item["bell"]) > min(item["bell"]):
            st["weight"]["max"] = max(item["bell"])
    if item.get("alternate"):
        st["note"] = "Alternate arms"
    return st


def rest(seconds, top=None):
    st = {"kind": "rest", "target": {"type": "time", "seconds": seconds}}
    if top:
        st["note"] = f"{seconds}–{top} s"
    return st


def once(steps):
    """Steps always sit in a set; a set done once is the plain list."""
    return [{"type": "set", "times": 1, "steps": [{k: v for k, v in st.items() if k != "type"} for st in steps]}]


ROUTINES = [{"id": "standard-warm-up", "name": "Standard warm-up", "items": once(simple_steps("warmup", WARMUP))},
            {"id": "standard-cool-down", "name": "Standard cool-down", "items": once(simple_steps("cooldown", COOLDOWN))}]


def level_workout(workout, level):
    items = [{"type": "routine", "routine": "standard-warm-up"}]
    if level["mode"] == "circuit":
        target = {"type": "time", "seconds": level["work"]}
        steps = []
        for n, i in enumerate(level["items"]):
            steps.append(exercise_step(i, target))
            last = n + 1 == len(level["items"])
            steps.append(rest(level.get("roundRest", 90) if last else level["rest"]))
        items.append({"type": "set", "times": level["rounds"], "steps": steps})
    else:
        for i in level["items"]:
            target = {"type": "time", "seconds": i["work"]} if i.get("work") else reps(*i["reps"])
            items.append({"type": "set", "times": i["sets"],
                          "steps": [exercise_step(i, target), rest(level["rest"], level.get("restMax"))]})
    items.append({"type": "routine", "routine": "standard-cool-down"})
    name = level_name(workout, level)
    wid = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")
    return {"id": wid, "name": name, "items": items}


STAGES = [
    {"id": "foundation", "name": "Foundation", "description": "Learn the basic moves on a light bell. Technique over effort."},
    {"id": "base", "name": "Base", "description": "First full workouts: 3 sets of moderate reps to build the habit."},
    {"id": "build", "name": "Build", "description": "More exercises and reps on the same bells: more total work."},
    {"id": "volume", "name": "Volume", "description": "The most sets of the plan, 4 per exercise, on a heavier bell."},
    {"id": "deload", "name": "Deload", "description": "A lighter week with fewer sets, to recover before the heavy block."},
    {"id": "heavy", "name": "Heavy", "description": "Heavier bells at 8–12 reps: the strength focus starts."},
    {"id": "peak", "name": "Peak", "description": "The heaviest bells of the plan, holding good form at 8–10 reps."},
]
DIFFICULTY = {"foundation": "beginner", "base": "beginner", "build": "intermediate", "volume": "intermediate",
              "deload": "intermediate", "heavy": "advanced", "peak": "advanced"}

# Old name -> (new name, stage). Names say what a workout trains; a number counts up a series
# that gets harder, a letter tells apart different workouts of the same kind. Series follow the
# exercises: Blue A - L1 trains like the Swing & Squat series, Blue B - L1 like Hinge & Press.
STAGE_OF_LEVEL = {1: "base", 2: "build", 3: "volume", 4: "heavy", 5: "peak"}


def rename(old):
    fam, lvl = old.rsplit(" - L", 1)
    lvl = int(lvl)
    if fam in ("Workout A", "Workout B"):
        return f"Basics {fam[-1]} {lvl}", "foundation"
    blue = fam.startswith("Blue")
    stage = STAGE_OF_LEVEL[lvl]
    if blue and lvl == 3:
        stage = "deload"  # week 8, "Lighter week"
    series = {
        "Red A": "Squat & Press",
        "Red B": "Hinge & Overhead",
        "Blue A": "Swing & Squat" if lvl == 1 else "Hinge & Press",
        "Blue B": "Hinge & Press" if lvl == 1 else "Swing & Squat",
    }
    if fam in series:
        return f"{series[fam]} {lvl}", stage
    # Red C and Blue C: level 1 is straight sets, levels 2-5 a timed circuit.
    letter = "A" if fam == "Red C" else "B"
    if lvl == 1:
        return f"Total Body {letter}", stage
    return f"Circuit {letter} {lvl - 1}", stage


def to_v5(workouts, schedule):
    ids = {}
    out = []
    for w in workouts:
        for l in w["levels"]:
            nw = level_workout(w, l)
            name, stage = rename(nw["name"])
            nw["id"] = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")
            nw = {"id": nw["id"], "name": name, "stage": stage, "difficulty": DIFFICULTY[stage], "items": nw["items"]}
            ids[(w["id"], l["id"])] = nw["id"]
            out.append(nw)
    weeks = [{"focus": f"{wk['rotation']}: {wk['focus']}" if wk["focus"] else wk["rotation"],
              "days": [{"day": s["day"], "workout": ids[(s["workout"], s["level"])]} for s in wk["slots"]]}
             for wk in schedule]
    return out, weeks


def main():
    md = open(sys.argv[1], encoding="utf-8").read()
    workouts, schedule = build(parse(md))
    workouts, weeks = to_v5(workouts, schedule)
    plan = {
        "format": "kbplan/5",
        "id": "kb-12wk-8-24",
        "name": "3-Month Kettlebell Workout Plan",
        "description": "Total-body strength and fat loss. 3 sessions a week, 8 kg to 24 kg.",
        "notes": "Step up to the next bell when every set reaches the top of the rep range "
                 "with 1–2 reps still in reserve.",
        "routines": ROUTINES,
        "stages": STAGES,
        "workouts": workouts,
        "trainingDays": ["Mon", "Wed", "Fri"],
        "weeks": weeks,
    }
    with open(sys.argv[2], "w", encoding="utf-8") as f:
        json.dump(plan, f, indent=2, ensure_ascii=False)
        f.write("\n")
    n = sum(len(wk["days"]) for wk in weeks)
    print(f"{len(workouts)} workouts, {len(ROUTINES)} routines, {len(weeks)} weeks, {n} scheduled sessions")


main()
