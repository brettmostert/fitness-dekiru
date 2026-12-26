use crate::model::{Day, Item, Library, Plan, StepKind, Target, Weight, clock, parse_clock, validate_workout};
use crate::player::{Event, EventKind, Phase, due, replay, set_rows};
use crate::rules::next_session;
use crate::session::{ExerciseInfo, Session, build};

const PLAN: &str = include_str!("../../../assets/plans/kb-12wk-8-24.kbplan.json");
const LIBRARY: &str = include_str!("../../../assets/library/exercises.json");
const RUNS: &str = include_str!("../fixtures/workout-player-data.json");

fn plan() -> Plan {
    serde_json::from_str(PLAN).unwrap()
}

fn library() -> Library {
    serde_json::from_str(LIBRARY).unwrap()
}

/// Without the shared warm-up and cool-down, as the recorded runs and timer tests expect.
fn session(plan: &Plan, workout: &str) -> Session {
    let mut w = plan.workout(workout).unwrap().clone();
    w.items.retain(|i| !matches!(i, Item::Routine { .. }));
    full_session(&w)
}

fn full_session(w: &crate::model::Workout) -> Session {
    let lib = library();
    build(&w.name, w, |id| {
        let e = lib.exercises.iter().find(|e| e.id == id).unwrap();
        ExerciseInfo { name: e.name.clone(), cue: e.cue.clone(), per_side: e.per_side }
    })
}

fn ev(at_s: i64, kind: EventKind) -> Event {
    Event::new(at_s * 1000, kind)
}

#[test]
fn bundled_plan_is_valid_and_complete() {
    let p = plan();
    let lib = library();
    let problems = p.validate(|id| lib.exercises.iter().any(|e| e.id == id));
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(p.sessions().len(), 36);
    assert_eq!(p.weeks(), 12);
    assert_eq!(p.columns(), ["Mon", "Wed", "Fri"]);
    assert_eq!((p.pattern_for(0), p.pattern_for(1)), (&p.training_days[..], &p.training_days[..]), "no alternate week");
    let a1 = p.workout("basics-a-1").unwrap();
    assert_eq!(p.workouts.iter().filter(|w| w.routines().count() == 2).count(), 34, "every workout shares the routines");
    assert_eq!(a1.name, "Basics A 1");
    assert_eq!(a1.items.len(), 5, "warm-up, three sets, cool-down");
    let Item::Set { times, steps } = &a1.items[1] else { panic!("set") };
    assert!(lib.exercises.iter().find(|e| e.id == "deadlift").unwrap().equipment.as_deref() == Some("kettlebell"));
    assert!(lib.exercises.iter().find(|e| e.id == "cat-cow").unwrap().equipment.is_none());
    assert_eq!((*times, steps[0].target, steps[0].weight), (3, Target::Reps { min: 8, max: Some(10) }, Some(Weight { min: 8, max: None })));
    assert_eq!((steps[1].kind, steps[1].target), (StepKind::Rest, Target::Time { seconds: 60 }));
}

#[test]
fn weeks_play_in_order_and_days_in_weekday_order() {
    let mut p = plan();
    // A week written Fri, Mon still plays Mon first; an added week goes on the end.
    p.weeks[0].days.reverse();
    let mut extra = p.weeks[11].clone();
    extra.days.push(Day { day: "Sat".into(), workout: "basics-a-1".into() });
    p.weeks.push(extra);
    let s = p.sessions();
    assert_eq!((s[0].day, s[0].workout.id.as_str()), ("Mon", "basics-a-1"));
    assert_eq!((s.len(), p.weeks()), (40, 13));
    assert_eq!(p.columns(), ["Mon", "Wed", "Fri", "Sat"]);
    p.alternate_days = vec!["Tue".into(), "Thu".into(), "Sat".into()];
    assert_eq!(p.pattern_for(1), ["Tue", "Thu", "Sat"]);
    assert_eq!(p.pattern_for(2), ["Mon", "Wed", "Fri"]);
    p.weeks[1].days.push(Day { day: "Mon".into(), workout: "basics-a-1".into() });
    assert!(!p.validate(|_| true).is_empty(), "two workouts on one day");
}

#[test]
fn routines_fill_in() {
    let p = plan();
    let w = p.workout("circuit-a-1").unwrap();
    assert!(matches!(&w.items[0], Item::Routine { routine } if routine == "standard-warm-up"), "stored as a link");
    let r = w.resolved(&p.routines);
    assert_eq!(r.items.len(), 3, "warm-up set, main set, cool-down set");
    assert_eq!((r.items[0].times(), r.items[0].steps().len()), (1, 5), "a routine is one set done once");
    let mut broken = w.clone();
    broken.items[0] = Item::Routine { routine: "gone".into() };
    let lib = library();
    assert_eq!(validate_workout(&broken, &p.routines, |id| lib.exercises.iter().any(|e| e.id == id)).len(), 1);
}

#[test]
fn invalid_workouts_are_reported() {
    let mut w = plan().workout("basics-a-1").unwrap().clone();
    let Item::Set { steps, .. } = &mut w.items[1] else { panic!() };
    steps[0].target = Target::Reps { min: 10, max: Some(8) };
    steps[0].exercise = Some("nope".into());
    steps[1].target = Target::Reps { min: 5, max: None };
    let lib = library();
    let problems = validate_workout(&w, &plan().routines, |id| lib.exercises.iter().any(|e| e.id == id));
    assert_eq!(problems.len(), 3, "{problems:?}");
}

#[test]
fn warm_up_and_cool_down_play_but_only_exercise_steps_are_stats() {
    let p = plan();
    let w = p.workout("basics-a-1").unwrap().resolved(&p.routines);
    let s = full_session(&w);
    assert_eq!(s.steps.len(), 5 + 9 + 4);
    assert_eq!((s.steps[0].kind, s.steps[5].kind, s.steps[17].kind), (StepKind::Warmup, StepKind::Exercise, StepKind::Cooldown));
    assert_eq!((s.steps[4].rest, s.steps[5].rest), (0, 60), "rest steps become the rest after the step before");
    let mut evs = Vec::new();
    for i in 0..s.steps.len() as i64 {
        evs.push(ev(i * 60, EventKind::StartSet { side: None, count_in: 0 }));
        evs.push(ev(i * 60 + 30, EventKind::EndSet { reps: Some(10), kg: None }));
    }
    let st = replay(&s, &evs);
    assert_eq!(st.phase, Phase::Feedback);
    assert_eq!(set_rows(&s, &st).len(), 9);
}

#[test]
fn every_library_exercise_with_video_names_files_that_exist() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/videos/");
    for e in library().exercises {
        for f in &e.media.video {
            assert!(std::path::Path::new(&format!("{dir}{f}")).exists(), "{} -> {f}", e.id);
        }
    }
}

#[test]
fn plan_round_trips_through_json() {
    let p = plan();
    let again: Plan = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(p, again);
}

#[test]
fn weights_are_as_the_workout_sets_them() {
    let p = plan();
    let s = session(&p, "circuit-a-1");
    assert_eq!((s.exercises[0].kg, s.exercises[0].weight.as_deref()), (Some(8), Some("8–12 kg")), "a range logs its low end");
    assert_eq!(s.exercises[1].weight.as_deref(), Some("8 kg"));
}

#[test]
fn times_read_and_show_as_a_clock() {
    assert_eq!((parse_clock("00:30"), parse_clock("01:30"), parse_clock("45"), parse_clock("1:02:00")), (Some(30), Some(90), Some(45), Some(3720)));
    assert_eq!((parse_clock("1:75"), parse_clock("x"), parse_clock("")), (None, None, None));
    assert_eq!((clock(30), clock(90), clock(600)), ("0:30".to_string(), "1:30".to_string(), "10:00".to_string()));
}

#[test]
fn a_manual_rest_waits_for_you() {
    let p = plan();
    let mut w = p.workout("circuit-a-1").unwrap().clone();
    w.items.retain(|i| !matches!(i, Item::Routine { .. }));
    let Item::Set { steps, .. } = &mut w.items[0] else { panic!() };
    steps[1].target = Target::Manual;
    let s = full_session(&w);
    assert!(s.steps[0].rest_manual && !s.steps[1].auto, "after a manual rest you start the next step");
    let evs = vec![ev(0, EventKind::StartSet { side: None, count_in: 0 }), ev(40, EventKind::EndSet { reps: None, kg: None })];
    let st = replay(&s, &evs);
    assert!(st.rest_manual(&s));
    assert_eq!(due(&s, &st, 10_000_000), None);
}

#[test]
fn repeat_week_inserts_a_copy_and_only_repeats_can_go() {
    let mut p = plan();
    let weeks = p.weeks.len();
    let total = p.sessions().len() as u32;
    let wk2 = p.sessions().iter().filter(|s| s.week == 2).count() as u32;
    let through2 = p.sessions().iter().filter(|s| s.week <= 2).count() as u32;
    assert_eq!(p.repeat_week(1), Some((through2, wk2)));
    assert_eq!(p.weeks.len(), weeks + 1);
    assert!(p.weeks[2].repeat && !p.weeks[1].repeat);
    assert_eq!(p.weeks[2].days, p.weeks[1].days, "the new week 3 is week 2 again");
    assert_eq!(p.sessions().len() as u32, total + wk2);
    assert_eq!(p.remove_week(1), None, "the plan's own weeks stay");
    assert_eq!(p.remove_week(2), Some((through2, wk2)));
    assert_eq!(p, plan(), "removing the repeat gives the plan back");
    // The mark survives a save.
    p.repeat_week(0);
    let back: Plan = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(back.weeks[1].repeat);
}

#[test]
fn rescheduling_moves_one_session_only() {
    let mut p = plan();
    let days: Vec<String> = p.weeks[0].days.iter().map(|d| d.day.clone()).collect();
    assert_eq!(days, ["Mon", "Wed", "Fri"]);
    let wed = p.weeks[0].on("Wed").unwrap().to_string();
    // Starting on Monday 21 Dec 2026 (day 20808): Tue 22 is free, Wed 23 is taken.
    let start = 20_808;
    assert_eq!(crate::model::weekday(start), 0);
    let free = p.free_dates(start, start, 14);
    assert!(free.contains(&(start + 1)) && free.contains(&(start + 8)) && !free.contains(&(start + 2)));
    assert_eq!(p.slot_on(start, start + 10), Some((1, "Thu")));
    assert_eq!(p.slot_on(start, start - 1), None);
    assert_eq!(p.reschedule(0, "Mon", 0, "Wed"), None, "a day already taken");
    // Monday's session moves to Saturday: Wednesday and Friday keep their days and come first.
    let map = p.reschedule(0, "Mon", 0, "Sat").unwrap();
    assert_eq!(map, vec![(1, 3), (2, 1), (3, 2)]);
    assert_eq!(p.weeks[0].on("Wed"), Some(wed.as_str()));
    assert!(p.weeks[0].on("Mon").is_none());
    assert_eq!(p.sessions().len(), plan().sessions().len());
    assert!(p.weeks[1..] == plan().weeks[1..], "later weeks are untouched");
}

#[test]
fn sessions_have_dates_and_today_is_separate_from_next() {
    use crate::rules::{missed, on_day, upcoming};
    let p = plan();
    let start = 20_808; // Monday 21 Dec 2026
    assert_eq!(crate::model::monday_of(start + 4), start);
    let s = p.sessions();
    assert_eq!((s[0].date(start), s[1].date(start), s[3].date(start)), (start, start + 2, start + 7));
    // Wednesday, with Monday's session not done: today is Wednesday's, Monday's was missed,
    // and next is Friday's.
    let wed = start + 2;
    assert_eq!(on_day(&p, start, wed)[0].ordinal, 2);
    assert_eq!(missed(&p, start, wed, &[]).iter().map(|x| x.ordinal).collect::<Vec<_>>(), vec![1]);
    assert_eq!(upcoming(&p, start, wed, &[]).first().map(|x| x.ordinal), Some(3));
    assert!(missed(&p, start, wed, &[1]).is_empty(), "done or skipped is not missed");
    assert!(on_day(&p, start, start + 1).is_empty(), "Tuesday is a rest day");
}

#[test]
fn renumbering_follows_weeks_and_days() {
    use crate::model::renumbering;
    let old = plan();
    // Week 1 removed, week 2 moved from Mon/Wed/Fri to Tue/Thu/Sat: week 2's sessions (4, 5, 6)
    // become 1, 2, 3; week 1's are gone.
    let mut new = old.clone();
    new.weeks.remove(0);
    for d in &mut new.weeks[0].days {
        d.day = match d.day.as_str() {
            "Mon" => "Tue",
            "Wed" => "Thu",
            _ => "Sat",
        }
        .into();
    }
    let map = renumbering(&old, &new, |w| w.checked_sub(1));
    assert_eq!(&map[..6], &[(1, None), (2, None), (3, None), (4, Some(1)), (5, Some(2)), (6, Some(3))]);
    assert_eq!(map.len(), old.sessions().len());
}

#[test]
fn next_session_follows_plan_order() {
    let p = plan();
    assert_eq!(next_session(&p, &[]).unwrap().workout.id, "basics-a-1");
    let n = next_session(&p, &[1]).unwrap();
    assert_eq!((n.ordinal, n.day, n.workout.id.as_str()), (2, "Wed", "basics-a-2"));
    let n = next_session(&p, &[1, 2, 3, 4, 5, 6]).unwrap();
    assert_eq!((n.week, n.workout.id.as_str(), n.focus), (3, "squat-press-1", "Red: Build core volume"));
}

#[test]
fn sets_session_has_one_step_per_set() {
    let p = plan();
    let s = session(&p, "basics-a-1");
    assert_eq!(s.steps.len(), 9);
    assert!(s.steps.iter().all(|st| !st.circuit && !st.auto));
    assert!(s.exercises.iter().all(|e| e.kg == Some(8)));
    assert!(s.exercises[2].per_side);
}

#[test]
fn circuit_session_rotates_stations_each_round() {
    let p = plan();
    let s = session(&p, "circuit-a-1");
    assert!(s.steps.iter().all(|st| st.circuit));
    assert!(!s.steps[0].auto && s.steps[1].auto, "the first interval waits for Start");
    assert_eq!(s.steps.len(), 16, "4 rounds × 4 stations");
    assert_eq!(s.steps[3].rest, 90, "round rest after the last station");
    assert_eq!(s.steps[0].rest, 20);
    assert_eq!(s.steps[0].work, Some(40));
}

/// The full A1 run from 24 Dec 2026, recorded by the web player, replays to 9 sets of 10.
#[test]
fn recorded_run_replays() {
    #[derive(serde::Deserialize)]
    struct Doc {
        data: Event,
    }
    #[derive(serde::Deserialize)]
    struct Run {
        id: String,
        events: Vec<Doc>,
    }
    #[derive(serde::Deserialize)]
    struct File {
        runs: Vec<Run>,
    }
    let file: File = serde_json::from_str(RUNS).unwrap();
    let p = plan();
    let s = session(&p, "basics-a-1");

    let test = &file.runs[0];
    assert_eq!(test.id, "run-20261223191545");
    let st = replay(&s, &test.events.iter().map(|d| d.data.clone()).collect::<Vec<_>>());
    assert_eq!(st.phase, Phase::Done);
    assert_eq!(st.logs.len(), 2);

    let full = &file.runs[1];
    let events: Vec<Event> = full.events.iter().map(|d| d.data.clone()).collect();
    let st = replay(&s, &events);
    assert_eq!(st.phase, Phase::Done);
    assert_eq!(st.effort, Some(4));
    let rows = set_rows(&s, &st);
    assert_eq!(rows.len(), 9);
    assert!(rows.iter().all(|r| r.reps == Some(10) && r.kg == Some(8)));
    assert_eq!(rows[0].exercise, "deadlift");
    assert_eq!(rows[8].exercise, "single-arm-row");
}

#[test]
fn undo_pause_and_late_reps() {
    let p = plan();
    let s = session(&p, "basics-a-1");
    let mut evs = vec![ev(0, EventKind::StartSet { side: None, count_in: 0 }), ev(30, EventKind::EndSet { reps: None, kg: None })];
    let st = replay(&s, &evs);
    assert_eq!((st.phase, st.i), (Phase::Rest, 1));
    assert_eq!(st.logs[0].secs, 30);

    // Reps said after tapping "Set done" fill the last set.
    evs.push(ev(32, EventKind::EndSet { reps: Some(9), kg: None }));
    let st = replay(&s, &evs);
    assert_eq!(st.logs[0].reps, Some(9));
    // And so does the bell alone, whatever its size.
    evs.push(ev(33, EventKind::EndSet { reps: None, kg: Some(24) }));
    let st = replay(&s, &evs);
    assert_eq!((st.logs[0].reps, st.logs[0].kg), (Some(9), Some(24)));

    // Pausing during rest stops the countdown.
    evs.push(ev(40, EventKind::Pause));
    let st = replay(&s, &evs);
    assert_eq!(st.rest_left(&s, 100_000), 60.0 - 10.0);
    evs.push(ev(100, EventKind::Resume));
    let st = replay(&s, &evs);
    assert_eq!(st.rest_left(&s, 110_000), 60.0 - 20.0);

    // Undo removes the last event that counts.
    evs.push(ev(101, EventKind::AddRest { seconds: Some(30) }));
    assert_eq!(replay(&s, &evs).extra, 30);
    evs.push(ev(102, EventKind::Undo));
    assert_eq!(replay(&s, &evs).extra, 0);
}

#[test]
fn circuit_runs_on_its_timers() {
    let p = plan();
    let s = session(&p, "circuit-a-1");
    let mut evs = vec![ev(0, EventKind::StartSet { side: None, count_in: 0 })];
    let mut now = 0;
    // Drive the clock in 1 s ticks, appending whatever the timers raise.
    while now < 30 * 60 * 1000 {
        now += 1000;
        let st = replay(&s, &evs);
        if st.phase == Phase::Feedback {
            break;
        }
        if let Some(e) = due(&s, &st, now) {
            evs.push(e);
        }
    }
    let st = replay(&s, &evs);
    assert_eq!(st.phase, Phase::Feedback);
    assert_eq!(st.logs.len(), 16);
    assert!(st.logs.iter().all(|l| l.secs == 40));
    // 16 × 40 s work, 12 × 20 s rest, 3 × 90 s round rest, and a count-in before each set
    // that starts itself.
    let total = (evs.last().unwrap().at / 1000) as u32;
    assert_eq!(total, 16 * 40 + 12 * 20 + 3 * 90 + 15 * crate::player::COUNT_IN);
}

#[test]
fn a_duplicate_timer_event_does_nothing() {
    let p = plan();
    let s = session(&p, "circuit-a-1");
    let mut evs = vec![ev(0, EventKind::StartSet { side: None, count_in: 0 })];
    let st = replay(&s, &evs);
    let end = due(&s, &st, 40_000).unwrap();
    evs.push(end.clone());
    evs.push(Event { at: 40_500, ..end });
    let st = replay(&s, &evs);
    assert_eq!((st.logs.len(), st.i), (1, 1));
}

#[test]
fn sets_pair_up_and_split_apart() {
    use crate::model::{Item, Step, StepKind, Target, pair_sets, split_set};
    let ex = |id: &str| Step {
        kind: StepKind::Exercise,
        exercise: Some(id.into()),
        target: Target::Reps { min: 8, max: Some(10) },
        weight: None,
        note: String::new(),
    };
    let rest = || Step::rest(Target::Time { seconds: 60 });
    let mut items = vec![Item::Set { times: 3, steps: vec![ex("goblet-squat"), rest()] }, Item::Set { times: 4, steps: vec![ex("single-arm-row"), rest()] }];
    assert!(pair_sets(&mut items, 0));
    let Item::Set { times, steps } = &items[0] else { panic!() };
    assert_eq!(*times, 4);
    let kinds: Vec<Option<&str>> = steps.iter().map(|s| s.exercise.as_deref()).collect();
    assert_eq!(kinds, [Some("goblet-squat"), Some("single-arm-row"), None], "both exercises, then one rest");
    assert!(!pair_sets(&mut items, 0), "nothing to pair with");
    assert!(split_set(&mut items, 0));
    assert_eq!(items.len(), 2);
    for it in &items {
        let Item::Set { times: 4, steps } = it else { panic!() };
        assert_eq!((steps.len(), steps[1].kind), (2, StepKind::Rest), "each exercise gets the rest back");
    }
}

#[test]
fn spoken_commands_are_understood() {
    use crate::voice::{Command as C, parse};
    let cases: &[(&str, Option<C>)] = &[
        ("Done.", Some(C::Done { reps: None, kg: None })),
        ("End the session.", Some(C::EndWorkout)),
        ("Let's end the workout", Some(C::EndWorkout)),
        ("End the set", None),
        ("Done, 12 reps.", Some(C::Done { reps: Some(12), kg: None })),
        ("done twelve", Some(C::Done { reps: Some(12), kg: None })),
        ("Finished. Twenty-four kilos.", Some(C::Done { reps: None, kg: Some(24) })),
        ("Ten reps", Some(C::Reps(10))),
        ("Sixteen kilos.", Some(C::Kg(16))),
        ("16kg", Some(C::Kg(16))),
        ("Twelve.", Some(C::Number(12))),
        ("I did eleven", Some(C::Number(11))),
        ("Seven out of ten.", Some(C::Number(7))),
        ("Go!", Some(C::Start)),
        ("Let's go", Some(C::Start)),
        ("Pause.", Some(C::Pause)),
        ("Hold on", Some(C::Pause)),
        ("Resume", Some(C::Resume)),
        ("Skip this one", Some(C::Skip)),
        ("Undo that", Some(C::Undo)),
        ("Go back", Some(C::Undo)),
        ("30 seconds more rest.", Some(C::MoreRest(30))),
        ("I need more rest", Some(C::MoreRest(30))),
        ("A minute more rest", Some(C::MoreRest(60))),
        ("Two minutes more rest", Some(C::MoreRest(120))),
        ("Other side", Some(C::Switch)),
        ("What's next?", Some(C::WhatNext)),
        ("How long left?", Some(C::TimeLeft)),
        ("Say that again", Some(C::Repeat)),
        ("Stop listening", Some(C::StopListening)),
        ("The weather is lovely today, isn't it", None),
        ("", None),
    ];
    for (heard, want) in cases {
        assert_eq!(parse(heard), *want, "heard {heard:?}");
    }
}

#[test]
fn the_coach_says_what_changed() {
    use crate::coach::{Style, lines, timer};
    let p = plan();
    let s = session(&p, "squat-press-3");
    let kg = |_: usize| Some(16);
    let style = Style { listening: true };
    let mut events = Vec::new();
    let mut said = Vec::new();
    let step = |events: &mut Vec<Event>, at: i64, kind: EventKind| {
        let before = replay(&s, events);
        events.push(Event::new(at, kind));
        let after = replay(&s, events);
        lines(&s, &before, &after, style, kg)
    };
    said.push(step(&mut events, 0, EventKind::StartSet { side: None, count_in: 0 }));
    said.push(step(&mut events, 30_000, EventKind::EndSet { reps: None, kg: None }));
    said.push(step(&mut events, 31_000, EventKind::LogReps { reps: Some(12), kg: None, exercise: None, set: None }));
    said.push(step(&mut events, 32_000, EventKind::Pause));
    said.push(step(&mut events, 33_000, EventKind::Resume));
    said.push(step(&mut events, 34_000, EventKind::AddRest { seconds: Some(30) }));
    said.push(step(&mut events, 35_000, EventKind::Undo));
    assert_eq!(said[0], ["Let's go. Set 1 of 4. Two-hand swing. 12 to 15 reps, 16 kilos."]);
    // The same exercise again: nothing about what's next. The question goes last.
    assert_eq!(said[1], ["Rest 1 minute.", "How many reps?"]);
    assert_eq!(said[2], ["12 reps."]);
    assert_eq!(said[3], ["Paused."]);
    assert_eq!(said[4], ["Back to it."]);
    assert_eq!(said[5], ["30 seconds more rest."]);
    assert_eq!(said[6], ["Undone."]);

    // Timer marks: ten seconds left, then rest's up (this rest is started by hand).
    let st = replay(&s, &events[..2]);
    assert_eq!(timer(&s, &st, 10.4, 9.9, kg).as_deref(), Some("10 seconds."));
    assert_eq!(timer(&s, &st, 0.2, -0.1, kg).as_deref(), Some("Rest's up. Say go when you're ready."));
    assert_eq!(timer(&s, &st, 20.0, 19.0, kg), None);

    // The next set of the same exercise: just the count.
    let before = replay(&s, &events[..2]);
    let mut on = events[..2].to_vec();
    on.push(Event::new(100_000, EventKind::StartSet { side: None, count_in: 0 }));
    assert_eq!(lines(&s, &before, &replay(&s, &on), style, kg), ["Set 2 of 4."]);
    // Later rests don't say how to go on again.
    on.push(Event::new(130_000, EventKind::EndSet { reps: Some(12), kg: None }));
    let st = replay(&s, &on);
    assert_eq!(timer(&s, &st, 0.2, -0.1, kg).as_deref(), Some("Rest's up."));
    // A skip during the set says what's next, and doesn't ask for reps.
    let before = replay(&s, &on);
    on.push(Event::new(200_000, EventKind::StartSet { side: None, count_in: 0 }));
    let before2 = replay(&s, &on);
    on.push(Event::new(210_000, EventKind::SkipSet));
    let _ = before;
    assert_eq!(lines(&s, &before2, &replay(&s, &on), style, kg), ["Skipped.", "Set 4 of 4 next."]);
}

#[test]
fn the_screen_is_described_as_the_command_model_learned_it() {
    use crate::coach::screen_line;
    let p = plan();
    let s = session(&p, "squat-press-3");
    let kg = |_: usize| Some(16);
    let at = |events: &[Event]| screen_line(&s, &replay(&s, events), kg);
    let mut events = Vec::new();
    assert_eq!(at(&events), "Ready: Two-hand swing set 1 of 4, target 12-15 reps, 16 kg");
    events.push(Event::new(0, EventKind::StartSet { side: None, count_in: 0 }));
    assert_eq!(at(&events), "Set in progress: Two-hand swing, set 1 of 4, target 12-15 reps, 16 kg");
    events.push(Event::new(30_000, EventKind::Pause));
    assert_eq!(at(&events), "Paused during Two-hand swing set 1 of 4");
    events.push(Event::new(31_000, EventKind::Resume));
    events.push(Event::new(40_000, EventKind::EndSet { reps: Some(12), kg: None }));
    assert_eq!(at(&events), "Resting after Two-hand swing set 1 of 4. Next: Two-hand swing set 2 of 4");
}

#[test]
fn numbers_are_written_out_for_the_voice() {
    use crate::voice::numbers_in_words as w;
    assert_eq!(w("Set 2 of 4. 10 to 12 reps, 16 kilos."), "Set two of four. ten to twelve reps, sixteen kilos.");
    assert_eq!(w("Rest 90 seconds"), "Rest ninety seconds");
    assert_eq!(w("1:30 left"), "one thirty left");
    assert_eq!(w("2.5 kg"), "two point five kg");
    assert_eq!(w("105 and 2000 and 1250"), "one hundred and five and two thousand and one thousand two hundred and fifty");
    assert_eq!(w("no digits"), "no digits");
}

/// Plays whole workouts through, timers and all, and checks what the coach says between sets:
/// each thing once, questions last, and nothing cut off. `--nocapture` prints the transcript.
#[test]
fn whole_workouts_are_talked_through_briefly() {
    use crate::coach::{Style, lines, timer};
    let p = plan();
    for (id, budget) in [("basics-a-1", 300), ("circuit-a-1", 280), ("hinge-overhead-1", 300)] {
        // What was said, by what, and when (ms).
        let mut said: Vec<(String, Vec<String>, i64)> = Vec::new();
        let mut w = p.workout(id).unwrap().clone();
        // Fill routines in, as the app does.
        let mut items = Vec::new();
        for it in w.items.drain(..) {
            match it {
                Item::Routine { routine, .. } => items.extend(p.routines.iter().find(|r| r.id == routine).unwrap().items.clone()),
                other => items.push(other),
            }
        }
        w.items = items;
        let s = full_session(&w);
        let kg = |e: usize| s.steps.iter().find(|st| st.ex == e).filter(|st| st.kind == StepKind::Exercise).map(|_| 16);
        let style = Style { listening: true };
        let mut events: Vec<Event> = Vec::new();
        let mut t: i64 = 0;
        println!("\n===== {id}");
        let say = |said: &mut Vec<(String, Vec<String>, i64)>, events: &mut Vec<Event>, e: Event, label: &str| {
            let before = replay(&s, events);
            let at = e.at;
            events.push(e);
            let after = replay(&s, events);
            let l = lines(&s, &before, &after, style, kg);
            let words: usize = l.iter().map(|x| x.split_whitespace().count()).sum();
            println!("[{:>4}s] {label:<9} ({words:>2} words) {}", at / 1000, l.join(" | "));
            said.push((label.to_string(), l, at));
        };
        for _ in 0..400 {
            let st = replay(&s, &events);
            match st.phase {
                Phase::Ready => say(&mut said, &mut events, Event::new(t, EventKind::StartSet { side: None, count_in: 0 }), "start"),
                Phase::Work => {
                    let step = &s.steps[st.i];
                    if let Some(wk) = step.work {
                        for sec in 1..=(wk + crate::player::COUNT_IN) as i64 + 1 {
                            let now = t + sec * 1000;
                            let a = replay(&s, &events);
                            if let Some(line) = timer(&s, &a, a.work_left(&s, now - 1000).unwrap_or(0.0), a.work_left(&s, now).unwrap_or(0.0), kg) {
                                println!("[{:>4}s] timer             {line}", now / 1000);
                                assert!(!s.exercises[step.ex].two_sides(), "{id}: {line} in a hold done each side");
                            }
                            if let Some(e) = due(&s, &a, now) {
                                t = now;
                                say(&mut said, &mut events, e, "time up");
                                break;
                            }
                        }
                    } else {
                        t += 40_000;
                        say(&mut said, &mut events, Event::new(t, EventKind::EndSet { reps: None, kg: None }), "done");
                        let a = replay(&s, &events);
                        if a.phase == Phase::Rest && s.exercises[s.steps[st.i].ex].reps.is_some() && step.kind == StepKind::Exercise {
                            t += 3000;
                            say(&mut said, &mut events, Event::new(t, EventKind::LogReps { reps: Some(10), kg: None, exercise: None, set: None }), "reps");
                        }
                    }
                }
                Phase::Rest => {
                    let a = replay(&s, &events);
                    if a.rest_manual(&s) {
                        t += 20_000;
                        say(&mut said, &mut events, Event::new(t, EventKind::StartSet { side: None, count_in: 0 }), "go");
                        continue;
                    }
                    let mut started = false;
                    for sec in 1..400i64 {
                        let now = t + sec * 1000;
                        let a = replay(&s, &events);
                        if let Some(line) = timer(&s, &a, a.rest_left(&s, now - 1000), a.rest_left(&s, now), kg) {
                            println!("[{:>4}s] timer             {line}", now / 1000);
                            said.push(("timer".into(), vec![line], now));
                        }
                        if let Some(e) = due(&s, &a, now) {
                            t = now;
                            say(&mut said, &mut events, e, "auto go");
                            started = true;
                            break;
                        }
                        if a.rest_left(&s, now) <= -3.0 {
                            t = now;
                            say(&mut said, &mut events, Event::new(t, EventKind::StartSet { side: None, count_in: 0 }), "go");
                            started = true;
                            break;
                        }
                    }
                    assert!(started);
                }
                Phase::Feedback => {
                    say(&mut said, &mut events, Event::new(t + 5000, EventKind::Finish { effort: Some(7), feel: None, notes: None }), "finish");
                    break;
                }
                _ => break,
            }
        }
        assert_eq!(replay(&s, &events).phase, Phase::Done, "{id} played to the end");
        let words: usize = said.iter().flat_map(|(_, l, _)| l).map(|x| x.split_whitespace().count()).sum();
        println!("{id}: {words} words");
        assert!(words <= budget, "{id}: {words} words, over {budget}");
        for (label, l, _) in &said {
            // A question is the last thing said, so the answer isn't talked over.
            if let Some(q) = l.iter().position(|x| x.ends_with('?')) {
                assert_eq!(q, l.len() - 1, "{id}: {l:?}");
            }
            for x in l {
                assert!(!x.contains(" of 1.") && !x.contains(" of 1,"), "{id}: {x}");
            }
            // A station that starts itself says what it is, or what it is was said before it.
            if label == "auto go" {
                assert!(!l.is_empty(), "{id}: a silent start");
            }
        }
        // Said too soon before a start that comes by itself, a line would be cut off by it (about
        // 2.5 words a second).
        for w in said.windows(2) {
            if w[1].0 == "auto go" && w[1].1 != ["Go."] {
                let words: usize = w[0].1.iter().map(|x| x.split_whitespace().count()).sum();
                let needs = words as i64 * 400;
                assert!(w[1].2 - w[0].2 >= needs || w[0].1.iter().all(|x| x.starts_with("Switch")), "{id}: {:?} cut off by {:?}", w[0].1, w[1].1);
            }
        }
    }
}

#[test]
fn a_set_counts_in_before_its_clock_runs() {
    let p = plan();
    let s = session(&p, "basics-a-1");
    let mut evs = vec![ev(0, EventKind::start_set())];
    let st = replay(&s, &evs);
    assert_eq!(st.phase, Phase::Work);
    // Below zero for the count-in, then the set's clock from 0.
    assert_eq!(st.count_in_left(1_000), 2.0);
    assert_eq!(st.elapsed(1_000), 0.0);
    assert_eq!(st.count_in_left(3_000), 0.0);
    assert_eq!(st.elapsed(5_000), 2.0);
    // A pause in the count-in holds it.
    evs.push(ev(1, EventKind::Pause));
    evs.push(ev(11, EventKind::Resume));
    let st = replay(&s, &evs);
    assert_eq!(st.count_in_left(11_000), 2.0);
    // Ended in the count-in, the set took no time.
    evs.push(ev(12, EventKind::EndSet { reps: Some(8), kg: None }));
    assert_eq!(replay(&s, &evs).logs[0].secs, 0);
    // Sessions saved before the count-in read as having none.
    let old: EventKind = serde_json::from_str(r#"{"type":"start_set"}"#).unwrap();
    assert_eq!(old, EventKind::StartSet { side: None, count_in: 0 });
    assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"type":"start_set"}"#);
}

#[test]
fn auto_start_can_be_turned_on_and_off() {
    let p = plan();
    let mut s = session(&p, "squat-press-3");
    let base: Vec<bool> = s.steps.iter().map(|st| st.auto).collect();
    // On: every set after a timed rest starts by itself; held rests and the first set still wait.
    s.auto_start(Some(true));
    for (i, (w, &b)) in s.steps.windows(2).zip(&base[1..]).enumerate() {
        let want = !w[0].rest_manual && (w[0].rest > 0 || b);
        assert_eq!(w[1].auto, want, "step {}", i + 1);
    }
    assert!(!s.steps[0].auto);
    assert!(s.steps.iter().any(|st| st.auto && !st.auto_base), "rep sets after a rest now start by themselves");
    // Off: nothing does.
    s.auto_start(Some(false));
    assert!(s.steps.iter().all(|st| !st.auto));
    // Unset: as the workout has it.
    s.auto_start(None);
    assert_eq!(s.steps.iter().map(|st| st.auto).collect::<Vec<_>>(), base);

    // And the player follows it: with auto-start on, the rest ends into the next set.
    s.auto_start(Some(true));
    let events = vec![Event::new(0, EventKind::StartSet { side: None, count_in: 0 }), Event::new(30_000, EventKind::EndSet { reps: Some(12), kg: None })];
    let st = replay(&s, &events);
    assert_eq!(st.phase, Phase::Rest);
    let rest = s.steps[0].rest as i64 * 1000;
    let e = due(&s, &st, 30_000 + rest + 10).expect("starts by itself");
    assert!(matches!(e.kind, EventKind::StartSet { .. }));
}
