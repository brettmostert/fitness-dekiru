//! Turns a workout into the ordered steps the player walks through.

use crate::model::{StepKind, Workout};

/// One go at an exercise, in one round of its set. Rest steps are not steps here: they become
/// the rest after the step before them.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// Index into the session's exercises.
    pub ex: usize,
    /// Index of the item (step or set) in the workout, routines filled in.
    pub block: usize,
    /// Warm-up, exercise or cool-down. Only exercise steps count in stats.
    pub kind: StepKind,
    /// Round of the set, from 1, and how many rounds it has.
    pub set: u32,
    pub of: u32,
    /// The set has more than one exercise, so its rounds are a circuit.
    pub circuit: bool,
    /// Rest after this step, in seconds.
    pub rest: u32,
    /// The rest after this step lasts until you move on.
    pub rest_manual: bool,
    /// Time target in seconds; the step ends on its own when it runs out.
    pub work: Option<u32>,
    /// Starts by itself when the timed rest before it ends (timed work after timed work in a set).
    pub auto: bool,
    /// What `auto` is as the workout has it, before anyone chooses: see [`Session::auto_start`].
    pub auto_base: bool,
}

/// A workout ready to play: its exercises with the weight chosen, and the steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub name: String,
    pub exercises: Vec<SessionExercise>,
    pub steps: Vec<Step>,
}

/// One exercise step of the workout as played. An exercise used twice appears twice.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionExercise {
    pub id: String,
    pub name: String,
    pub reps: Option<[u32; 2]>,
    /// The weight to log: the step's weight, or the low end of its range.
    pub kg: Option<u32>,
    /// The weight as the workout gives it: "8 kg" or "8–12 kg".
    pub weight: Option<String>,
    /// The weight range in kg, low and high (equal for one weight).
    pub range: Option<[u32; 2]>,
    pub per_side: bool,
    pub cue: String,
    /// The step's own note, such as "alternate arms".
    pub note: String,
}

impl SessionExercise {
    /// Done once per side, one side after the other ("each side"); not alternating within the set.
    pub fn two_sides(&self) -> bool {
        self.per_side && !self.note.to_lowercase().contains("alternat")
    }
}

impl Session {
    /// Whether each set starts by itself when the rest before it ends: always (`Some(true)`;
    /// a rest held until you're ready still waits, and a step with no rest before it still waits
    /// for "go" unless the workout runs it on), never (`Some(false)`), or as the workout has it
    /// (`None`: timed intervals in a row run on).
    pub fn auto_start(&mut self, choice: Option<bool>) {
        for i in 1..self.steps.len() {
            let prev = &self.steps[i - 1];
            let base = self.steps[i].auto_base;
            self.steps[i].auto = match choice {
                None => base,
                Some(false) => false,
                Some(true) => !prev.rest_manual && (prev.rest > 0 || base),
            };
        }
    }
}

/// What the player needs to know about an exercise from the library.
pub struct ExerciseInfo {
    pub name: String,
    pub cue: String,
    pub per_side: bool,
}

/// Builds the session from a workout with its routines filled in. A rest before any exercise
/// has nothing to follow and is dropped. `info` looks an exercise up in the library. Weights are
/// as the workout sets them.
pub fn build(name: &str, workout: &Workout, info: impl Fn(&str) -> ExerciseInfo) -> Session {
    let mut exercises = Vec::new();
    let mut steps: Vec<Step> = Vec::new();
    for (b, item) in workout.items.iter().enumerate() {
        let list = item.steps();
        let times = item.times().clamp(1, 50);
        let circuit = list.iter().filter(|s| s.kind != StepKind::Rest).count() > 1;
        // Each exercise step gets one entry, shared by its rounds.
        let mut ex_of = Vec::new();
        for st in list {
            ex_of.push(exercises.len());
            if st.kind == StepKind::Rest {
                continue;
            }
            let id = st.exercise.clone().unwrap_or_default();
            let i = info(&id);
            exercises.push(SessionExercise {
                kg: st.weight.map(|w| w.min),
                weight: st.weight.map(|w| w.text()),
                range: st.weight.map(|w| [w.min, w.top()]),
                id,
                name: i.name,
                reps: st.target.reps(),
                per_side: i.per_side,
                cue: i.cue,
                note: st.note.clone(),
            });
        }
        for k in 1..=times {
            for (j, st) in list.iter().enumerate() {
                if st.kind == StepKind::Rest {
                    if let Some(prev) = steps.last_mut() {
                        match st.target.seconds() {
                            Some(sec) => prev.rest += sec,
                            None => prev.rest_manual = true,
                        }
                    }
                    continue;
                }
                let work = st.target.seconds();
                let auto = work.is_some() && steps.last().is_some_and(|p| p.block == b && p.work.is_some() && !p.rest_manual);
                steps.push(Step {
                    ex: ex_of[j],
                    block: b,
                    kind: st.kind,
                    set: k,
                    of: times,
                    circuit,
                    rest: 0,
                    rest_manual: false,
                    work,
                    auto,
                    auto_base: auto,
                });
            }
        }
    }
    Session { name: name.to_string(), exercises, steps }
}
