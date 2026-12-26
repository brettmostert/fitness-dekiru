//! What the coach says. The player state before and after an event is compared, and each change
//! gets a short line: the set and its target when it starts, the rest and what comes next when it
//! ends, a question when something is wanted. Timer lines ("ten seconds", "rest's up") come from
//! [`timer`]. Text only; speaking it is the app's job.

use crate::model::StepKind;
use crate::player::{Phase, State};
use crate::session::{Session, SessionExercise, Step};

/// How the coach talks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// Commands are being listened for, so the coach can ask ("how many reps?").
    pub listening: bool,
}

/// "10 to 12 reps", "40 seconds", "1 minute 30", plus "each side" and the bell.
pub fn target(ex: &SessionExercise, step: &Step, kg: Option<u32>) -> String {
    let mut parts = Vec::new();
    if let Some(w) = step.work {
        parts.push(duration(w));
    } else if let Some([lo, hi]) = ex.reps {
        parts.push(if lo == hi { format!("{lo} reps") } else { format!("{lo} to {hi} reps") });
    }
    if ex.two_sides() {
        parts.push("each side".into());
    } else if !ex.note.is_empty() {
        parts.push(ex.note.to_lowercase());
    }
    if let Some(k) = kg {
        parts.push(format!("{k} kilos"));
    }
    parts.join(", ")
}

/// "40 seconds", "1 minute", "1 minute 30".
pub fn duration(secs: u32) -> String {
    match (secs / 60, secs % 60) {
        (0, s) => format!("{s} seconds"),
        (1, 0) => "1 minute".into(),
        (m, 0) => format!("{m} minutes"),
        (m, s) => format!("{m} minute{} {s}", if m == 1 { "" } else { "s" }),
    }
}

fn name(session: &Session, i: usize) -> Option<&str> {
    let st = session.steps.get(i)?;
    Some(session.exercises.get(st.ex)?.name.as_str())
}

/// What the next step is, said during a rest: "Next: floor press, set 1 of 3, 10 reps".
pub fn next_line(session: &Session, i: usize, kg: Option<u32>) -> Option<String> {
    let st = session.steps.get(i)?;
    let ex = session.exercises.get(st.ex)?;
    match count(st) {
        Some(c) => Some(format!("Next: {}, {}, {}.", ex.name, c.to_lowercase(), target(ex, st, kg))),
        None => Some(format!("Next: {}, {}.", ex.name, target(ex, st, kg))),
    }
}

/// The lines for one change of state. `kg` gives the bell to use for an exercise index.
pub fn lines(session: &Session, before: &State, after: &State, style: Style, kg: impl Fn(usize) -> Option<u32>) -> Vec<String> {
    let mut out = Vec::new();
    // Undo replays to an earlier state: just say so.
    if after.n < before.n {
        out.push("Undone.".into());
        return out;
    }
    if before.paused() != after.paused() {
        out.push(if after.paused() { "Paused." } else { "Back to it." }.into());
        return out;
    }
    if after.extra > before.extra && after.phase == Phase::Rest {
        out.push(format!("{} more rest.", duration(after.extra - before.extra)));
        return out;
    }
    if after.phase == Phase::Work && before.phase == Phase::Work && after.side != before.side {
        out.push(format!("Switch to your {} side.", after.side.label()));
        return out;
    }
    // Reps or the bell logged for the set just done.
    if after.logs.len() == before.logs.len()
        && let (Some(a), Some(b)) = (after.logs.last(), before.logs.last())
    {
        if a.reps != b.reps
            && let Some(r) = a.reps
        {
            out.push(format!("{r} reps."));
        }
        if a.kg != b.kg
            && let Some(k) = a.kg
        {
            out.push(format!("{k} kilos."));
        }
        if !out.is_empty() {
            return out;
        }
    }
    // Each thing is said once, when it is needed, and only if it changed: what's next is said as
    // the rest starts (to fetch the bell), the set count as the set starts. A question goes last,
    // so the answer isn't spoken over (the mic is off while the coach talks).
    match (before.phase, after.phase) {
        (Phase::Ready | Phase::Rest, Phase::Work) => {
            let Some(st) = session.steps.get(after.i) else { return out };
            let ex = &session.exercises[st.ex];
            let same = after.i.checked_sub(1).and_then(|p| session.steps.get(p)).is_some_and(|p| p.ex == st.ex || session.exercises[p.ex].id == ex.id);
            if before.begun.is_none() {
                let what = match st.kind {
                    StepKind::Warmup => "Warm-up. ".to_string(),
                    StepKind::Cooldown => "Cool-down. ".to_string(),
                    _ => count(st).map(|c| format!("{c}. ")).unwrap_or_default(),
                };
                out.push(format!("Let's go. {what}{}. {}.", ex.name, target(ex, st, kg(st.ex))));
            } else if st.auto && !same && rest_before(session, after.i) < GAP {
                // Straight on from the last one, with no time to have said it before.
                out.push(format!("{}. {}.", ex.name, target(ex, st, kg(st.ex))));
            } else if st.auto || before.phase == Phase::Ready {
                // Already said: in the rest before a station, or before "go" after a skip.
                out.push("Go.".into());
            } else if same {
                out.push(count(st).map_or("Go.".into(), |c| format!("{c}.")));
            } else {
                // The bell was said as the rest began; the reps are what matter now.
                out.push(format!("{}. {}.", ex.name, target(ex, st, None)));
            }
        }
        (_, Phase::Ready) if after.i > before.i && after.logs.last().is_some_and(|l| l.skipped) => {
            out.push("Skipped.".into());
            if let Some(n) = session.steps.get(after.i) {
                let prev = &session.steps[before.i];
                out.push(if changed(session, prev, n) {
                    format!("Next: {}, {}.", session.exercises[n.ex].name, target(&session.exercises[n.ex], n, kg(n.ex)))
                } else {
                    count(n).map_or("Next set.".into(), |c| format!("{c} next."))
                });
            }
        }
        (Phase::Work, Phase::Rest | Phase::Ready) => {
            let prev = &session.steps[before.i];
            let ex = &session.exercises[prev.ex];
            let next = session.steps.get(after.i);
            let short = next.is_some_and(|n| n.auto && prev.rest < 30);
            if after.phase == Phase::Ready {
                // No rest after it: what's next, in full, since it starts on "go".
                if let Some(n) = next {
                    out.push(format!("Next: {}, {}.", session.exercises[n.ex].name, target(&session.exercises[n.ex], n, kg(n.ex))));
                }
            } else {
                if prev.rest_manual {
                    out.push("Rest until you're ready.".into());
                } else if prev.rest > 0 {
                    out.push(if short { "Rest.".into() } else { format!("Rest {}.", duration(prev.rest)) });
                }
                // A station straight after says itself as it starts (anything said now is cut
                // off by the start).
                let straight = next.is_some_and(|n| n.auto) && prev.rest < GAP && !prev.rest_manual;
                if let Some(n) = next
                    && !straight
                    && (changed(session, prev, n) || n.circuit && n.set != prev.set)
                {
                    let nex = &session.exercises[n.ex];
                    // A new round of a circuit says which.
                    let round = (n.circuit && n.set != prev.set).then(|| count(n)).flatten().map(|c| format!("{}, ", c.to_lowercase())).unwrap_or_default();
                    out.push(match (short, kg(n.ex)) {
                        (true, _) => format!("{} next.", nex.name),
                        (false, Some(k)) => format!("Next: {round}{}, {k} kilos.", nex.name),
                        (false, None) => format!("Next: {round}{}.", nex.name),
                    });
                }
            }
            if style.listening && prev.work.is_none() && prev.kind == StepKind::Exercise && ex.reps.is_some() {
                out.push("How many reps?".into());
            }
        }
        (_, Phase::Feedback) if before.phase != Phase::Feedback => {
            out.push(if style.listening {
                "That's every set. Nice work. How hard was that, from 1 to 10?".into()
            } else {
                "That's every set. Nice work.".into()
            });
        }
        (_, Phase::Done) if before.phase != Phase::Done => {
            out.push(match after.effort {
                Some(e) => format!("Effort {e}. Saved. Great session."),
                None => "Saved. Great session.".into(),
            });
        }
        _ => {}
    }
    out
}

/// A rest shorter than this is no time to say what's next.
const GAP: u32 = 5;

/// The rest before step `i`: the rest of the step before it.
fn rest_before(session: &Session, i: usize) -> u32 {
    i.checked_sub(1).and_then(|p| session.steps.get(p)).map_or(0, |p| p.rest)
}

/// "Set 2 of 3" or "Round 2 of 4"; nothing for a one-off step.
fn count(st: &Step) -> Option<String> {
    (st.of > 1).then(|| format!("{} {} of {}", if st.circuit { "Round" } else { "Set" }, st.set, st.of))
}

/// The next step is a different exercise (another bell, another set-up), so it is worth saying.
fn changed(session: &Session, prev: &Step, next: &Step) -> bool {
    prev.ex != next.ex && session.exercises[prev.ex].id != session.exercises[next.ex].id
}

/// A line for a timer crossing a mark between two ticks: "10 seconds" before a rest ends, "rest's
/// up" when a rest you start yourself is over, "halfway" in a long timed set.
pub fn timer(session: &Session, s: &State, before_left: f64, left: f64, _kg: impl Fn(usize) -> Option<u32>) -> Option<String> {
    let crossed = |mark: f64| before_left > mark && left <= mark;
    match s.phase {
        Phase::Rest if !s.rest_manual(session) => {
            let total = s.i.checked_sub(1).and_then(|p| session.steps.get(p)).map_or(0, |p| p.rest + s.extra);
            let auto = session.steps.get(s.i).is_some_and(|st| st.auto);
            if total >= 30 && crossed(10.0) {
                if !auto {
                    return Some("10 seconds.".into());
                }
                // Starting by itself: say what. The same exercise again needs only the count.
                let st = session.steps.get(s.i)?;
                let prev = &session.steps[s.i - 1];
                return Some(match count(st) {
                    Some(c) if !changed(session, prev, st) => format!("10 seconds. {c} next."),
                    _ => format!("10 seconds. {} next.", name(session, s.i)?),
                });
            }
            if !auto && crossed(0.0) {
                // What's next was said as the rest began. The first time, say how to go on.
                let first = !session.steps[..s.i.saturating_sub(1)].iter().any(|p| p.rest > 0 && !p.rest_manual);
                return Some(if first { "Rest's up. Say go when you're ready.".into() } else { "Rest's up.".into() });
            }
            None
        }
        Phase::Work => {
            let st = session.steps.get(s.i)?;
            let total = st.work?;
            // Each side of a hold is timed on its own, and the switch is said; no halfway then.
            let halfway = total >= 30 && !session.exercises[st.ex].two_sides();
            (halfway && crossed(f64::from(total) / 2.0)).then(|| "Halfway.".to_string())
        }
        _ => None,
    }
}

/// "Rest: 40 seconds left", for "how long?".
pub fn time_left(session: &Session, s: &State, now: i64) -> String {
    match s.phase {
        Phase::Rest if s.rest_manual(session) => format!("Resting {}. Say go when you're ready.", duration(s.elapsed(now) as u32)),
        Phase::Rest => {
            let left = s.rest_left(session, now);
            if left <= 0.0 { "Rest is over.".into() } else { format!("{} left.", duration(left.ceil() as u32)) }
        }
        Phase::Work => match s.work_left(session, now) {
            Some(l) => format!("{} left.", duration(l.max(0.0).ceil() as u32)),
            None => format!("{} so far.", duration(s.elapsed(now) as u32)),
        },
        _ => "No timer running.".into(),
    }
}

/// What the screen shows now, for "say that again" or when the coach is first switched on.
/// The screen in a line, for the command model: it was trained on lines in exactly this form
/// ("Resting after Goblet squat set 2 of 3. Next: Goblet squat set 3 of 3"), so keep them so.
pub fn screen_line(session: &Session, s: &State, kg: impl Fn(usize) -> Option<u32>) -> String {
    let done = "Finished workout. Asking how hard it was, 1 to 10".to_string();
    let Some(st) = session.steps.get(s.i) else { return done };
    let ex = &session.exercises[st.ex];
    let set = |st: &Step| format!("set {} of {}", st.set, st.of);
    let target = |st: &Step, ex: &SessionExercise| {
        let mut t = match ex.reps {
            Some([lo, hi]) if lo == hi => format!("target {lo} reps"),
            Some([lo, hi]) => format!("target {lo}-{hi} reps"),
            None => String::new(),
        };
        if ex.per_side && !t.is_empty() {
            t.push_str(" each side");
        }
        if let Some(k) = kg(st.ex) {
            if !t.is_empty() {
                t.push_str(", ");
            }
            t.push_str(&format!("{k} kg"));
        }
        if t.is_empty() { String::new() } else { format!(", {t}") }
    };
    if s.paused() && matches!(s.phase, Phase::Work | Phase::Rest | Phase::Ready) {
        return format!("Paused during {} {}", ex.name, set(st));
    }
    match s.phase {
        Phase::Work => match st.work {
            Some(w) if ex.per_side => {
                format!("Set in progress: {}, {} side, {w} s", ex.name, if s.side == crate::player::Side::Left { "left" } else { "right" })
            }
            Some(w) => format!("Set in progress: {}, {}, {w} s", ex.name, set(st)),
            None => format!("Set in progress: {}, {}{}", ex.name, set(st), target(st, ex)),
        },
        Phase::Rest => {
            let before = s.i.checked_sub(1).and_then(|j| session.steps.get(j).map(|b| (b, &session.exercises[b.ex])));
            match before {
                Some((b, bex)) => format!("Resting after {} {}. Next: {} {}", bex.name, set(b), ex.name, set(st)),
                None => format!("Resting. Next: {} {}", ex.name, set(st)),
            }
        }
        Phase::Ready => format!("Ready: {} {}{}", ex.name, set(st), target(st, ex)),
        Phase::Feedback | Phase::Done | Phase::Idle => done,
    }
}

pub fn now_line(session: &Session, s: &State, kg: impl Fn(usize) -> Option<u32>) -> String {
    let Some(st) = session.steps.get(s.i) else { return "No steps.".into() };
    let ex = &session.exercises[st.ex];
    match s.phase {
        Phase::Ready => format!("Up now: {}. {}. Say go to start.", ex.name, target(ex, st, kg(st.ex))),
        Phase::Work => format!("{}. {}.", ex.name, target(ex, st, kg(st.ex))),
        Phase::Rest => next_line(session, s.i, kg(st.ex)).unwrap_or_default(),
        Phase::Feedback => "How hard was that, from 1 to 10?".into(),
        Phase::Done => "All done.".into(),
        Phase::Idle => "No steps.".into(),
    }
}
