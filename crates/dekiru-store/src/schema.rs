use rusqlite::Connection;

pub(crate) const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE exercises (
    id      TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    json    TEXT NOT NULL,
    source  TEXT NOT NULL,          -- builtin | custom | plan:<id>
    sort    INTEGER NOT NULL DEFAULT 0,
    hidden  INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE plans (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    blocks      TEXT NOT NULL,
    rules       TEXT NOT NULL,
    active      INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE workouts (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    slot        TEXT NOT NULL,
    variant     TEXT NOT NULL,
    source_plan TEXT
);
CREATE TABLE workout_levels (
    id         TEXT NOT NULL,
    workout_id TEXT NOT NULL REFERENCES workouts(id) ON DELETE CASCADE,
    ordinal    INTEGER NOT NULL,
    json       TEXT NOT NULL,
    items      TEXT NOT NULL,
    PRIMARY KEY (workout_id, id)
);
CREATE TABLE plan_weeks (
    plan_id  TEXT NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    week     INTEGER NOT NULL,
    rotation TEXT NOT NULL,
    focus    TEXT NOT NULL,
    PRIMARY KEY (plan_id, week)
);
CREATE TABLE plan_slots (
    plan_id    TEXT NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    ordinal    INTEGER NOT NULL,
    week       INTEGER NOT NULL,
    day        TEXT NOT NULL,
    workout_id TEXT NOT NULL,
    level_id   TEXT NOT NULL,
    PRIMARY KEY (plan_id, ordinal)
);
CREATE TABLE bells (
    kg INTEGER PRIMARY KEY
);
CREATE TABLE runs (
    id         TEXT PRIMARY KEY,         -- UUIDv7
    plan_id    TEXT,
    slot       INTEGER,                  -- plan_slots.ordinal; NULL for ad hoc
    workout_id TEXT NOT NULL,
    level_id   TEXT NOT NULL,
    name       TEXT NOT NULL,
    adhoc      INTEGER NOT NULL,
    started    INTEGER NOT NULL,         -- ms since epoch
    ended      INTEGER,
    effort     INTEGER,
    feel       TEXT,
    notes      TEXT
);
CREATE TABLE events (
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    seq    INTEGER NOT NULL,
    at     INTEGER NOT NULL,
    json   TEXT NOT NULL,
    PRIMARY KEY (run_id, seq)
);
CREATE TABLE sets (
    run_id      TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    exercise_id TEXT NOT NULL,
    set_no      INTEGER NOT NULL,
    reps        INTEGER,
    kg          INTEGER,
    seconds     INTEGER NOT NULL,
    skipped     INTEGER NOT NULL
);
CREATE INDEX sets_by_exercise ON sets (exercise_id);
CREATE VIEW set_stats AS
    SELECT r.started, r.workout_id, r.level_id, r.adhoc, s.*
    FROM sets s JOIN runs r ON r.id = s.run_id;
"#,
    r#"
-- Levels are gone: every prescription is its own workout. Plans schedule rotations.
DROP VIEW set_stats;
DROP TABLE plan_slots;
DROP TABLE plan_weeks;
DROP TABLE workout_levels;
DROP TABLE workouts;
DROP TABLE plans;
CREATE TABLE workouts (
    id      TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    json    TEXT NOT NULL,            -- dekiru_core::model::Workout
    plan_id TEXT                      -- the plan it came with, if any
);
CREATE TABLE plans (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    json        TEXT NOT NULL,        -- notes, warm-up, cool-down, rotations, schedule
    active      INTEGER NOT NULL DEFAULT 0
);
-- The schedule flattened, one row per planned workout, for queries and stats.
CREATE TABLE plan_sessions (
    plan_id    TEXT NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    ordinal    INTEGER NOT NULL,
    week       INTEGER NOT NULL,
    day        TEXT NOT NULL,
    rotation   TEXT NOT NULL,
    workout_id TEXT NOT NULL,
    PRIMARY KEY (plan_id, ordinal)
);
CREATE TABLE runs_new (
    id           TEXT PRIMARY KEY,
    plan_id      TEXT,
    plan_session INTEGER,             -- plan_sessions.ordinal; NULL for ad hoc
    workout_id   TEXT NOT NULL,
    name         TEXT NOT NULL,
    adhoc        INTEGER NOT NULL,
    started      INTEGER NOT NULL,
    ended        INTEGER,
    effort       INTEGER,
    feel         TEXT,
    notes        TEXT
);
INSERT INTO runs_new SELECT id, plan_id, slot, level_id, name, adhoc, started, ended, effort, feel, notes FROM runs;
DROP TABLE runs;
ALTER TABLE runs_new RENAME TO runs;
CREATE VIEW set_stats AS
    SELECT r.started, r.workout_id, r.adhoc, s.*
    FROM sets s JOIN runs r ON r.id = s.run_id;
"#,
    r#"
-- Workouts now hold sections and exercises carry equipment: reload the bundled plan and
-- library on next start. Runs, events and sets stay.
CREATE TABLE equipment (
    id   TEXT PRIMARY KEY,
    name TEXT NOT NULL
);
DELETE FROM plan_sessions;
DELETE FROM plans;
DELETE FROM workouts;
DELETE FROM exercises WHERE source = 'builtin';
"#,
    r#"
-- Plans are weeks of days now (no rotations), and sections can share a routine. Reload the
-- bundled plan on next start; session ordinals are unchanged, so runs still line up.
CREATE TABLE routines (
    id      TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    json    TEXT NOT NULL,            -- dekiru_core::model::Routine
    plan_id TEXT                      -- the plan it came with, if any
);
DROP TABLE plan_sessions;
CREATE TABLE plan_sessions (
    plan_id    TEXT NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    ordinal    INTEGER NOT NULL,
    week       INTEGER NOT NULL,
    day        TEXT NOT NULL,
    workout_id TEXT NOT NULL,
    PRIMARY KEY (plan_id, ordinal)
);
DELETE FROM plans;
DELETE FROM workouts WHERE plan_id IS NOT NULL;
"#,
    r#"
-- Workouts are steps and sets now, not sections. Reload the bundled plan and its routines on
-- next start; session ordinals are unchanged, so runs still line up.
DELETE FROM plan_sessions;
DELETE FROM plans;
DELETE FROM workouts WHERE plan_id IS NOT NULL;
DELETE FROM routines WHERE plan_id IS NOT NULL;
"#,
    r#"
-- Steps always sit in a set now; the bundled routines are one set done once. Reload the
-- bundled plan and its routines; session ordinals are unchanged, so runs still line up.
DELETE FROM plan_sessions;
DELETE FROM plans;
DELETE FROM workouts WHERE plan_id IS NOT NULL;
DELETE FROM routines WHERE plan_id IS NOT NULL;
"#,
    r#"
-- Small app preferences, such as whether the sidebar is collapsed.
CREATE TABLE prefs (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#,
    r#"
-- Workouts have a stage (Foundation, Build, ...) and a difficulty; the bundled plan's
-- workouts are renamed for what they train. Reload it; session ordinals are unchanged.
CREATE TABLE stages (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    position    INTEGER NOT NULL DEFAULT 0
);
DELETE FROM plan_sessions;
DELETE FROM plans;
DELETE FROM workouts WHERE plan_id IS NOT NULL;
DELETE FROM routines WHERE plan_id IS NOT NULL;
"#,
    r#"
-- Each set keeps the rep range it aimed for, so history can show target against actual.
ALTER TABLE sets ADD COLUMN target_lo INTEGER;
ALTER TABLE sets ADD COLUMN target_hi INTEGER;
"#,
    r#"
-- Starting a plan over: its progress counts only runs from this time on. The runs before it
-- stay, so history is untouched. Not tied to plans by a foreign key, so a plan reloaded or
-- edited (its row replaced) keeps its start.
CREATE TABLE plan_resets (
    plan_id TEXT PRIMARY KEY,
    at      INTEGER NOT NULL          -- unix ms
);
"#,
    r#"
-- Planned sessions passed over: the plan moves on without them, and they are not done.
-- (IF NOT EXISTS: a development build briefly made it in the migration before.)
CREATE TABLE IF NOT EXISTS plan_skips (
    plan_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    at      INTEGER NOT NULL,         -- unix ms
    PRIMARY KEY (plan_id, ordinal)
);
-- The Monday a plan's week 1 starts: each session's date is that, plus its week and weekday.
CREATE TABLE plan_starts (
    plan_id TEXT PRIMARY KEY,
    day     INTEGER NOT NULL          -- days since 1970-01-01
);
"#,
];

pub fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (n, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        db.execute_batch(sql)?;
        db.execute_batch(&format!("PRAGMA user_version = {}", n + 1))?;
    }
    Ok(())
}
