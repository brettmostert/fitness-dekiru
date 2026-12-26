//! SQLite storage. SQLite is the source of truth; JSON (`kbplan/5`, `kblibrary/2`, `kbhistory/2`,
//! `kbbackup/4`) is how data enters and leaves. Sets get one row each so stats are plain SQL.

mod history;
mod schema;

pub use history::{BACKUP_FORMAT, Backup, HISTORY_FORMAT, History, RunRecord};

use dekiru_core::model::{Equipment, Exercise, Library, Plan, PlanWeek, Routine, Stage, Workout};
use dekiru_core::player::{Event, SetRow};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Db(rusqlite::Error),
    Json(serde_json::Error),
    Invalid(Vec<String>),
    NotFound(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Db(e) => write!(f, "database: {e}"),
            Error::Json(e) => write!(f, "JSON: {e}"),
            Error::Invalid(p) => write!(f, "invalid: {}", p.join("; ")),
            Error::NotFound(w) => write!(f, "not found: {w}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

/// Where an exercise came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Builtin,
    Custom,
    Plan(String),
}

impl Source {
    fn as_db(&self) -> String {
        match self {
            Source::Builtin => "builtin".into(),
            Source::Custom => "custom".into(),
            Source::Plan(id) => format!("plan:{id}"),
        }
    }
    fn from_db(s: &str) -> Self {
        match s {
            "builtin" => Source::Builtin,
            "custom" => Source::Custom,
            other => Source::Plan(other.trim_start_matches("plan:").to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LibraryEntry {
    pub exercise: Exercise,
    pub source: Source,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub active: bool,
    pub sessions: u32,
}

/// The parts of a plan kept in `plans.json`.
#[derive(serde::Serialize, serde::Deserialize)]
struct PlanBody {
    #[serde(default)]
    notes: String,
    #[serde(default)]
    training_days: Vec<String>,
    #[serde(default)]
    alternate_days: Vec<String>,
    weeks: Vec<PlanWeek>,
}

/// What a run was started from.
#[derive(Clone, Debug, PartialEq)]
pub struct NewRun {
    pub plan_id: Option<String>,
    /// The plan session's ordinal; None for ad hoc runs.
    pub plan_session: Option<u32>,
    pub workout_id: String,
    pub name: String,
    pub started: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunSummary {
    pub id: String,
    pub name: String,
    pub plan_id: Option<String>,
    pub plan_session: Option<u32>,
    pub workout_id: String,
    pub adhoc: bool,
    pub started: i64,
    pub ended: Option<i64>,
    pub effort: Option<u8>,
    pub sets: u32,
    pub reps: u32,
}

pub struct Store {
    db: Connection,
}

/// One run's sets of one exercise.
#[derive(Clone, Debug, PartialEq)]
pub struct ExerciseRun {
    pub run: String,
    pub name: String,
    pub started: i64,
    pub sets: Vec<SetRow>,
}

impl ExerciseRun {
    /// The heaviest bell used in a set that was done.
    pub fn top_kg(&self) -> Option<u32> {
        self.sets.iter().filter(|s| !s.skipped).filter_map(|s| s.kg).max()
    }

    pub fn reps(&self) -> u32 {
        self.sets.iter().filter(|s| !s.skipped).filter_map(|s| s.reps).sum()
    }

    /// "12 kg × 10, 10, 9" (or "10, 10, 9" with no weight).
    pub fn text(&self) -> String {
        let reps: Vec<String> = self.sets.iter().map(|s| if s.skipped { "–".into() } else { s.reps.map_or("?".into(), |r| r.to_string()) }).collect();
        let mut kgs: Vec<u32> = self.sets.iter().filter(|s| !s.skipped).filter_map(|s| s.kg).collect();
        kgs.dedup();
        match kgs.as_slice() {
            [] => reps.join(", "),
            [k] => format!("{k} kg × {}", reps.join(", ")),
            _ => self
                .sets
                .iter()
                .map(|s| match (s.skipped, s.reps, s.kg) {
                    (true, ..) => "–".to_string(),
                    (_, r, Some(k)) => format!("{k}×{}", r.map_or("?".into(), |r| r.to_string())),
                    (_, r, None) => r.map_or("?".into(), |r| r.to_string()),
                })
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

const SET_COLS: &str = "s.exercise_id, s.set_no, s.reps, s.kg, s.seconds, s.skipped, s.target_lo, s.target_hi";

fn set_row(r: &rusqlite::Row) -> rusqlite::Result<SetRow> {
    set_row_at(r, 0)
}

fn set_row_at(r: &rusqlite::Row, i: usize) -> rusqlite::Result<SetRow> {
    let (lo, hi): (Option<u32>, Option<u32>) = (r.get(i + 6)?, r.get(i + 7)?);
    Ok(SetRow {
        exercise: r.get(i)?,
        set: r.get(i + 1)?,
        reps: r.get(i + 2)?,
        kg: r.get(i + 3)?,
        seconds: r.get(i + 4)?,
        skipped: r.get(i + 5)?,
        target: lo.map(|lo| [lo, hi.unwrap_or(lo)]),
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Self> {
        // Migrations rebuild tables, so foreign keys stay off until they are done.
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = OFF;")?;
        schema::migrate(&db)?;
        db.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Store { db })
    }

    // ---- Exercise library ----

    /// Loads the built-in library. Rows already here are left alone, so edits to built-in
    /// exercises and equipment survive restarts.
    pub fn seed_library(&mut self, lib: &Library) -> Result<()> {
        let tx = self.db.transaction()?;
        for q in &lib.equipment {
            tx.execute("INSERT OR IGNORE INTO equipment (id, name) VALUES (?1, ?2)", params![q.id, q.name])?;
        }
        for (n, e) in lib.exercises.iter().enumerate() {
            tx.execute(
                "INSERT OR IGNORE INTO exercises (id, name, json, source, sort) VALUES (?1, ?2, ?3, 'builtin', ?4)",
                params![e.id, e.name, serde_json::to_string(e)?, n as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Equipment ----

    pub fn equipment(&self) -> Result<Vec<Equipment>> {
        let mut st = self.db.prepare("SELECT id, name FROM equipment ORDER BY name")?;
        Ok(st.query_map([], |r| Ok(Equipment { id: r.get(0)?, name: r.get(1)? }))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_equipment(&mut self, q: &Equipment) -> Result<()> {
        if q.id.trim().is_empty() || q.name.trim().is_empty() {
            return Err(Error::Invalid(vec!["Equipment needs a name".into()]));
        }
        self.db.execute("INSERT INTO equipment (id, name) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET name = ?2", params![q.id, q.name.trim()])?;
        Ok(())
    }

    /// Deletes equipment no exercise uses.
    pub fn delete_equipment(&mut self, id: &str) -> Result<()> {
        let used = self.library()?.iter().filter(|e| e.exercise.equipment.as_deref() == Some(id)).count();
        if used > 0 {
            return Err(Error::Invalid(vec![format!("used by {used} exercise(s)")]));
        }
        self.db.execute("DELETE FROM equipment WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn library(&self) -> Result<Vec<LibraryEntry>> {
        let mut st = self.db.prepare("SELECT json, source, hidden FROM exercises ORDER BY sort, name")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (json, source, hidden) = row?;
            out.push(LibraryEntry { exercise: serde_json::from_str(&json)?, source: Source::from_db(&source), hidden });
        }
        Ok(out)
    }

    pub fn exercise(&self, id: &str) -> Result<Option<Exercise>> {
        let json: Option<String> = self.db.query_row("SELECT json FROM exercises WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    /// Adds or updates an exercise. Built-in ones can be edited and keep their source.
    pub fn save_exercise(&mut self, e: &Exercise) -> Result<()> {
        let mut problems = Vec::new();
        if e.id.trim().is_empty() || e.name.trim().is_empty() {
            problems.push("An exercise needs a name".to_string());
        }
        if let Some(q) = &e.equipment
            && !self.equipment()?.iter().any(|x| &x.id == q)
        {
            problems.push(format!("Unknown equipment {q}"));
        }
        if !problems.is_empty() {
            return Err(Error::Invalid(problems));
        }
        let src: Option<String> = self.db.query_row("SELECT source FROM exercises WHERE id = ?1", [&e.id], |r| r.get(0)).optional()?;
        let source = src.map_or(Source::Custom, |s| Source::from_db(&s));
        upsert_exercise(&self.db, e, &source)?;
        Ok(())
    }

    /// Deletes an exercise no workout uses.
    pub fn delete_exercise(&mut self, id: &str) -> Result<()> {
        let used: Vec<String> = self.workouts()?.into_iter().filter(|w| w.steps().any(|st| st.exercise.as_deref() == Some(id))).map(|w| w.name).collect();
        if !used.is_empty() {
            return Err(Error::Invalid(vec![format!("used by {}", used.join(", "))]));
        }
        self.db.execute("DELETE FROM exercises WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<()> {
        self.db.execute("UPDATE exercises SET hidden = ?2 WHERE id = ?1", params![id, hidden])?;
        Ok(())
    }

    // ---- Workouts ----

    /// Adds or replaces a workout after checking it.
    pub fn save_workout(&mut self, w: &Workout) -> Result<()> {
        let known: Vec<String> = self.library()?.into_iter().map(|e| e.exercise.id).collect();
        let mut problems = dekiru_core::model::validate_workout(w, &self.routines()?, |id| known.iter().any(|k| k == id));
        if let Some(st) = &w.stage
            && !self.stages()?.iter().any(|x| x.id == *st)
        {
            problems.push(format!("{} is in missing stage {st}", w.name));
        }
        if !problems.is_empty() {
            return Err(Error::Invalid(problems));
        }
        upsert_workout(&self.db, w, None)
    }

    /// Deletes a workout no plan schedules.
    pub fn delete_workout(&mut self, id: &str) -> Result<()> {
        let used: i64 = self.db.query_row("SELECT count(*) FROM plan_sessions WHERE workout_id = ?1", [id], |r| r.get(0))?;
        if used > 0 {
            return Err(Error::Invalid(vec![format!("{id} is scheduled by a plan")]));
        }
        self.db.execute("DELETE FROM workouts WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn workouts(&self) -> Result<Vec<Workout>> {
        let mut st = self.db.prepare("SELECT json FROM workouts ORDER BY name")?;
        st.query_map([], |r| r.get::<_, String>(0))?.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }

    pub fn workout(&self, id: &str) -> Result<Workout> {
        let json: String = self
            .db
            .query_row("SELECT json FROM workouts WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("workout {id}")))?;
        Ok(serde_json::from_str(&json)?)
    }

    // ---- Stages ----

    /// Stages in cycle order.
    pub fn stages(&self) -> Result<Vec<Stage>> {
        let mut st = self.db.prepare("SELECT id, name, description FROM stages ORDER BY position, name")?;
        st.query_map([], |r| Ok(Stage { id: r.get(0)?, name: r.get(1)?, description: r.get(2)? }))?.map(|x| Ok(x?)).collect()
    }

    /// Adds or renames a stage; a new one goes last.
    pub fn save_stage(&mut self, s: &Stage) -> Result<()> {
        if s.id.trim().is_empty() || s.name.trim().is_empty() {
            return Err(Error::Invalid(vec!["A stage needs a name".into()]));
        }
        upsert_stage(&self.db, s)
    }

    /// Deletes a stage no workout is in.
    pub fn delete_stage(&mut self, id: &str) -> Result<()> {
        let used = self.workouts()?.into_iter().filter(|w| w.stage.as_deref() == Some(id)).count();
        if used > 0 {
            return Err(Error::Invalid(vec![format!("{used} workout(s) are in this stage")]));
        }
        self.db.execute("DELETE FROM stages WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- Preferences ----

    pub fn pref(&self, key: &str) -> Option<String> {
        self.db.query_row("SELECT value FROM prefs WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    pub fn set_pref(&mut self, key: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT INTO prefs (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", [key, value])?;
        Ok(())
    }

    // ---- Routines ----

    pub fn routines(&self) -> Result<Vec<Routine>> {
        let mut st = self.db.prepare("SELECT json FROM routines ORDER BY name")?;
        st.query_map([], |r| r.get::<_, String>(0))?.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }

    /// Adds or replaces a routine; every workout using it changes with it.
    pub fn save_routine(&mut self, r: &Routine) -> Result<()> {
        let known: Vec<String> = self.library()?.into_iter().map(|e| e.exercise.id).collect();
        let mut problems = Vec::new();
        if r.id.trim().is_empty() || r.name.trim().is_empty() {
            problems.push("A routine needs a name".to_string());
        }
        if r.items.is_empty() {
            problems.push(format!("{} has no steps", r.name));
        }
        if r.items.iter().any(|i| matches!(i, dekiru_core::model::Item::Routine { .. })) {
            problems.push(format!("{} can't include another routine", r.name));
        }
        problems.extend(dekiru_core::model::validate_items(&r.name, &r.items, &|id: &str| known.iter().any(|k| k == id)));
        if !problems.is_empty() {
            return Err(Error::Invalid(problems));
        }
        upsert_routine(&self.db, r, None)
    }

    /// Deletes a routine no workout uses.
    pub fn delete_routine(&mut self, id: &str) -> Result<()> {
        let used: Vec<String> = self.workouts()?.into_iter().filter(|w| w.routines().any(|r| r == id)).map(|w| w.name).collect();
        if !used.is_empty() {
            return Err(Error::Invalid(vec![format!("used by {} workout(s)", used.len())]));
        }
        self.db.execute("DELETE FROM routines WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- Plans ----

    /// Validates and stores a plan with its workouts. Re-importing the same plan id replaces
    /// it. Exercises it brings join the library, marked with the plan.
    pub fn import_plan(&mut self, plan: &Plan) -> Result<()> {
        let known: Vec<String> = self.library()?.into_iter().map(|e| e.exercise.id).collect();
        let problems = plan.validate(|id| known.iter().any(|k| k == id));
        if !problems.is_empty() {
            return Err(Error::Invalid(problems));
        }
        let tx = self.db.transaction()?;
        write_plan(&tx, plan, &known)?;
        tx.commit()?;
        Ok(())
    }

    /// Saves a plan after `Plan::repeat_week` or `Plan::remove_week`: recorded sessions after
    /// `after` move by `by`. When sessions were removed (`by` below 0), runs on them leave the
    /// plan's progress but stay in history, under the name they were saved with.
    pub fn save_plan_shifted(&mut self, plan: &Plan, after: u32, by: i64) -> Result<()> {
        let gone = if by < 0 { i64::from(after) - by } else { i64::from(after) };
        self.save_plan_remapped(plan, |n| {
            let n64 = i64::from(n);
            if n <= after {
                Some(n)
            } else if n64 <= gone {
                None
            } else {
                u32::try_from(n64 + by).ok()
            }
        })
    }

    /// Saves a plan whose sessions were renumbered, and moves what is recorded against them, in
    /// one transaction: `map` gives each old session number its new one, or None for a session
    /// that is gone (its runs stay in history but leave the plan; a skip of it is dropped).
    pub fn save_plan_remapped(&mut self, plan: &Plan, map: impl Fn(u32) -> Option<u32>) -> Result<()> {
        let known: Vec<String> = self.library()?.into_iter().map(|e| e.exercise.id).collect();
        let problems = plan.validate(|id| known.iter().any(|k| k == id));
        if !problems.is_empty() {
            return Err(Error::Invalid(problems));
        }
        let tx = self.db.transaction()?;
        // New numbers go in negative first, so a session moving onto another's number never meets it.
        for (table, col, drop) in [("runs", "plan_session", "UPDATE runs SET plan_session = NULL"), ("plan_skips", "ordinal", "DELETE FROM plan_skips")] {
            let olds: Vec<u32> = {
                let mut st = tx.prepare(&format!("SELECT DISTINCT {col} FROM {table} WHERE plan_id = ?1 AND {col} > 0"))?;
                st.query_map([&plan.id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            };
            for old in olds {
                match map(old) {
                    Some(new) if new == old => {}
                    Some(new) => {
                        tx.execute(&format!("UPDATE {table} SET {col} = ?3 WHERE plan_id = ?1 AND {col} = ?2"), params![plan.id, old, -i64::from(new)])?;
                    }
                    None => {
                        tx.execute(&format!("{drop} WHERE plan_id = ?1 AND {col} = ?2"), params![plan.id, old])?;
                    }
                }
            }
            tx.execute(&format!("UPDATE {table} SET {col} = -{col} WHERE plan_id = ?1 AND {col} < 0"), [&plan.id])?;
        }
        write_plan(&tx, plan, &known)?;
        tx.commit()?;
        Ok(())
    }

    /// Passes over a planned session: the plan moves on, and it does not count as done.
    pub fn skip_session(&mut self, plan: &str, ordinal: u32, at: i64) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO plan_skips (plan_id, ordinal, at) VALUES (?1, ?2, ?3)", params![plan, ordinal, at])?;
        Ok(())
    }

    pub fn unskip_session(&mut self, plan: &str, ordinal: u32) -> Result<()> {
        self.db.execute("DELETE FROM plan_skips WHERE plan_id = ?1 AND ordinal = ?2", params![plan, ordinal])?;
        Ok(())
    }

    /// The day (since 1970-01-01, a Monday) the plan's week 1 starts, once set.
    pub fn plan_start(&self, plan: &str) -> Result<Option<i64>> {
        Ok(self.db.query_row("SELECT day FROM plan_starts WHERE plan_id = ?1", [plan], |r| r.get(0)).optional()?)
    }

    pub fn set_plan_start(&mut self, plan: &str, day: i64) -> Result<()> {
        self.db.execute("INSERT INTO plan_starts (plan_id, day) VALUES (?1, ?2) ON CONFLICT(plan_id) DO UPDATE SET day = ?2", params![plan, day])?;
        Ok(())
    }

    /// Plan sessions (ordinals) passed over.
    pub fn skipped_sessions(&self, plan: &str) -> Result<Vec<u32>> {
        let mut st = self.db.prepare("SELECT ordinal FROM plan_skips WHERE plan_id = ?1 ORDER BY ordinal")?;
        Ok(st.query_map([plan], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn plans(&self) -> Result<Vec<PlanInfo>> {
        let mut st = self.db.prepare(
            "SELECT p.id, p.name, p.description, p.active, (SELECT count(*) FROM plan_sessions s WHERE s.plan_id = p.id)
             FROM plans p ORDER BY p.active DESC, p.name",
        )?;
        let rows = st.query_map([], |r| Ok(PlanInfo { id: r.get(0)?, name: r.get(1)?, description: r.get(2)?, active: r.get(3)?, sessions: r.get(4)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Deletes a plan. Its workouts and past runs stay.
    pub fn delete_plan(&mut self, id: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM plan_sessions WHERE plan_id = ?1", [id])?;
        tx.execute("DELETE FROM plan_resets WHERE plan_id = ?1", [id])?;
        tx.execute("DELETE FROM plan_skips WHERE plan_id = ?1", [id])?;
        tx.execute("DELETE FROM plan_starts WHERE plan_id = ?1", [id])?;
        let was_active: bool = tx.query_row("SELECT coalesce(max(active), 0) FROM plans WHERE id = ?1", [id], |r| r.get(0))?;
        tx.execute("DELETE FROM plans WHERE id = ?1", [id])?;
        if was_active {
            tx.execute("UPDATE plans SET active = 1 WHERE id = (SELECT id FROM plans ORDER BY name LIMIT 1)", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_active_plan(&mut self, id: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("UPDATE plans SET active = (id = ?1)", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn active_plan(&self) -> Result<Option<Plan>> {
        let id: Option<String> = self.db.query_row("SELECT id FROM plans WHERE active LIMIT 1", [], |r| r.get(0)).optional()?;
        id.map(|id| self.plan(&id)).transpose()
    }

    /// Rebuilds a plan, with every workout it uses, ready to export.
    pub fn plan(&self, id: &str) -> Result<Plan> {
        let (name, description, json): (String, String, String) = self
            .db
            .query_row("SELECT name, description, json FROM plans WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("plan {id}")))?;
        let body: PlanBody = serde_json::from_str(&json)?;
        let mut ids: Vec<&String> = Vec::new();
        for wk in &body.weeks {
            for d in &wk.days {
                if !ids.contains(&&d.workout) {
                    ids.push(&d.workout);
                }
            }
        }
        let workouts = ids.iter().map(|w| self.workout(w)).collect::<Result<Vec<_>>>()?;
        let all = self.routines()?;
        let mut routines: Vec<Routine> = Vec::new();
        for id in workouts.iter().flat_map(|w| w.routines()) {
            if !routines.iter().any(|r| r.id == id)
                && let Some(r) = all.iter().find(|r| r.id == id)
            {
                routines.push(r.clone());
            }
        }
        let stages: Vec<Stage> = self.stages()?.into_iter().filter(|st| workouts.iter().any(|w| w.stage.as_deref() == Some(&st.id))).collect();
        let exercises = {
            let mut st = self.db.prepare("SELECT json FROM exercises WHERE source = ?1")?;
            st.query_map([format!("plan:{id}")], |r| r.get::<_, String>(0))?.map(|j| Ok(serde_json::from_str::<Exercise>(&j?)?)).collect::<Result<Vec<_>>>()?
        };
        Ok(Plan {
            format: dekiru_core::model::PLAN_FORMAT.into(),
            id: id.into(),
            name,
            description,
            notes: body.notes,
            equipment: Vec::new(),
            exercises,
            routines,
            stages,
            workouts,
            training_days: body.training_days,
            alternate_days: body.alternate_days,
            weeks: body.weeks,
        })
    }

    // ---- Bells ----

    pub fn bells(&self) -> Result<Vec<u32>> {
        let mut st = self.db.prepare("SELECT kg FROM bells ORDER BY kg")?;
        Ok(st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_bell(&mut self, kg: u32) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO bells (kg) VALUES (?1)", [kg])?;
        Ok(())
    }

    pub fn remove_bell(&mut self, kg: u32) -> Result<()> {
        self.db.execute("DELETE FROM bells WHERE kg = ?1", [kg])?;
        Ok(())
    }

    // ---- Runs ----

    pub fn start_run(&mut self, r: &NewRun) -> Result<String> {
        let id = uuid::Uuid::now_v7().to_string();
        self.db.execute(
            "INSERT INTO runs (id, plan_id, plan_session, workout_id, name, adhoc, started) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, r.plan_id, r.plan_session, r.workout_id, r.name, r.plan_session.is_none(), r.started],
        )?;
        Ok(id)
    }

    /// Appends one event; returns its sequence number.
    pub fn append_event(&mut self, run: &str, e: &Event) -> Result<i64> {
        let seq: i64 = self.db.query_row("SELECT coalesce(max(seq), 0) + 1 FROM events WHERE run_id = ?1", [run], |r| r.get(0))?;
        self.db.execute("INSERT INTO events (run_id, seq, at, json) VALUES (?1, ?2, ?3, ?4)", params![run, seq, e.at, serde_json::to_string(e)?])?;
        Ok(seq)
    }

    pub fn events(&self, run: &str) -> Result<Vec<Event>> {
        let mut st = self.db.prepare("SELECT json FROM events WHERE run_id = ?1 ORDER BY seq")?;
        st.query_map([run], |r| r.get::<_, String>(0))?.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }

    /// Stores the end of a run: summary fields and the derived sets, replacing any earlier ones.
    pub fn finish_run(&mut self, run: &str, ended: i64, effort: Option<u8>, feel: Option<&str>, notes: Option<&str>, sets: &[SetRow]) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("UPDATE runs SET ended = ?2, effort = ?3, feel = ?4, notes = ?5 WHERE id = ?1", params![run, ended, effort, feel, notes])?;
        write_sets(&tx, run, sets)?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes a run that was abandoned before any set was logged.
    pub fn discard_run(&mut self, run: &str) -> Result<()> {
        self.db.execute("DELETE FROM runs WHERE id = ?1", [run])?;
        Ok(())
    }

    /// A run that was started and never finished (for crash recovery).
    pub fn open_run(&self) -> Result<Option<RunSummary>> {
        Ok(self.runs(Some("r.ended IS NULL"))?.into_iter().next())
    }

    pub fn history(&self) -> Result<Vec<RunSummary>> {
        self.runs(Some("r.ended IS NOT NULL"))
    }

    fn runs(&self, filter: Option<&str>) -> Result<Vec<RunSummary>> {
        let sql = format!(
            "SELECT r.id, r.name, r.plan_id, r.plan_session, r.workout_id, r.adhoc, r.started, r.ended, r.effort,
                    (SELECT count(*) FROM sets s WHERE s.run_id = r.id AND NOT s.skipped),
                    (SELECT coalesce(sum(s.reps), 0) FROM sets s WHERE s.run_id = r.id)
             FROM runs r {} ORDER BY r.started DESC",
            filter.map(|f| format!("WHERE {f}")).unwrap_or_default()
        );
        let mut st = self.db.prepare(&sql)?;
        let rows = st.query_map([], |r| {
            Ok(RunSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                plan_id: r.get(2)?,
                plan_session: r.get(3)?,
                workout_id: r.get(4)?,
                adhoc: r.get(5)?,
                started: r.get(6)?,
                ended: r.get(7)?,
                effort: r.get(8)?,
                sets: r.get(9)?,
                reps: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Plan sessions (ordinals) with a finished, planned run since the plan was last started over.
    pub fn done_sessions(&self, plan: &str) -> Result<Vec<u32>> {
        let mut st = self.db.prepare(
            "SELECT DISTINCT plan_session FROM runs WHERE plan_id = ?1 AND plan_session IS NOT NULL AND NOT adhoc AND ended IS NOT NULL
             AND started >= coalesce((SELECT at FROM plan_resets WHERE plan_id = ?1), 0)",
        )?;
        Ok(st.query_map([plan], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// Starts a plan over from its first session: its progress counts only runs from `at` on.
    /// Nothing is deleted; the runs before stay in history.
    pub fn reset_plan(&mut self, plan: &str, at: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO plan_resets (plan_id, at) VALUES (?1, ?2) ON CONFLICT(plan_id) DO UPDATE SET at = ?2", params![plan, at])?;
        // Skips are plans for this time through, not history: a fresh start has none.
        tx.execute("DELETE FROM plan_skips WHERE plan_id = ?1", [plan])?;
        tx.commit()?;
        Ok(())
    }

    /// When the plan was last started over, if ever (unix ms).
    pub fn plan_reset_at(&self, plan: &str) -> Result<Option<i64>> {
        Ok(self.db.query_row("SELECT at FROM plan_resets WHERE plan_id = ?1", [plan], |r| r.get(0)).optional()?)
    }

    pub fn sets(&self, run: &str) -> Result<Vec<SetRow>> {
        let mut st = self.db.prepare(&format!("SELECT {SET_COLS} FROM sets s WHERE s.run_id = ?1 ORDER BY s.rowid"))?;
        let rows = st.query_map([run], set_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every finished run's sets, by run id, in one query (for the History screen).
    pub fn all_sets(&self) -> Result<HashMap<String, Vec<SetRow>>> {
        let mut st =
            self.db.prepare(&format!("SELECT s.run_id, {SET_COLS} FROM sets s JOIN runs r ON r.id = s.run_id WHERE r.ended IS NOT NULL ORDER BY s.rowid"))?;
        let mut out: HashMap<String, Vec<SetRow>> = HashMap::new();
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, set_row_at(r, 1)?)))?;
        for row in rows {
            let (run, set) = row?;
            out.entry(run).or_default().push(set);
        }
        Ok(out)
    }

    /// An exercise's sets in each finished run that has it, newest run first.
    pub fn exercise_history(&self, exercise: &str) -> Result<Vec<ExerciseRun>> {
        let mut st = self.db.prepare(&format!(
            "SELECT r.id, r.name, r.started, {SET_COLS} FROM sets s JOIN runs r ON r.id = s.run_id
             WHERE s.exercise_id = ?1 AND r.ended IS NOT NULL ORDER BY r.started DESC, s.rowid"
        ))?;
        let mut out: Vec<ExerciseRun> = Vec::new();
        let rows = st.query_map([exercise], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, set_row_at(r, 3)?)))?;
        for row in rows {
            let (run, name, started, set) = row?;
            match out.last_mut() {
                Some(last) if last.run == run => last.sets.push(set),
                _ => out.push(ExerciseRun { run, name, started, sets: vec![set] }),
            }
        }
        Ok(out)
    }

    pub(crate) fn conn(&mut self) -> &mut Connection {
        &mut self.db
    }
}

fn upsert_exercise(db: &Connection, e: &Exercise, source: &Source) -> Result<()> {
    let sort = match source {
        Source::Builtin => 0,
        Source::Plan(_) => 500,
        Source::Custom => 1000,
    };
    db.execute(
        "INSERT INTO exercises (id, name, json, source, sort) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET name = ?2, json = ?3, source = ?4",
        params![e.id, e.name, serde_json::to_string(e)?, source.as_db(), sort],
    )?;
    Ok(())
}

/// Adds a stage at the end, or renames it in place.
pub(crate) fn upsert_stage(db: &Connection, s: &Stage) -> Result<()> {
    db.execute(
        "INSERT INTO stages (id, name, description, position) VALUES (?1, ?2, ?3, (SELECT coalesce(max(position), 0) + 1 FROM stages))
         ON CONFLICT(id) DO UPDATE SET name = ?2, description = ?3",
        params![s.id, s.name, s.description],
    )?;
    Ok(())
}

pub(crate) fn upsert_routine(db: &Connection, r: &Routine, plan: Option<&str>) -> Result<()> {
    db.execute(
        "INSERT INTO routines (id, name, json, plan_id) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = ?2, json = ?3, plan_id = coalesce(routines.plan_id, ?4)",
        params![r.id, r.name, serde_json::to_string(r)?, plan],
    )?;
    Ok(())
}

fn upsert_workout(db: &Connection, w: &Workout, plan: Option<&str>) -> Result<()> {
    db.execute(
        "INSERT INTO workouts (id, name, json, plan_id) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = ?2, json = ?3, plan_id = coalesce(?4, plan_id)",
        params![w.id, w.name, serde_json::to_string(w)?, plan],
    )?;
    Ok(())
}

fn write_sets(db: &Connection, run: &str, sets: &[SetRow]) -> Result<()> {
    db.execute("DELETE FROM sets WHERE run_id = ?1", [run])?;
    for s in sets {
        db.execute(
            "INSERT INTO sets (run_id, exercise_id, set_no, reps, kg, seconds, skipped, target_lo, target_hi) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![run, s.exercise, s.set, s.reps, s.kg, s.seconds, s.skipped, s.target.map(|t| t[0]), s.target.map(|t| t[1])],
        )?;
    }
    Ok(())
}

/// Writes a plan (its equipment, exercises, routines, stages, workouts and schedule) inside a
/// transaction; `known` are the exercise ids already in the library.
fn write_plan(tx: &rusqlite::Transaction<'_>, plan: &Plan, known: &[String]) -> Result<()> {
    for q in &plan.equipment {
        tx.execute("INSERT OR IGNORE INTO equipment (id, name) VALUES (?1, ?2)", params![q.id, q.name])?;
    }
    for e in &plan.exercises {
        if !known.contains(&e.id) {
            upsert_exercise(tx, e, &Source::Plan(plan.id.clone()))?;
        }
    }
    for r in &plan.routines {
        upsert_routine(tx, r, Some(&plan.id))?;
    }
    for st in &plan.stages {
        upsert_stage(tx, st)?;
    }
    for w in &plan.workouts {
        upsert_workout(tx, w, Some(&plan.id))?;
    }
    let body = PlanBody {
        notes: plan.notes.clone(),
        training_days: plan.training_days.clone(),
        alternate_days: plan.alternate_days.clone(),
        weeks: plan.weeks.clone(),
    };
    let first = tx.query_row("SELECT count(*) = 0 FROM plans", [], |r| r.get::<_, bool>(0))?;
    tx.execute(
        "INSERT INTO plans (id, name, description, json, active) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET name = ?2, description = ?3, json = ?4",
        params![plan.id, plan.name, plan.description, serde_json::to_string(&body)?, first],
    )?;
    tx.execute("DELETE FROM plan_sessions WHERE plan_id = ?1", [&plan.id])?;
    for s in plan.sessions() {
        tx.execute(
            "INSERT INTO plan_sessions (plan_id, ordinal, week, day, workout_id) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![plan.id, s.ordinal, s.week, s.day, s.workout.id],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
