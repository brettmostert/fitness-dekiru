//! The domain: equipment, exercises, workouts (steps, and sets that repeat steps), routines
//! (steps saved once and shared, such as a standard warm-up) and plans (weeks, each with
//! workouts on set days). These types are also the JSON formats (`kblibrary/2`, `kbplan/5`).
//!
//! There are no levels: to progress, duplicate a workout and name it as you like.

use serde::{Deserialize, Serialize};

pub const PLAN_FORMAT: &str = "kbplan/5";
pub const LIBRARY_FORMAT: &str = "kblibrary/2";

/// Something an exercise is done with, such as a kettlebell. Bodyweight exercises have none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equipment {
    pub id: String,
    pub name: String,
}

/// The id of the built-in kettlebell equipment; exercises using it get bell weights.
pub const KETTLEBELL: &str = "kettlebell";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTube {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
}

/// Media for an exercise. `video` holds one file, or right then left for one-arm moves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub video: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Stored now, played from phase 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub youtube: Option<YouTube>,
}

/// A movement. How much of it to do (reps or time) belongs to the workout, not the exercise.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exercise {
    pub id: String,
    pub name: String,
    /// Equipment id, or None for bodyweight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipment: Option<String>,
    /// Done one side at a time (one arm, one leg).
    #[serde(default)]
    pub per_side: bool,
    #[serde(default)]
    pub muscles: Vec<String>,
    #[serde(default)]
    pub cue: String,
    #[serde(default)]
    pub media: Media,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub format: String,
    #[serde(default)]
    pub equipment: Vec<Equipment>,
    pub exercises: Vec<Exercise>,
}

/// When a step is done: after some reps, after a time, or when you say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Target {
    /// At least `min` reps, up to `max` when it is a range.
    Reps {
        min: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<u32>,
    },
    Time {
        seconds: u32,
    },
    /// Until you move on yourself (rest steps only).
    Manual,
}

impl Target {
    pub fn text(&self) -> String {
        match *self {
            Target::Reps { min, max: Some(max) } if max > min => format!("{min}–{max} reps"),
            Target::Reps { min, .. } => format!("{min} reps"),
            Target::Time { seconds } => clock(seconds),
            Target::Manual => "until you're ready".into(),
        }
    }

    pub fn seconds(&self) -> Option<u32> {
        match *self {
            Target::Time { seconds } => Some(seconds),
            _ => None,
        }
    }

    /// The rep range, top equal to bottom for an exact count.
    pub fn reps(&self) -> Option<[u32; 2]> {
        match *self {
            Target::Reps { min, max } => Some([min, max.unwrap_or(min).max(min)]),
            _ => None,
        }
    }
}

/// "0:30", "1:30", "12:00".
pub fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Reads "30", "0:30", "01:30" or "1:02:00" as seconds.
pub fn parse_clock(s: &str) -> Option<u32> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut total = 0u32;
    for (i, p) in parts.iter().enumerate() {
        let n: u32 = p.trim().parse().ok()?;
        if i > 0 && n >= 60 {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(n)?;
    }
    Some(total)
}

/// The weight for an exercise that uses equipment: one weight, or a range to pick from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weight {
    pub min: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}

impl Weight {
    pub fn text(&self) -> String {
        match self.max {
            Some(m) if m > self.min => format!("{}–{m} kg", self.min),
            _ => format!("{} kg", self.min),
        }
    }

    pub fn top(&self) -> u32 {
        self.max.unwrap_or(self.min).max(self.min)
    }
}

/// What a step is for. Warm-up and cool-down play like exercises but do not count in stats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Warmup,
    #[default]
    Exercise,
    Rest,
    Cooldown,
}

impl StepKind {
    pub const ALL: [StepKind; 4] = [StepKind::Warmup, StepKind::Exercise, StepKind::Rest, StepKind::Cooldown];

    pub fn label(self) -> &'static str {
        match self {
            StepKind::Warmup => "Warm-up",
            StepKind::Exercise => "Exercise",
            StepKind::Rest => "Rest",
            StepKind::Cooldown => "Cool-down",
        }
    }
}

/// One thing to do: an exercise (or warm-up, cool-down) to a target, or a rest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub kind: StepKind,
    /// The exercise, for every kind but rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exercise: Option<String>,
    pub target: Target,
    /// For exercises that use equipment; None is "not set".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<Weight>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Step {
    pub fn rest(target: Target) -> Step {
        Step { kind: StepKind::Rest, exercise: None, target, weight: None, note: String::new() }
    }

    pub fn exercise(kind: StepKind, exercise: &str, target: Target) -> Step {
        Step { kind, exercise: Some(exercise.to_string()), target, weight: None, note: String::new() }
    }
}

/// A workout is a list of items: steps, sets that repeat their steps, and shared routines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Item {
    Step(Step),
    /// The steps done `times` times through, in order.
    Set {
        times: u32,
        steps: Vec<Step>,
    },
    /// A shared routine's items, in place.
    Routine {
        routine: String,
    },
}

impl Item {
    /// The steps inside, once through (none for a routine, before it is filled in).
    pub fn steps(&self) -> &[Step] {
        match self {
            Item::Step(s) => std::slice::from_ref(s),
            Item::Set { steps, .. } => steps,
            Item::Routine { .. } => &[],
        }
    }

    pub fn times(&self) -> u32 {
        match self {
            Item::Set { times, .. } => *times,
            _ => 1,
        }
    }
}

/// Steps saved once and shared by many workouts, such as a standard warm-up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub items: Vec<Item>,
}

/// Where a workout sits in a training cycle, such as Foundation or Peak, and what that means.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// How hard a workout is, for filtering and for knowing where you are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Beginner,
    Intermediate,
    Advanced,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Beginner, Difficulty::Intermediate, Difficulty::Advanced];

    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Beginner => "Beginner",
            Difficulty::Intermediate => "Intermediate",
            Difficulty::Advanced => "Advanced",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workout {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Stage id, such as "build".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    pub items: Vec<Item>,
}

impl Workout {
    /// Every step once through, in order (routines not filled in).
    pub fn steps(&self) -> impl Iterator<Item = &Step> {
        self.items.iter().flat_map(Item::steps)
    }

    /// The routines this workout uses.
    pub fn routines(&self) -> impl Iterator<Item = &str> {
        self.items.iter().filter_map(|i| match i {
            Item::Routine { routine } => Some(routine.as_str()),
            _ => None,
        })
    }

    /// This workout with each routine's items in place, ready to play or show. A missing
    /// routine is left out.
    pub fn resolved(&self, routines: &[Routine]) -> Workout {
        let mut w = self.clone();
        w.items = self
            .items
            .iter()
            .flat_map(|i| match i {
                Item::Routine { routine } => routines.iter().find(|r| r.id == *routine).map(|r| r.items.clone()).unwrap_or_default(),
                other => vec![other.clone()],
            })
            .collect();
        w
    }
}

/// A workout on a day of the week ("Mon" … "Sun").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    pub day: String,
    pub workout: String,
}

/// The days of the week, in order, as plans write them.
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The weekday of a calendar day (days since 1970-01-01, a Thursday): 0 for Monday.
pub fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// How session numbers move when a plan is changed: each of `old`'s sessions, by number, with
/// the number it has in `new`, or None if it is gone. `week_map` gives where each old week (from
/// 0) went. Within a week, sessions pair up in order when the week still has as many (so moving a
/// week from Mon/Wed/Fri to Tue/Thu/Sat keeps them), and by weekday otherwise.
pub fn renumbering(old: &Plan, new: &Plan, week_map: impl Fn(usize) -> Option<usize>) -> Vec<(u32, Option<u32>)> {
    let (olds, news) = (old.sessions(), new.sessions());
    let in_week =
        |all: &[PlanSession<'_>], w: usize| all.iter().filter(|s| s.week as usize == w + 1).map(|s| (s.ordinal, s.day.to_string())).collect::<Vec<_>>();
    let mut out = Vec::new();
    for w in 0..old.weeks.len() {
        let before = in_week(&olds, w);
        let after = week_map(w).map(|nw| in_week(&news, nw)).unwrap_or_default();
        let same = before.len() == after.len();
        for (i, (n, day)) in before.iter().enumerate() {
            let to = if same { after.get(i).map(|x| x.0) } else { after.iter().find(|x| x.1 == *day).map(|x| x.0) };
            out.push((*n, to));
        }
    }
    out
}

/// The Monday of the week a calendar day falls in.
pub fn monday_of(day: i64) -> i64 {
    day - weekday(day) as i64
}

/// One week of a plan: what it is for, and a workout on each training day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanWeek {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus: String,
    /// Added with "Repeat week", as a copy of the week before it. Only these can be removed
    /// from the plan's page; the plan's own weeks change only in the editor.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
    pub days: Vec<Day>,
}

impl PlanWeek {
    pub fn on(&self, day: &str) -> Option<&str> {
        self.days.iter().find(|d| d.day == day).map(|d| d.workout.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub format: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Guidance such as when to step up a bell.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Equipment and exercises the plan needs that are not in the built-in library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equipment: Vec<Equipment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exercises: Vec<Exercise>,
    /// Every routine and workout the plan uses, so the file stands alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routines: Vec<Routine>,
    /// The stages the plan's workouts are in, in cycle order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<Stage>,
    pub workouts: Vec<Workout>,
    /// The usual training days ("Mon", "Wed", "Fri"), given to new weeks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub training_days: Vec<String>,
    /// When set, every second week trains on these days instead ("Tue", "Thu", "Sat").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternate_days: Vec<String>,
    /// The plan, week by week, in order. A week may train on other days than the pattern.
    pub weeks: Vec<PlanWeek>,
}

/// One scheduled workout, flattened: its place in plan order and where it sits.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanSession<'a> {
    /// Position in plan order, from 1.
    pub ordinal: u32,
    /// Plan week, from 1.
    pub week: u32,
    pub focus: &'a str,
    pub day: &'a str,
    pub workout: &'a Workout,
}

impl PlanSession<'_> {
    /// Its calendar day, for a plan whose week 1 starts on the Monday `start`.
    pub fn date(&self, start: i64) -> i64 {
        start + 7 * (i64::from(self.week) - 1) + DAYS.iter().position(|d| *d == self.day).unwrap_or(0) as i64
    }
}

impl Plan {
    pub fn workout(&self, id: &str) -> Option<&Workout> {
        self.workouts.iter().find(|w| w.id == id)
    }

    /// Every scheduled workout in plan order: week by week, each week's days in weekday order.
    pub fn sessions(&self) -> Vec<PlanSession<'_>> {
        let mut out = Vec::new();
        for (n, wk) in self.weeks.iter().enumerate() {
            let mut days: Vec<&Day> = wk.days.iter().collect();
            days.sort_by_key(|d| DAYS.iter().position(|x| *x == d.day).unwrap_or(7));
            for d in days {
                let Some(workout) = self.workout(&d.workout) else { continue };
                out.push(PlanSession { ordinal: out.len() as u32 + 1, week: n as u32 + 1, focus: &wk.focus, day: &d.day, workout });
            }
        }
        out
    }

    pub fn weeks(&self) -> u32 {
        self.weeks.len() as u32
    }

    /// How many sessions the weeks before week `n` (from 0) hold, and how many week `n` holds.
    fn week_span(&self, n: usize) -> (u32, u32) {
        let sessions = self.sessions();
        let before = sessions.iter().filter(|s| (s.week as usize) <= n).count() as u32;
        let within = sessions.iter().filter(|s| s.week as usize == n + 1).count() as u32;
        (before, within)
    }

    /// Repeats week `n` (from 0): a copy of it goes in right after, and the weeks after move
    /// down one. Returns the sessions through week `n` and how many were added, so recorded
    /// session numbers after them can move to match; None if there is no such week.
    pub fn repeat_week(&mut self, n: usize) -> Option<(u32, u32)> {
        let mut copy = self.weeks.get(n)?.clone();
        let (before, within) = self.week_span(n);
        copy.repeat = true;
        self.weeks.insert(n + 1, copy);
        Some((before + within, within))
    }

    /// The week (from 0) and weekday a calendar day falls on, for a plan starting on the Monday
    /// `start`; None before the plan or after its last week.
    pub fn slot_on(&self, start: i64, day: i64) -> Option<(usize, &'static str)> {
        let off = day - start;
        let week = usize::try_from(off.div_euclid(7)).ok()?;
        (off >= 0 && week < self.weeks.len()).then(|| (week, DAYS[weekday(day)]))
    }

    /// The days a session could move to: the `n` days from `from` that are in the plan and have
    /// no workout yet.
    pub fn free_dates(&self, start: i64, from: i64, n: i64) -> Vec<i64> {
        (from..from + n).filter(|d| self.slot_on(start, *d).is_some_and(|(w, day)| self.weeks[w].on(day).is_none())).collect()
    }

    /// Moves one session, week `week` (from 0) on `day`, to a free day; nothing else moves.
    /// Returns each session's number before and after (only those that changed), so recorded
    /// sessions can follow; None if there is no such session or the day is taken.
    pub fn reschedule(&mut self, week: usize, day: &str, to_week: usize, to_day: &str) -> Option<Vec<(u32, u32)>> {
        let to_day = DAYS.into_iter().find(|d| *d == to_day)?;
        if self.weeks.get(to_week)?.on(to_day).is_some() {
            return None;
        }
        let i = self.weeks.get(week)?.days.iter().position(|d| d.day == day)?;
        let slot = |s: &PlanSession| (s.week as usize - 1, s.day.to_string());
        let before: Vec<((usize, String), u32)> = self.sessions().iter().map(|s| (slot(s), s.ordinal)).collect();
        let mut moved = self.weeks[week].days.remove(i);
        moved.day = to_day.to_string();
        self.weeks[to_week].days.push(moved);
        // Keep the week's days in weekday order, as written by hand.
        self.weeks[to_week].days.sort_by_key(|d| DAYS.iter().position(|x| *x == d.day).unwrap_or(7));
        let after: Vec<((usize, String), u32)> = self.sessions().iter().map(|s| (slot(s), s.ordinal)).collect();
        let mut map = Vec::new();
        for (k, old) in before {
            let k = if k == (week, day.to_string()) { (to_week, to_day.to_string()) } else { k };
            if let Some((_, new)) = after.iter().find(|(a, _)| *a == k)
                && *new != old
            {
                map.push((old, *new));
            }
        }
        Some(map)
    }

    /// Removes week `n` (from 0), if it was added with `repeat_week`. Returns the sessions before
    /// it and how many it held; None if there is no such week or it is one of the plan's own.
    pub fn remove_week(&mut self, n: usize) -> Option<(u32, u32)> {
        if !self.weeks.get(n)?.repeat {
            return None;
        }
        let span = self.week_span(n);
        self.weeks.remove(n);
        Some(span)
    }

    /// Every day any week trains on, in weekday order: the columns of the plan grid.
    pub fn columns(&self) -> Vec<&'static str> {
        DAYS.into_iter().filter(|d| self.weeks.iter().any(|w| w.on(d).is_some())).collect()
    }

    /// The days week `n` (from 0) trains on by the plan's pattern.
    pub fn pattern_for(&self, n: usize) -> &[String] {
        if n % 2 == 1 && !self.alternate_days.is_empty() { &self.alternate_days } else { &self.training_days }
    }

    /// Checks that every reference resolves and every number makes sense.
    pub fn validate(&self, known_exercise: impl Fn(&str) -> bool) -> Vec<String> {
        let mut problems = Vec::new();
        if self.format != PLAN_FORMAT {
            problems.push(format!("Unsupported format \"{}\" (expected {PLAN_FORMAT})", self.format));
        }
        let own = |id: &str| self.exercises.iter().any(|e| e.id == id);
        for w in &self.workouts {
            problems.extend(validate_workout(w, &self.routines, |id| known_exercise(id) || own(id)));
            if let Some(st) = &w.stage
                && !self.stages.iter().any(|x| x.id == *st)
            {
                problems.push(format!("{} is in missing stage {st}", w.name));
            }
        }
        for d in self.training_days.iter().chain(&self.alternate_days) {
            if !DAYS.contains(&d.as_str()) {
                problems.push(format!("Unknown training day {d}"));
            }
        }
        for (n, wk) in self.weeks.iter().enumerate() {
            for d in &wk.days {
                if wk.days.iter().filter(|x| x.day == d.day).count() > 1 {
                    problems.push(format!("Week {} has two workouts on {}", n + 1, d.day));
                }
                if self.workout(&d.workout).is_none() {
                    problems.push(format!("Week {} {} points at missing workout {}", n + 1, d.day, d.workout));
                }
                if !DAYS.contains(&d.day.as_str()) {
                    problems.push(format!("Week {}: unknown day {}", n + 1, d.day));
                }
            }
        }
        problems
    }
}

/// Checks a workout as it plays, with its routines filled in.
pub fn validate_workout(w: &Workout, routines: &[Routine], known_exercise: impl Fn(&str) -> bool) -> Vec<String> {
    let mut problems = Vec::new();
    for r in w.routines() {
        if !routines.iter().any(|x| x.id == r) {
            problems.push(format!("{} uses missing routine {r}", w.name));
        }
    }
    if w.name.trim().is_empty() {
        problems.push("A workout needs a name".into());
    }
    let w = &w.resolved(routines);
    if !w.steps().any(|s| s.kind != StepKind::Rest) {
        problems.push(format!("{} has no exercises", w.name));
    }
    problems.extend(validate_items(&w.name, &w.items, &known_exercise));
    problems
}

/// Checks steps and sets (a workout's or a routine's).
pub fn validate_items(name: &str, items: &[Item], known_exercise: &impl Fn(&str) -> bool) -> Vec<String> {
    let mut problems = Vec::new();
    for i in items {
        if let Item::Set { times, steps } = i
            && (*times == 0 || steps.is_empty())
        {
            problems.push(format!("{name} has an empty set"));
        }
        for st in i.steps() {
            let what = st.exercise.clone().unwrap_or_else(|| st.kind.label().to_string());
            match (st.kind, &st.exercise) {
                (StepKind::Rest, _) => {}
                (_, None) => problems.push(format!("{name}: a {} step needs an exercise", st.kind.label().to_lowercase())),
                (_, Some(e)) if !known_exercise(e) => problems.push(format!("{name} uses unknown exercise {e}")),
                _ => {}
            }
            match st.target {
                Target::Reps { min: 0, .. } => problems.push(format!("{name}: {what} needs at least 1 rep")),
                Target::Reps { min, max: Some(max) } if max < min => problems.push(format!("{name}: {what} has a rep range that runs backwards")),
                Target::Time { seconds: 0 } => problems.push(format!("{name}: {what} needs a time")),
                Target::Reps { .. } if st.kind == StepKind::Rest => problems.push(format!("{name}: a rest is timed or manual, not reps")),
                Target::Manual if st.kind != StepKind::Rest => problems.push(format!("{name}: {what} needs reps or a time")),
                _ => {}
            }
            if let Some(wt) = st.weight
                && wt.max.is_some_and(|m| m < wt.min)
            {
                problems.push(format!("{name}: {what} has a weight range that runs backwards"));
            }
        }
    }
    problems
}

/// "8–12 reps · 8–12 kg", "0:40", "Rest 1:30".
pub fn step_text(st: &Step) -> String {
    let mut t = match st.kind {
        StepKind::Rest => format!("Rest {}", st.target.text()),
        _ => st.target.text(),
    };
    if let Some(w) = st.weight {
        t.push_str(" · ");
        t.push_str(&w.text());
    }
    t
}

/// Pairs the set at `i` with the next one: the first set's exercises, then the second set's
/// steps, repeated the larger number of times. A pair (or superset) alternates two exercises
/// and rests after both. Returns false if `i` and `i + 1` aren't both sets.
pub fn pair_sets(items: &mut Vec<Item>, i: usize) -> bool {
    let (Some(Item::Set { times: ta, steps: sa }), Some(Item::Set { times: tb, steps: sb })) = (items.get(i), items.get(i + 1)) else {
        return false;
    };
    let mut steps: Vec<Step> = sa.iter().filter(|s| s.kind != StepKind::Rest).cloned().collect();
    steps.extend(sb.iter().cloned());
    if sb.last().is_none_or(|s| s.kind != StepKind::Rest)
        && let Some(r) = sa.iter().rev().find(|s| s.kind == StepKind::Rest)
    {
        steps.push(r.clone());
    }
    let times = (*ta).max(*tb);
    items.splice(i..=i + 1, [Item::Set { times, steps }]);
    true
}

/// Splits the set at `i` into one set per exercise, each keeping the rests that follow it; an
/// exercise with none gets the set's last rest. Returns false unless it has two or more.
pub fn split_set(items: &mut Vec<Item>, i: usize) -> bool {
    let Some(Item::Set { times, steps }) = items.get(i) else { return false };
    if steps.iter().filter(|s| s.kind != StepKind::Rest).count() < 2 {
        return false;
    }
    let last_rest = steps.iter().rev().find(|s| s.kind == StepKind::Rest).cloned();
    let mut groups: Vec<Vec<Step>> = Vec::new();
    for st in steps {
        match (st.kind, groups.last_mut()) {
            (StepKind::Rest, Some(g)) => g.push(st.clone()),
            (StepKind::Rest, None) => {}
            _ => groups.push(vec![st.clone()]),
        }
    }
    for g in &mut groups {
        if g.len() == 1
            && let Some(r) = &last_rest
        {
            g.push(r.clone());
        }
    }
    let times = *times;
    let sets: Vec<Item> = groups.into_iter().map(|steps| Item::Set { times, steps }).collect();
    items.splice(i..=i, sets);
    true
}
