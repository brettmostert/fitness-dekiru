//! `kbhistory/2` and `kbbackup/4`: workout history and full backups as JSON.

use crate::{Result, Store, write_sets};
use dekiru_core::model::{Equipment, Exercise, Plan, Routine, Workout};
use dekiru_core::player::{Event, SetRow};
use rusqlite::params;
use serde::{Deserialize, Serialize};

pub const HISTORY_FORMAT: &str = "kbhistory/2";
pub const BACKUP_FORMAT: &str = "kbbackup/4";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: String,
    pub plan: Option<String>,
    /// Ordinal of the plan session this run did; None for ad hoc.
    pub plan_session: Option<u32>,
    pub workout: String,
    pub name: String,
    pub adhoc: bool,
    /// Milliseconds since the Unix epoch, as are all times in these files.
    pub started: i64,
    pub ended: Option<i64>,
    pub effort: Option<u8>,
    pub feel: Option<String>,
    pub notes: Option<String>,
    /// The record: every tap, in order.
    pub events: Vec<Event>,
    /// Derived from the events; included so other tools can read stats without replaying.
    pub sets: Vec<SetRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub format: String,
    pub exported: i64,
    pub bells: Vec<u32>,
    pub runs: Vec<RunRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub format: String,
    pub exported: i64,
    #[serde(default)]
    pub equipment: Vec<Equipment>,
    /// Every exercise, built-in ones included, as edited.
    pub exercises: Vec<Exercise>,
    /// Every routine, as edited.
    #[serde(default)]
    pub routines: Vec<Routine>,
    /// Every stage, in order.
    #[serde(default)]
    pub stages: Vec<dekiru_core::model::Stage>,
    /// Workouts made in the app that no plan brought.
    #[serde(default)]
    pub workouts: Vec<Workout>,
    pub plans: Vec<Plan>,
    pub active_plan: Option<String>,
    pub history: History,
    /// Where each plan stands beyond its finished runs: its dates, skips, and last start over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_progress: Vec<PlanProgress>,
}

/// A plan's own progress state, kept apart from its runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanProgress {
    pub plan: String,
    /// The Monday week 1 starts, as days since 1970-01-01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    /// When it was last started over (unix ms): only runs from then count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<i64>,
    /// Sessions skipped, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<u32>,
}

impl Store {
    fn own_workouts(&mut self) -> Result<Vec<Workout>> {
        let mut st = self.conn().prepare("SELECT json FROM workouts WHERE plan_id IS NULL ORDER BY name")?;
        st.query_map([], |r| r.get::<_, String>(0))?.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }

    pub fn export_history(&mut self, now: i64) -> Result<History> {
        let bells = self.bells()?;
        let ids: Vec<String> = {
            let mut st = self.conn().prepare("SELECT id FROM runs WHERE ended IS NOT NULL ORDER BY started")?;
            st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let mut runs = Vec::with_capacity(ids.len());
        for id in ids {
            let mut rec = self.conn().query_row(
                "SELECT plan_id, plan_session, workout_id, name, adhoc, started, ended, effort, feel, notes FROM runs WHERE id = ?1",
                [&id],
                |r| {
                    Ok(RunRecord {
                        id: id.clone(),
                        plan: r.get(0)?,
                        plan_session: r.get(1)?,
                        workout: r.get(2)?,
                        name: r.get(3)?,
                        adhoc: r.get(4)?,
                        started: r.get(5)?,
                        ended: r.get(6)?,
                        effort: r.get(7)?,
                        feel: r.get(8)?,
                        notes: r.get(9)?,
                        events: Vec::new(),
                        sets: Vec::new(),
                    })
                },
            )?;
            rec.events = self.events(&id)?;
            rec.sets = self.sets(&id)?;
            runs.push(rec);
        }
        Ok(History { format: HISTORY_FORMAT.into(), exported: now, bells, runs })
    }

    /// Merges history by run id: runs already here are skipped, so importing twice is safe.
    /// Returns how many runs were added.
    pub fn import_history(&mut self, h: &History) -> Result<usize> {
        if h.format != HISTORY_FORMAT {
            return Err(crate::Error::Invalid(vec![format!("Unsupported format \"{}\"", h.format)]));
        }
        let tx = self.conn().transaction()?;
        for kg in &h.bells {
            tx.execute("INSERT OR IGNORE INTO bells (kg) VALUES (?1)", [kg])?;
        }
        let mut added = 0;
        for r in &h.runs {
            let n = tx.execute(
                "INSERT OR IGNORE INTO runs (id, plan_id, plan_session, workout_id, name, adhoc, started, ended, effort, feel, notes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![r.id, r.plan, r.plan_session, r.workout, r.name, r.adhoc, r.started, r.ended, r.effort, r.feel, r.notes],
            )?;
            if n == 0 {
                continue;
            }
            added += 1;
            for (i, e) in r.events.iter().enumerate() {
                tx.execute("INSERT INTO events (run_id, seq, at, json) VALUES (?1, ?2, ?3, ?4)", params![r.id, i as i64 + 1, e.at, serde_json::to_string(e)?])?;
            }
            write_sets(&tx, &r.id, &r.sets)?;
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn export_backup(&mut self, now: i64) -> Result<Backup> {
        let equipment = self.equipment()?;
        let exercises = self.library()?.into_iter().map(|e| e.exercise).collect();
        let workouts = self.own_workouts()?;
        let infos = self.plans()?;
        let active_plan = infos.iter().find(|p| p.active).map(|p| p.id.clone());
        let plans = infos.iter().map(|p| self.plan(&p.id)).collect::<Result<Vec<_>>>()?;
        let history = self.export_history(now)?;
        let routines = self.routines()?;
        let stages = self.stages()?;
        let mut plan_progress = Vec::new();
        for p in &infos {
            let pp = PlanProgress {
                plan: p.id.clone(),
                start: self.plan_start(&p.id)?,
                reset_at: self.plan_reset_at(&p.id)?,
                skipped: self.skipped_sessions(&p.id)?,
            };
            if pp.start.is_some() || pp.reset_at.is_some() || !pp.skipped.is_empty() {
                plan_progress.push(pp);
            }
        }
        Ok(Backup { format: BACKUP_FORMAT.into(), exported: now, equipment, exercises, routines, stages, workouts, plans, active_plan, history, plan_progress })
    }

    pub fn import_backup(&mut self, b: &Backup) -> Result<usize> {
        if b.format != BACKUP_FORMAT {
            return Err(crate::Error::Invalid(vec![format!("Unsupported format \"{}\"", b.format)]));
        }
        for q in &b.equipment {
            self.save_equipment(q)?;
        }
        for e in &b.exercises {
            self.save_exercise(e)?;
        }
        for r in &b.routines {
            self.save_routine(r)?;
        }
        for st in &b.stages {
            self.save_stage(st)?;
        }
        for w in &b.workouts {
            self.save_workout(w)?;
        }
        for p in &b.plans {
            self.import_plan(p)?;
        }
        if let Some(id) = &b.active_plan {
            self.set_active_plan(id)?;
        }
        let n = self.import_history(&b.history)?;
        for pp in &b.plan_progress {
            if let Some(day) = pp.start {
                self.set_plan_start(&pp.plan, day)?;
            }
            if let Some(at) = pp.reset_at {
                self.reset_plan(&pp.plan, at)?;
            }
            for &k in &pp.skipped {
                self.skip_session(&pp.plan, k, b.exported)?;
            }
        }
        Ok(n)
    }
}
