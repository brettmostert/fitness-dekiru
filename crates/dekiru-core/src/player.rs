//! The session player as an event log. Every tap (or, in phase 2, every voice command) is an
//! event; the screen is worked out by replaying them, so undo, reloads and crash recovery are
//! free. Ported from the web player in the original Claude project, and compatible with its
//! saved runs.

use crate::session::Session;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Right,
    Left,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Right => Side::Left,
            Side::Left => Side::Right,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Side::Right => "right",
            Side::Left => "left",
        }
    }
}

/// Seconds between starting a set and its clock running.
pub const COUNT_IN: u32 = 3;

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    StartSet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<Side>,
        /// Seconds of count-in before the set's clock starts: it shows below zero, and the coach
        /// has time to finish what it says. 0 in sessions recorded before there was one.
        #[serde(default, skip_serializing_if = "is_zero")]
        count_in: u32,
    },
    EndSet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reps: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kg: Option<u32>,
    },
    SwitchSide {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<Side>,
    },
    LogReps {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reps: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kg: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exercise: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        set: Option<u32>,
    },
    AddRest {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seconds: Option<u32>,
    },
    Pause,
    Resume,
    SkipSet,
    Undo,
    Finish {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feel: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notes: Option<String>,
    },
}

impl EventKind {
    /// Starting a set, by hand, by voice, or as its rest ends: with the count-in.
    pub fn start_set() -> EventKind {
        EventKind::StartSet { side: None, count_in: COUNT_IN }
    }
}

/// One thing that happened, at `at` milliseconds since the Unix epoch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: i64,
    /// Set on events the timers raise, so a duplicate for a step already passed does nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    #[serde(flatten)]
    pub kind: EventKind,
}

impl Event {
    pub fn new(at: i64, kind: EventKind) -> Self {
        Event { at, step: None, kind }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The session has no steps.
    Idle,
    /// Waiting for the first set, or for a set after a skip.
    Ready,
    Work,
    Rest,
    /// All sets done; waiting for how it felt.
    Feedback,
    Done,
}

/// One logged set.
#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub step: usize,
    pub ex: usize,
    pub set: u32,
    pub reps: Option<u32>,
    pub kg: Option<u32>,
    pub secs: u32,
    pub skipped: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub phase: Phase,
    /// Current step index.
    pub i: usize,
    /// When the current phase began (ms), shifted forward by pauses.
    pub t0: i64,
    /// Extra rest added, in seconds.
    pub extra: u32,
    pub paused_at: Option<i64>,
    pub logs: Vec<Log>,
    pub side: Side,
    pub begun: Option<i64>,
    pub ended: Option<i64>,
    pub effort: Option<u8>,
    pub feel: Option<String>,
    pub notes: Option<String>,
    /// Events that count (after undo).
    pub n: usize,
}

impl State {
    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    /// Seconds since the current phase began, not counting pauses.
    pub fn elapsed(&self, now: i64) -> f64 {
        let to = self.paused_at.unwrap_or(now);
        ((to - self.t0).max(0)) as f64 / 1000.0
    }

    /// Seconds of the set's count-in still to go (0 once its clock runs, and outside a set).
    pub fn count_in_left(&self, now: i64) -> f64 {
        if self.phase != Phase::Work {
            return 0.0;
        }
        let to = self.paused_at.unwrap_or(now);
        ((self.t0 - to).max(0)) as f64 / 1000.0
    }

    /// The rest now lasts until you move on (a manual rest step).
    pub fn rest_manual(&self, session: &Session) -> bool {
        self.phase == Phase::Rest && self.i.checked_sub(1).and_then(|p| session.steps.get(p)).is_some_and(|s| s.rest_manual)
    }

    /// Rest seconds left (negative once over).
    pub fn rest_left(&self, session: &Session, now: i64) -> f64 {
        // The rest belongs to the step just finished.
        let rest = match self.i.checked_sub(1).and_then(|p| session.steps.get(p)) {
            Some(prev) => prev.rest,
            None => 0,
        };
        f64::from(rest + self.extra) - self.elapsed(now)
    }

    /// Time limit seconds left in the current work phase, if the step has one.
    pub fn work_left(&self, session: &Session, now: i64) -> Option<f64> {
        let limit = session.steps.get(self.i)?.work?;
        Some(f64::from(limit) - self.elapsed(now))
    }

    pub fn last_log(&self) -> Option<&Log> {
        self.logs.last()
    }
}

/// Rebuilds the player state from the event log.
pub fn replay(session: &Session, events: &[Event]) -> State {
    let mut list: Vec<&Event> = Vec::with_capacity(events.len());
    for e in events {
        if matches!(e.kind, EventKind::Undo) {
            list.pop();
        } else {
            list.push(e);
        }
    }
    let steps = &session.steps;
    let mut s = State {
        phase: if steps.is_empty() { Phase::Idle } else { Phase::Ready },
        i: 0,
        t0: 0,
        extra: 0,
        paused_at: None,
        logs: Vec::new(),
        side: Side::Right,
        begun: None,
        ended: None,
        effort: None,
        feel: None,
        notes: None,
        n: list.len(),
    };
    let next = |s: &mut State, at: i64, rest: bool| {
        s.side = Side::Right;
        s.extra = 0;
        s.t0 = at;
        if s.i + 1 >= steps.len() {
            s.phase = Phase::Feedback;
        } else {
            s.i += 1;
            s.phase = if rest { Phase::Rest } else { Phase::Ready };
        }
    };
    for e in list {
        let live = matches!(s.phase, Phase::Work | Phase::Rest);
        if let Some(p) = s.paused_at
            && !matches!(e.kind, EventKind::Pause)
        {
            s.t0 += e.at - p;
            s.paused_at = None;
            if matches!(e.kind, EventKind::Resume) {
                continue;
            }
        }
        if e.step.is_some_and(|st| st != s.i) {
            continue;
        }
        match &e.kind {
            EventKind::StartSet { side, count_in } if matches!(s.phase, Phase::Ready | Phase::Rest) => {
                s.phase = Phase::Work;
                s.t0 = e.at + i64::from(*count_in) * 1000;
                s.extra = 0;
                s.side = side.unwrap_or(Side::Right);
                s.begun.get_or_insert(e.at);
            }
            EventKind::EndSet { reps, kg } => {
                if s.phase == Phase::Work {
                    let st = &steps[s.i];
                    let ex = &session.exercises[st.ex];
                    s.logs.push(Log {
                        step: s.i,
                        ex: st.ex,
                        set: st.set,
                        reps: *reps,
                        kg: kg.or(ex.kg),
                        secs: ((e.at - s.t0).max(0) / 1000) as u32,
                        skipped: false,
                    });
                    // No rest after it (warm-up moves): straight to ready, not an overdue rest. A
                    // station that starts by itself still needs its rest phase to start from.
                    let rests = st.rest > 0 || st.rest_manual || steps.get(s.i + 1).is_some_and(|n| n.auto);
                    next(&mut s, e.at, rests);
                } else if let Some(last) = s.logs.last_mut() {
                    // "Set done" was tapped, and the reps or the bell come afterwards.
                    if last.reps.is_none() && reps.is_some() {
                        last.reps = *reps;
                    }
                    if kg.is_some() {
                        last.kg = *kg;
                    }
                }
            }
            EventKind::LogReps { reps, kg, exercise, set } => {
                let target = if exercise.is_none() && set.is_none() {
                    s.logs.last_mut()
                } else {
                    s.logs.iter_mut().rev().find(|l| exercise.as_ref().is_none_or(|x| session.exercises[l.ex].id == *x) && set.is_none_or(|n| l.set == n))
                };
                if let Some(t) = target {
                    if reps.is_some() {
                        t.reps = *reps;
                    }
                    if kg.is_some() {
                        t.kg = *kg;
                    }
                }
            }
            EventKind::SwitchSide { side } => {
                s.side = side.unwrap_or(s.side.other());
                // A timed hold "each side" times each side in full.
                if s.phase == Phase::Work && steps.get(s.i).is_some_and(|st| st.work.is_some() && session.exercises[st.ex].two_sides()) {
                    s.t0 = e.at;
                }
            }
            EventKind::AddRest { seconds } if s.phase == Phase::Rest => s.extra += seconds.unwrap_or(30),
            EventKind::SkipSet if matches!(s.phase, Phase::Ready | Phase::Rest | Phase::Work) => {
                let st = &steps[s.i];
                s.logs.push(Log { step: s.i, ex: st.ex, set: st.set, reps: Some(0), kg: None, secs: 0, skipped: true });
                next(&mut s, e.at, false);
            }
            EventKind::Pause if live && s.paused_at.is_none() => s.paused_at = Some(e.at),
            EventKind::Finish { effort, feel, notes } => {
                s.phase = Phase::Done;
                s.ended = Some(e.at);
                s.effort = *effort;
                s.feel = feel.clone();
                s.notes = notes.clone();
            }
            _ => {}
        }
    }
    s
}

/// The event the timers raise now, if any: a time limit ending a set, or (in circuits) the
/// rest ending and the next interval starting.
pub fn due(session: &Session, s: &State, now: i64) -> Option<Event> {
    if s.paused() {
        return None;
    }
    match s.phase {
        Phase::Work => {
            let left = s.work_left(session, now)?;
            if left > 0.0 {
                return None;
            }
            // The first side of a timed hold is up: on to the other side, then the set ends.
            let st = session.steps.get(s.i)?;
            let kind = if session.exercises[st.ex].two_sides() && s.side == Side::Right {
                EventKind::SwitchSide { side: Some(Side::Left) }
            } else {
                EventKind::EndSet { reps: None, kg: None }
            };
            Some(Event { at: now, step: Some(s.i), kind })
        }
        Phase::Rest if session.steps.get(s.i).is_some_and(|st| st.auto) && !s.rest_manual(session) => {
            (s.rest_left(session, now) <= 0.0).then_some(Event { at: now, step: Some(s.i), kind: EventKind::start_set() })
        }
        _ => None,
    }
}

/// A finished set, ready to store for stats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRow {
    pub exercise: String,
    pub set: u32,
    pub reps: Option<u32>,
    pub kg: Option<u32>,
    pub seconds: u32,
    pub skipped: bool,
    /// The rep range the set aimed for, low and high, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<[u32; 2]>,
}

impl SetRow {
    /// Reached at least the low end of the rep target.
    pub fn hit(&self) -> Option<bool> {
        let [lo, _] = self.target?;
        Some(!self.skipped && self.reps.is_some_and(|r| r >= lo))
    }
}

/// The logged exercise steps, for stats. Warm-up and cool-down stay in the event log only.
pub fn set_rows(session: &Session, s: &State) -> Vec<SetRow> {
    s.logs
        .iter()
        .filter(|l| session.steps.get(l.step).is_none_or(|st| st.kind == crate::model::StepKind::Exercise))
        .map(|l| SetRow {
            exercise: session.exercises[l.ex].id.clone(),
            set: l.set,
            reps: l.reps,
            kg: l.kg,
            seconds: l.secs,
            skipped: l.skipped,
            target: if session.steps.get(l.step).is_some_and(|st| st.work.is_some()) { None } else { session.exercises[l.ex].reps },
        })
        .collect()
}
