use super::*;
use dekiru_core::model::{Exercise, Library, Plan};
use dekiru_core::player::{Event, EventKind, SetRow};

const PLAN: &str = include_str!("../../../assets/plans/kb-12wk-8-24.kbplan.json");
const LIBRARY: &str = include_str!("../../../assets/library/exercises.json");

fn store() -> Store {
    let mut s = Store::in_memory().unwrap();
    s.seed_library(&serde_json::from_str::<Library>(LIBRARY).unwrap()).unwrap();
    s.import_plan(&serde_json::from_str::<Plan>(PLAN).unwrap()).unwrap();
    s
}

#[test]
fn plan_survives_import_and_export() {
    let s = store();
    let original: Plan = serde_json::from_str(PLAN).unwrap();
    let back = s.plan(&original.id).unwrap();
    assert_eq!(back.weeks, original.weeks);
    assert_eq!(back.routines, original.routines);
    assert_eq!(back.notes, original.notes);
    assert_eq!(back.workouts.len(), original.workouts.len());
    for w in &original.workouts {
        assert_eq!(back.workout(&w.id).unwrap(), w);
    }
    assert!(s.plans().unwrap()[0].active, "first plan becomes active");
    assert_eq!(s.plans().unwrap()[0].sessions, 36);
}

#[test]
fn routines_are_shared_and_protected() {
    let mut s = store();
    let mut warm = s.routines().unwrap().into_iter().find(|r| r.id == "standard-warm-up").unwrap();
    let dekiru_core::model::Item::Set { steps, .. } = &mut warm.items[0] else { panic!("set") };
    steps.truncate(2);
    s.save_routine(&warm).unwrap();
    // Every workout that links the routine plays the new version.
    let w = s.workout("circuit-a-1").unwrap().resolved(&s.routines().unwrap());
    assert_eq!(w.items[0].steps().len(), 2);
    assert!(s.delete_routine("standard-warm-up").is_err(), "in use");
    let spare = dekiru_core::model::Routine { id: "spare".into(), name: "Spare".into(), ..warm.clone() };
    s.save_routine(&spare).unwrap();
    s.delete_routine("spare").unwrap();
    let mut bad = s.workout("circuit-a-1").unwrap();
    bad.items[0] = dekiru_core::model::Item::Routine { routine: "missing".into() };
    assert!(s.save_workout(&bad).is_err());
}

#[test]
fn reimporting_a_plan_replaces_it() {
    let mut s = store();
    let p: Plan = serde_json::from_str(PLAN).unwrap();
    s.import_plan(&p).unwrap();
    assert_eq!(s.plans().unwrap().len(), 1);
    assert_eq!(s.plan(&p.id).unwrap().sessions().len(), 36);
}

#[test]
fn invalid_plans_are_refused() {
    let mut s = store();
    let mut p: Plan = serde_json::from_str(PLAN).unwrap();
    let dekiru_core::model::Item::Set { steps, .. } = &mut p.workouts[0].items[1] else { panic!() };
    steps[0].exercise = Some("no-such-move".into());
    let Err(Error::Invalid(problems)) = s.import_plan(&p) else { panic!("should refuse") };
    assert!(problems[0].contains("no-such-move"));
}

#[test]
fn exercises_and_equipment_are_managed() {
    let mut s = store();
    assert_eq!(s.equipment().unwrap(), vec![dekiru_core::model::Equipment { id: "kettlebell".into(), name: "Kettlebell".into() }]);
    s.save_equipment(&dekiru_core::model::Equipment { id: "band".into(), name: "Resistance band".into() }).unwrap();
    let e = Exercise { id: "band-pull".into(), name: "Band pull-apart".into(), equipment: Some("band".into()), ..Default::default() };
    s.save_exercise(&e).unwrap();
    assert_eq!(s.library().unwrap().last().unwrap().source, Source::Custom);
    assert!(s.delete_equipment("band").is_err(), "equipment in use stays");
    let bad = Exercise { equipment: Some("rower".into()), ..e.clone() };
    assert!(s.save_exercise(&bad).is_err());

    // Built-ins can be edited, and the edit survives the library loading again.
    let mut dl = s.exercise("deadlift").unwrap().unwrap();
    dl.cue = "My cue".into();
    s.save_exercise(&dl).unwrap();
    s.seed_library(&serde_json::from_str::<Library>(LIBRARY).unwrap()).unwrap();
    assert_eq!(s.exercise("deadlift").unwrap().unwrap().cue, "My cue");
    assert!(s.library().unwrap().iter().any(|x| x.exercise.id == "deadlift" && x.source == Source::Builtin));
    // Exercises a workout uses cannot be deleted; unused ones can.
    assert!(s.delete_exercise("deadlift").is_err());
    s.delete_exercise("band-pull").unwrap();
    s.delete_equipment("band").unwrap();
}

#[test]
fn plans_can_be_deleted() {
    let mut s = store();
    let mut p: Plan = serde_json::from_str(PLAN).unwrap();
    p.id = "copy".into();
    p.name = "Copy".into();
    s.import_plan(&p).unwrap();
    s.delete_plan("kb-12wk-8-24").unwrap();
    assert_eq!(s.active_plan().unwrap().unwrap().id, "copy", "another plan becomes active");
    assert!(s.workout("basics-a-1").is_ok(), "workouts stay");
}

#[test]
fn runs_events_sets_and_history_round_trip() {
    let mut s = store();
    s.add_bell(8).unwrap();
    let run = s
        .start_run(&NewRun {
            plan_id: Some("kb-12wk-8-24".into()),
            plan_session: Some(1),
            workout_id: "basics-a-1".into(),
            name: "Week 1, Mon: Basics A 1".into(),
            started: 1_000,
        })
        .unwrap();
    s.append_event(&run, &Event::new(1_000, EventKind::StartSet { side: None, count_in: 0 })).unwrap();
    s.append_event(&run, &Event::new(31_000, EventKind::EndSet { reps: Some(10), kg: None })).unwrap();
    assert_eq!(s.events(&run).unwrap().len(), 2);
    assert!(s.open_run().unwrap().is_some());
    assert!(s.done_sessions("kb-12wk-8-24").unwrap().is_empty());

    let sets = vec![SetRow { exercise: "deadlift".into(), set: 1, reps: Some(10), kg: Some(8), seconds: 30, skipped: false, target: Some([8, 10]) }];
    s.finish_run(&run, 60_000, Some(5), Some("Good"), None, &sets).unwrap();
    assert!(s.open_run().unwrap().is_none());
    assert_eq!(s.done_sessions("kb-12wk-8-24").unwrap(), vec![1]);
    let h = s.history().unwrap();
    assert_eq!((h[0].sets, h[0].reps, h[0].effort), (1, 10, Some(5)));

    // Starting the plan over clears its progress and keeps the run in history.
    assert_eq!(s.plan_reset_at("kb-12wk-8-24").unwrap(), None);
    s.reset_plan("kb-12wk-8-24", 90_000).unwrap();
    assert!(s.done_sessions("kb-12wk-8-24").unwrap().is_empty());
    assert_eq!(s.plan_reset_at("kb-12wk-8-24").unwrap(), Some(90_000));
    assert_eq!(s.history().unwrap().len(), 1, "history is kept");
    assert_eq!(s.sets(&run).unwrap().len(), 1);
    assert_eq!(s.all_sets().unwrap()[&run], sets);
    let ex = s.exercise_history("deadlift").unwrap();
    assert_eq!((ex.len(), ex[0].top_kg(), ex[0].text().as_str()), (1, Some(8), "8 kg × 10"));
    assert_eq!(ex[0].sets[0].hit(), Some(true));

    let exported = s.export_history(99).unwrap();
    let json = serde_json::to_string(&exported).unwrap();
    let mut other = store();
    let back: History = serde_json::from_str(&json).unwrap();
    assert_eq!(other.import_history(&back).unwrap(), 1);
    assert_eq!(other.import_history(&back).unwrap(), 0, "importing twice adds nothing");
    assert_eq!(other.sets(&run).unwrap(), sets);
    assert_eq!(other.events(&run).unwrap().len(), 2);
    assert_eq!(other.bells().unwrap(), vec![8]);
}

#[test]
fn backup_restores_everything() {
    let mut s = store();
    s.save_exercise(&Exercise { id: "tgu".into(), name: "Turkish get-up".into(), ..Default::default() }).unwrap();
    let b = s.export_backup(1).unwrap();
    let json = serde_json::to_string_pretty(&b).unwrap();
    let mut fresh = Store::in_memory().unwrap();
    fresh.seed_library(&serde_json::from_str::<Library>(LIBRARY).unwrap()).unwrap();
    fresh.import_backup(&serde_json::from_str(&json).unwrap()).unwrap();
    assert!(fresh.exercise("tgu").unwrap().is_some());
    assert_eq!(fresh.plans().unwrap().len(), 1);
    assert_eq!(fresh.active_plan().unwrap().unwrap().sessions().len(), 36);
}

#[test]
fn workouts_are_saved_checked_and_protected() {
    let mut s = store();
    let mut w = s.workout("basics-a-1").unwrap();
    w.id = "my-a".into();
    w.name = "My A".into();
    s.save_workout(&w).unwrap();
    assert_eq!(s.workout("my-a").unwrap().name, "My A");
    // A built-in exercise used by a workout cannot go; a scheduled workout cannot either.
    assert!(s.delete_workout("basics-a-1").is_err());
    s.delete_workout("my-a").unwrap();
    w.items.clear();
    assert!(s.save_workout(&w).is_err(), "a workout needs exercises");
    // Workouts made in the app travel in backups.
    let mut mine = s.workout("basics-a-1").unwrap();
    mine.id = "mine".into();
    s.save_workout(&mine).unwrap();
    let b = s.export_backup(1).unwrap();
    assert_eq!(b.workouts.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["mine"]);
}

#[test]
fn a_version_1_database_migrates_and_keeps_its_runs() {
    let dir = std::env::temp_dir().join(format!("kb-migrate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.db");
    let _ = std::fs::remove_file(&path);
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(schema::MIGRATIONS[0]).unwrap();
        db.execute_batch(
            "PRAGMA user_version = 1;
             INSERT INTO runs VALUES ('r1', 'kb-12wk-8-24', 1, 'basics-A', 'A1', 'Week 1', 0, 1000, 2000, 4, NULL, NULL);
             INSERT INTO events VALUES ('r1', 1, 1000, '{\"at\":1000,\"type\":\"start_set\"}');
             INSERT INTO sets VALUES ('r1', 'deadlift', 1, 10, 8, 30, 0);",
        )
        .unwrap();
    }
    let mut s = Store::open(&path).unwrap();
    s.seed_library(&serde_json::from_str::<Library>(LIBRARY).unwrap()).unwrap();
    s.import_plan(&serde_json::from_str::<Plan>(PLAN).unwrap()).unwrap();
    let h = s.history().unwrap();
    assert_eq!((h.len(), h[0].plan_session, h[0].reps), (1, Some(1), 10));
    assert_eq!(s.events("r1").unwrap().len(), 1);
    assert_eq!(s.done_sessions("kb-12wk-8-24").unwrap(), vec![1]);
}

#[test]
fn preferences_are_kept() {
    let mut s = store();
    assert_eq!(s.pref("sidebar"), None);
    s.set_pref("sidebar", "collapsed").unwrap();
    s.set_pref("sidebar", "open").unwrap();
    assert_eq!(s.pref("sidebar").as_deref(), Some("open"));
}

#[test]
fn stages_come_with_the_plan_and_stay_in_order() {
    let mut s = store();
    let names: Vec<String> = s.stages().unwrap().into_iter().map(|x| x.name).collect();
    assert_eq!(names, ["Foundation", "Base", "Build", "Volume", "Deload", "Heavy", "Peak"]);
    let w = s.workout("hinge-press-3").unwrap();
    assert_eq!((w.stage.as_deref(), w.difficulty), (Some("deload"), Some(dekiru_core::model::Difficulty::Intermediate)));
    assert!(s.delete_stage("peak").is_err(), "in use");
    s.save_stage(&dekiru_core::model::Stage { id: "test".into(), name: "Test".into(), description: String::new() }).unwrap();
    assert_eq!(s.stages().unwrap().last().unwrap().id, "test", "new stages go last");
    s.delete_stage("test").unwrap();
    let mut bad = w.clone();
    bad.stage = Some("nope".into());
    assert!(s.save_workout(&bad).is_err());
    let back = s.plan("kb-12wk-8-24").unwrap();
    assert_eq!(back.stages.len(), 7);
}

#[test]
fn repeating_and_removing_a_week_moves_recorded_sessions() {
    let mut s = store();
    let id = "kb-12wk-8-24";
    let finish = |s: &mut Store, n: u32, at: i64| {
        let run = s
            .start_run(&NewRun { plan_id: Some(id.into()), plan_session: Some(n), workout_id: "basics-a-1".into(), name: format!("Session {n}"), started: at })
            .unwrap();
        s.finish_run(&run, at + 1, None, None, None, &[]).unwrap();
    };
    let mut p = s.active_plan().unwrap().unwrap();
    let wk = |p: &Plan, w: u32| p.sessions().iter().filter(|x| x.week == w).map(|x| x.ordinal).collect::<Vec<_>>();
    let (wk2, wk3) = (wk(&p, 2), wk(&p, 3));
    // Session 1 and the first of week 3 are done; then week 2 is repeated.
    finish(&mut s, 1, 1_000);
    finish(&mut s, wk3[0], 2_000);
    let (after, by) = p.repeat_week(1).unwrap();
    s.save_plan_shifted(&p, after, i64::from(by)).unwrap();
    let mut done = s.done_sessions(id).unwrap();
    done.sort();
    assert_eq!(done, vec![1, wk3[0] + wk2.len() as u32], "the week-3 run follows its week, now week 4");
    let p2 = s.active_plan().unwrap().unwrap();
    assert!(p2.weeks[2].repeat);
    assert_eq!(p2.sessions().len(), p.sessions().len());

    // A session of the repeat is done, then the repeat is removed: that run leaves the plan's
    // progress, stays in history, and the rest move back.
    let new3 = wk(&p, 3);
    finish(&mut s, new3[0], 3_000);
    let (after, by) = p.remove_week(2).unwrap();
    s.save_plan_shifted(&p, after, -i64::from(by)).unwrap();
    let mut done = s.done_sessions(id).unwrap();
    done.sort();
    assert_eq!(done, vec![1, wk3[0]]);
    assert_eq!(s.history().unwrap().len(), 3, "every run is kept");
}

#[test]
fn skips_follow_their_sessions_and_reset_clears_them() {
    let mut s = store();
    let id = "kb-12wk-8-24";
    s.skip_session(id, 1, 1_000).unwrap();
    s.skip_session(id, 5, 1_000).unwrap();
    let run = s
        .start_run(&NewRun { plan_id: Some(id.into()), plan_session: Some(2), workout_id: "basics-a-1".into(), name: "Session 2".into(), started: 2_000 })
        .unwrap();
    s.finish_run(&run, 2_001, None, None, None, &[]).unwrap();
    // Week 1's Monday moves to Saturday: sessions 1, 2, 3 become 3, 1, 2.
    let mut p = s.active_plan().unwrap().unwrap();
    let map = p.reschedule(0, "Mon", 0, "Sat").unwrap();
    s.save_plan_remapped(&p, |n| Some(map.iter().find(|(o, _)| *o == n).map_or(n, |(_, new)| *new))).unwrap();
    assert_eq!(s.skipped_sessions(id).unwrap(), vec![3, 5]);
    assert_eq!(s.done_sessions(id).unwrap(), vec![1]);
    assert_eq!(s.active_plan().unwrap().unwrap().weeks[0].on("Sat"), p.weeks[0].on("Sat"));
    s.unskip_session(id, 5).unwrap();
    assert_eq!(s.skipped_sessions(id).unwrap(), vec![3]);
    s.reset_plan(id, 5_000).unwrap();
    assert!(s.skipped_sessions(id).unwrap().is_empty());
    assert_eq!(s.history().unwrap().len(), 1);
}

#[test]
fn a_plan_keeps_its_start_day() {
    let mut s = store();
    assert_eq!(s.plan_start("kb-12wk-8-24").unwrap(), None);
    s.set_plan_start("kb-12wk-8-24", 20_809).unwrap();
    s.set_plan_start("kb-12wk-8-24", 20_816).unwrap();
    assert_eq!(s.plan_start("kb-12wk-8-24").unwrap(), Some(20_816));
}

#[test]
fn skips_reach_a_database_that_missed_them() {
    // A database migrated by a build whose plan_resets step had no plan_skips.
    let db = rusqlite::Connection::open_in_memory().unwrap();
    for sql in &crate::schema::MIGRATIONS[..crate::schema::MIGRATIONS.len() - 1] {
        db.execute_batch(sql).unwrap();
    }
    db.execute_batch(&format!("PRAGMA user_version = {}", crate::schema::MIGRATIONS.len() - 1)).unwrap();
    crate::schema::migrate(&db).unwrap();
    db.execute("INSERT INTO plan_skips (plan_id, ordinal, at) VALUES ('p', 1, 0)", []).unwrap();
    db.execute("INSERT INTO plan_starts (plan_id, day) VALUES ('p', 0)", []).unwrap();
}

#[test]
fn backups_keep_plan_dates_skips_and_starting_over() {
    let mut s = store();
    let id = "kb-12wk-8-24";
    let run =
        s.start_run(&NewRun { plan_id: Some(id.into()), plan_session: Some(1), workout_id: "basics-a-1".into(), name: "Old".into(), started: 1_000 }).unwrap();
    s.finish_run(&run, 1_001, None, None, None, &[]).unwrap();
    s.reset_plan(id, 5_000).unwrap();
    s.set_plan_start(id, 20_808).unwrap();
    s.skip_session(id, 2, 6_000).unwrap();
    let json = serde_json::to_string(&s.export_backup(7_000).unwrap()).unwrap();
    let mut fresh = store();
    fresh.import_backup(&serde_json::from_str(&json).unwrap()).unwrap();
    assert!(fresh.done_sessions(id).unwrap().is_empty(), "the run from before starting over still doesn't count");
    assert_eq!(fresh.history().unwrap().len(), 1, "but it is in history");
    assert_eq!(fresh.plan_start(id).unwrap(), Some(20_808));
    assert_eq!(fresh.skipped_sessions(id).unwrap(), vec![2]);
}
