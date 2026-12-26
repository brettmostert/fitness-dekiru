//! The screens reached from the sidebar.

use crate::data::date_text;
use crate::ui::{self, Kind, body, button, card, chip, h2, heading, label, muted};
use crate::{State, editors, files};
use dekiru_core::model::{Item, Plan, Step, StepKind, Workout, step_text};
use dekiru_core::rules::next_session;
use dekiru_store::Source;
use rune::tok::{radius, type_};
use rune::{El, col, el, row, text, text_input};

/// "today", "yesterday", "3 days ago", "2 weeks ago", or the date for older.
pub fn ago(ms: i64) -> String {
    let days = (crate::data::now_ms() - ms).div_euclid(86_400_000);
    match days {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        2..=13 => format!("{days} days ago"),
        14..=59 => format!("{} weeks ago", days / 7),
        _ => date_text(ms),
    }
}

/// One exercise's sets in a run: name, what was done, how it compares to the target, and the
/// change since last time.
pub fn exercise_result(key: String, name: &str, sets: &[dekiru_core::player::SetRow], last: Option<&dekiru_store::ExerciseRun>) -> El {
    let t = ui::theme();
    let now = dekiru_store::ExerciseRun { run: String::new(), name: String::new(), started: 0, sets: sets.to_vec() };
    let mut r = row()
        .key(key)
        .gap(12.0)
        .center_y()
        .child(text(name.to_string()).font(type_::TITLE).color(t.text).w(200.0).truncate())
        .child(text(now.text()).font(type_::BODY).color(t.text).grow(1.0).w(0.0).min_w(120.0).truncate());
    let aimed: Vec<bool> = sets.iter().filter_map(|x| x.hit()).collect();
    if let Some([lo, hi]) = sets.iter().find_map(|x| x.target) {
        let hits = aimed.iter().filter(|h| **h).count();
        let range = if lo == hi { format!("{lo}") } else { format!("{lo}–{hi}") };
        let color = if hits == aimed.len() {
            ui::good()
        } else if hits == 0 {
            rune::Color::srgb(0xFF6B6B)
        } else {
            ui::warn()
        };
        r = r.child(chip(format!("{hits}/{} at {range} reps", aimed.len()), color).help("Sets that reached at least the low end of the rep target"));
    }
    if let Some(l) = last {
        let mut change = Vec::new();
        if let (Some(a), Some(b)) = (now.top_kg(), l.top_kg())
            && a != b
        {
            change.push(format!("{}{} kg", if a > b { "+" } else { "−" }, a.abs_diff(b)));
        }
        let (a, b) = (now.reps(), l.reps());
        if a != b && now.top_kg() == l.top_kg() {
            change.push(format!("{}{} reps", if a > b { "+" } else { "−" }, a.abs_diff(b)));
        }
        r = r.child(
            label(if change.is_empty() { "same as last time".to_string() } else { format!("{} vs last time", change.join(", ")) })
                .help(format!("Last time: {}", l.text())),
        );
    }
    r
}

/// The colour that marks a step's kind.
pub fn kind_color(k: StepKind) -> rune::Color {
    match k {
        StepKind::Warmup => ui::warn(),
        StepKind::Exercise => ui::accent(),
        StepKind::Rest => ui::theme().text_secondary,
        StepKind::Cooldown => ui::good(),
    }
}

/// One step as a line: kind, exercise, target and weight, note.
fn step_line(s: &State, key: String, st: &Step, indent: f32) -> El {
    let t = ui::theme();
    let name = st.exercise.as_deref().map_or_else(|| "Rest".to_string(), |e| s.data.exercise_name(e));
    let what = if st.kind == StepKind::Rest { st.target.text() } else { step_text(st) };
    let per_side = st.exercise.as_deref().and_then(|e| s.data.exercise(e)).is_some_and(|x| x.per_side);
    let mut note = st.note.clone();
    if per_side && note.is_empty() {
        note = "each side".into();
    }
    row()
        .key(key)
        .gap(12.0)
        .center_y()
        .pl(indent)
        .child(el().w(3.0).h(18.0).radius(1.5).fill(kind_color(st.kind)))
        .child(text(st.kind.label().to_uppercase()).font(type_::LABEL).color(kind_color(st.kind)).w(78.0))
        .child(text(name).font(type_::TITLE).color(if st.kind == StepKind::Rest { t.text_secondary } else { t.text }).w(220.0).truncate())
        .child(text(what).font(type_::BODY).color(t.text).w(170.0))
        .child(label(note))
}

fn set_head(key: String, times: u32, pad: bool) -> El {
    text(format!("SET · {times} {}", if times == 1 { "TIME" } else { "TIMES" })).key(key).font(type_::SECTION).color(ui::set_color()).pt(if pad {
        8.0
    } else {
        0.0
    })
}

fn item_lines(s: &State, mut list: El, items: &[Item], prefix: &str) -> El {
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Step(st) => list = list.child(step_line(s, format!("{prefix}-{i}"), st, 0.0)),
            // A set done once reads as plain steps; only real repeats get a heading.
            Item::Set { times: 1, steps } => {
                for (j, st) in steps.iter().enumerate() {
                    list = list.child(step_line(s, format!("{prefix}-{i}-{j}"), st, 0.0));
                }
            }
            Item::Set { times, steps } => {
                list = list.child(set_head(format!("{prefix}-set-{i}"), *times, true));
                for (j, st) in steps.iter().enumerate() {
                    list = list.child(step_line(s, format!("{prefix}-{i}-{j}"), st, 16.0));
                }
            }
            Item::Routine { .. } => {}
        }
    }
    list
}

/// A workout's steps and sets, with shared routines filled in under their names.
fn workout_lines(s: &State, w: &Workout) -> El {
    let t = ui::theme();
    let mut list = col().gap(6.0);
    for (i, item) in w.items.iter().enumerate() {
        match item {
            Item::Routine { routine } => {
                let r = s.data.routines.iter().find(|r| r.id == *routine);
                let id = routine.clone();
                list = list.child(
                    row()
                        .key(format!("rt-{i}"))
                        .gap(10.0)
                        .center_y()
                        .pt(if i > 0 { 8.0 } else { 0.0 })
                        .child(
                            text(format!("SHARED ROUTINE · {}", r.map_or(routine.as_str(), |r| r.name.as_str()))).font(type_::SECTION).color(t.text_secondary),
                        )
                        .child(button(format!("rt-open-{i}"), "Open routine ›", Kind::Quiet).h(24.0).px(8.0).help("See and edit this routine").on_press(
                            move |s: &mut State| {
                                s.screen = crate::Screen::Routines;
                                s.routine = Some(id.clone());
                            },
                        )),
                );
                if let Some(r) = r {
                    list = item_lines(s, list, &r.items, &format!("r{i}"));
                }
            }
            other => list = item_lines(s, list, std::slice::from_ref(other), &format!("w{i}")),
        }
    }
    list
}

/// Monday-based week number since 1970, for streaks.
fn week_no(ms: i64) -> i64 {
    // 1 Jan 1970 was a Thursday: shift so weeks start on Monday.
    (ms.div_euclid(86_400_000) + 3).div_euclid(7)
}

/// A number with a caption, for the row at the top of Today.
fn tile(key: &str, value: String, caption: &str, color: rune::Color, fill: Option<f32>) -> El {
    let t = ui::theme();
    let mut c =
        card().key(key.to_string()).w(0.0).grow(1.0).min_w(150.0).gap(6.0).child(label(caption.to_uppercase())).child(text(value).font(ui::BIG).color(color));
    if let Some(f) = fill {
        c = c.child(el().w_full().h(6.0).radius(3.0).fill(t.control_track).child(
            row().w_full().h(6.0).child(el().w(0.0).grow(f.clamp(0.0, 1.0)).h(6.0).radius(3.0).fill(color)).child(el().w(0.0).grow(1.0 - f.clamp(0.0, 1.0))),
        ));
    }
    c
}

pub fn today(s: &State) -> El {
    let mut page = col().key("today").child(heading("Today"));
    // How you've been doing, plan or not.
    let now = crate::data::now_ms();
    let this_week = s.data.history.iter().filter(|r| week_no(r.started) == week_no(now)).count();
    let mut weeks: Vec<i64> = s.data.history.iter().map(|r| week_no(r.started)).collect();
    weeks.dedup();
    // Weeks in a row with a workout, counting this week only once it has one.
    let mut streak = 0;
    let mut wk = if this_week > 0 { week_no(now) } else { week_no(now) - 1 };
    while weeks.contains(&wk) {
        streak += 1;
        wk -= 1;
    }
    let Some(plan) = &s.data.plan else {
        return page
            .child(row().gap(12.0).child(tile("t-week", this_week.to_string(), "This week", ui::accent(), None)).child(tile(
                "t-streak",
                format!("{streak} wk"),
                "Streak",
                ui::warn(),
                None,
            )))
            .child(
                card().gap(10.0).child(h2("No active plan")).child(muted("Pick a plan on the Plans screen, or start any workout ad hoc from Workouts.")).child(
                    row()
                        .gap(8.0)
                        .child(button("go-plans", "See plans", Kind::Primary).on_press(|s: &mut State| s.screen = crate::Screen::Plan))
                        .child(button("go-workouts", "See workouts", Kind::Plain).on_press(|s: &mut State| s.screen = crate::Screen::Workouts)),
                ),
            );
    };
    let sessions = plan.sessions();
    let total = sessions.len();
    let done = s.data.done.len();
    let next = next_session(plan, &s.data.done);
    let plan_week = next.as_ref().map_or(plan.weeks(), |n| n.week);
    let week_total = sessions.iter().filter(|x| x.week == plan_week).count();
    let week_done = sessions.iter().filter(|x| x.week == plan_week && s.data.done.contains(&x.ordinal)).count();
    page = page.child(muted(plan.name.clone())).child(
        row()
            .key("tiles")
            .gap(12.0)
            .flex_wrap()
            .child(tile("t-plan", format!("{done} / {total}"), "Plan sessions", ui::good(), Some(done as f32 / total.max(1) as f32)))
            .child(tile(
                "t-plan-week",
                format!("{week_done} / {week_total}"),
                &format!("Plan week {plan_week}"),
                ui::accent(),
                Some(week_done as f32 / week_total.max(1) as f32),
            ))
            .child(tile("t-week", this_week.to_string(), "Workouts this week", ui::set_color(), None))
            .child(tile("t-streak", format!("{streak} wk"), "Streak", ui::warn(), None).help("Weeks in a row with at least one workout")),
    );
    match next {
        Some(next) => {
            let buttons = row().gap(8.0).child(button("start-next", "Start session", Kind::Primary).on_press(|s: &mut State| s.start_next()));
            let mut chips = row().gap(8.0).center_y().child(label("NEXT SESSION")).child(chip(format!("Week {} of {}", next.week, plan.weeks()), ui::accent()));
            if let Some(st) = s.data.stage(next.workout.stage.as_deref()) {
                chips = chips.child(chip(st.name.clone(), ui::set_color()).help(st.description.clone()));
            }
            if let Some(d) = next.workout.difficulty {
                chips = chips.child(chip(d.label(), difficulty_color(d)));
            }
            let c = card()
                .key("next")
                .gap(12.0)
                .child(chips)
                .child(text(format!("Week {}, {}: {}", next.week, next.day, next.workout.name)).font(ui::BIG).color(ui::theme().text))
                .child(muted(next.focus.to_string()))
                .child(workout_lines(s, next.workout))
                .child(buttons);
            page = page.child(c);
            let after: Vec<_> = sessions.iter().filter(|x| x.ordinal > next.ordinal && !s.data.done.contains(&x.ordinal)).take(3).collect();
            if !after.is_empty() {
                let mut c = card().key("after").gap(6.0).child(label("AFTER THAT"));
                for x in after {
                    let id = x.workout.id.clone();
                    c = c.child(
                        row()
                            .key(format!("after-{}", x.ordinal))
                            .role("button")
                            .label(x.workout.name.clone())
                            .gap(12.0)
                            .h(32.0)
                            .px(8.0)
                            .center_y()
                            .radius(radius::SM)
                            .hover(ui::theme().hover)
                            .child(label(format!("Week {} {}", x.week, x.day)).w(96.0))
                            .child(text(x.workout.name.clone()).font(type_::TITLE).color(ui::theme().text).grow(1.0).w(0.0).truncate())
                            .child(muted(s.data.stage(x.workout.stage.as_deref()).map_or(String::new(), |st| st.name.clone())))
                            .on_press(move |s: &mut State| {
                                s.screen = crate::Screen::Workouts;
                                s.workout = Some(id.clone());
                            }),
                    );
                }
                page = page.child(c);
            }
        }
        None => {
            page = page.child(
                card()
                    .child(h2("Plan complete"))
                    .child(muted("Every session in this plan is done. Pick another on the Plans screen, or start any workout ad hoc.")),
            )
        }
    }
    if let Some(last) = s.data.history.first() {
        let mut c = card()
            .key("last")
            .gap(8.0)
            .child(row().gap(8.0).center_y().child(label("LAST WORKOUT")).child(rune::spacer()).child(label(ago(last.started))))
            .child(body(last.name.clone()))
            .child(muted(format!("{} sets, {} reps{}", last.sets, last.reps, last.effort.map(|e| format!(", effort {e}/10")).unwrap_or_default())));
        let sets = s.data.run_sets.get(&last.id).map(Vec::as_slice).unwrap_or_default();
        let mut order: Vec<&str> = Vec::new();
        for x in sets {
            if !order.contains(&x.exercise.as_str()) {
                order.push(&x.exercise);
            }
        }
        for ex in order {
            let mine: Vec<_> = sets.iter().filter(|x| x.exercise == ex).cloned().collect();
            let before = s.data.exercise_runs(ex).into_iter().find(|r| r.run != last.id);
            c = c.child(exercise_result(format!("last-{ex}"), &s.data.exercise_name(ex), &mine, before.as_ref()));
        }
        page = page.child(c);
    }
    page
}

/// The search box above a table; it filters as you type.
fn search(placeholder: &str, s: &State) -> El {
    let t = ui::theme();
    row()
        .key("search")
        .h(40.0)
        .px(12.0)
        .gap(8.0)
        .radius(radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .center_y()
        .child(text("⌕").font(type_::TITLE).color(t.text_secondary))
        .child(
            text_input(&s.filter, type_::BODY)
                .key("search-input")
                .label(placeholder.to_string())
                .placeholder(placeholder.to_string(), t.text_secondary)
                .color(t.text)
                .autofocus()
                .grow(1.0)
                .on_edit(|s: &mut State| &mut s.filter),
        )
        .child(if s.filter.text.is_empty() {
            el()
        } else {
            button("search-clear", "Clear", Kind::Quiet).h(28.0).on_press(|s: &mut State| s.filter = rune::TextEdit::new(""))
        })
}

/// True when every word typed appears in one of `fields`.
pub fn matches(q: &str, fields: &[&str]) -> bool {
    let hay: String = fields.join(" ").to_lowercase();
    q.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

/// "34 workouts", "4 of 34 workouts"; `noun` is singular, `note` follows it.
fn count_line(shown: usize, total: usize, noun: &str, note: &str) -> El {
    let noun = if total == 1 { noun.to_string() } else { format!("{noun}s") };
    label(if shown == total { format!("{total} {noun}{note}") } else { format!("{shown} of {total} {noun}{note}") })
}

fn back(key: &str, title: &str, f: fn(&mut State)) -> El {
    button(key.to_string(), format!("‹ {title}"), Kind::Quiet).on_press(f)
}

// ---- Plans ----

pub fn plan(s: &State) -> El {
    if let Some(p) = s.plan_view.as_ref().and_then(|id| s.data.all_plans.iter().find(|p| &p.id == id)) {
        return plan_detail(s, p);
    }
    let mut page = col().key("plans").child(
        row()
            .center_y()
            .gap(12.0)
            .child(heading("Plans").grow(1.0))
            .child(button("new-plan", "New plan", Kind::Primary).on_press(|s: &mut State| s.editor = Some(editors::new_plan()))),
    );
    if s.data.all_plans.is_empty() {
        return page.child(empty(
            "empty-plans",
            "No plans yet",
            "A plan schedules workouts across weeks and training days. Make one, or import a plan file in Settings.",
            "Create your first plan",
            |s| s.editor = Some(editors::new_plan()),
        ));
    }
    page = page.child(search("Search plans by name, description, focus or workout", s));
    let q = s.filter.text.trim();
    const COLS: &[ui::Column] =
        &[("Plan", None), ("Weeks", Some(70.0)), ("Days", Some(150.0)), ("Sessions", Some(80.0)), ("Progress", Some(110.0)), ("", Some(70.0))];
    let mut rows = Vec::new();
    for p in &s.data.all_plans {
        let focus: Vec<&str> = p.weeks.iter().map(|w| w.focus.as_str()).collect();
        let names: Vec<&str> = p.workouts.iter().map(|w| w.name.as_str()).collect();
        if !matches(q, &[&p.name, &p.description, &focus.join(" "), &names.join(" ")]) {
            continue;
        }
        let active = s.data.plan.as_ref().is_some_and(|a| a.id == p.id);
        let total = p.sessions().len();
        let id = p.id.clone();
        rows.push(
            ui::table_row(
                format!("plan-{}", p.id),
                p.name.clone(),
                COLS,
                vec![
                    col().child(text(p.name.clone()).font(type_::TITLE).color(ui::theme().text).truncate()).child(ui::cell_dim(p.description.clone())),
                    ui::cell(p.weeks().to_string()),
                    ui::cell_dim(p.columns().join(" ")),
                    ui::cell(total.to_string()),
                    ui::cell_dim(if active { format!("{} of {total} done", s.data.done.len()) } else { String::new() }),
                    if active { chip("Active", ui::good()) } else { el() },
                ],
            )
            .on_press(move |s: &mut State| s.plan_view = Some(id.clone())),
        );
    }
    page = page.child(count_line(rows.len(), s.data.all_plans.len(), "plan", ""));
    if rows.is_empty() {
        return page.child(muted("No plans match your search."));
    }
    page.child(ui::table("plans-table", COLS, rows))
}

/// What a plan is: its description and notes, the stages it moves through, its difficulty,
/// the workouts it uses, and how far along it is.
fn plan_about(s: &State, plan: &Plan, active: bool) -> El {
    let t = ui::theme();
    let mut c = card().key("plan-about").gap(10.0).child(h2("About this plan"));
    if !plan.description.is_empty() {
        c = c.child(body(plan.description.clone()));
    }
    if !plan.notes.is_empty() {
        c = c.child(muted(plan.notes.clone()));
    }
    let sessions = plan.sessions();
    // The stages in the order the plan reaches them, with the weeks each covers.
    let mut stages: Vec<(String, u32, u32)> = Vec::new();
    for x in &sessions {
        let Some(st) = s.data.stage(x.workout.stage.as_deref()) else { continue };
        match stages.iter_mut().find(|(id, ..)| *id == st.id) {
            Some((_, _, to)) => *to = (*to).max(x.week),
            None => stages.push((st.id.clone(), x.week, x.week)),
        }
    }
    if !stages.is_empty() {
        let mut r = row().gap(8.0).flex_wrap().center_y().child(label("STAGES").w(90.0));
        for (id, from, to) in &stages {
            let st = s.data.stage(Some(id)).expect("listed above");
            let weeks = if from == to { format!("wk {from}") } else { format!("wk {from}–{to}") };
            r = r.child(chip(format!("{} · {weeks}", st.name), ui::set_color()).help(st.description.clone()));
        }
        c = c.child(r);
    }
    let mut diffs: Vec<dekiru_core::model::Difficulty> = plan.workouts.iter().filter_map(|w| w.difficulty).collect();
    diffs.sort();
    diffs.dedup();
    if !diffs.is_empty() {
        let mut r = row().gap(8.0).center_y().child(label("DIFFICULTY").w(90.0));
        for d in diffs {
            r = r.child(chip(d.label(), difficulty_color(d)));
        }
        c = c.child(r);
    }
    let per_week = (sessions.len() as f32 / plan.weeks().max(1) as f32).round();
    let mut facts =
        vec![format!("{} weeks", plan.weeks()), format!("{} sessions, about {per_week} a week", sessions.len()), format!("{} workouts", plan.workouts.len())];
    if active {
        let done = s.data.done.len();
        facts.push(format!("{done} done, {} to go", sessions.len().saturating_sub(done)));
    }
    c.child(text(facts.join(" · ")).font(type_::BODY).color(t.text_secondary))
}

fn plan_detail(s: &State, plan: &Plan) -> El {
    let t = ui::theme();
    let active = s.data.plan.as_ref().is_some_and(|a| a.id == plan.id);
    let (id, id2, p) = (plan.id.clone(), plan.id.clone(), plan.clone());
    let mut actions = row().gap(8.0).center_y().child(back("back", "Plans", |s| s.plan_view = None)).child(rune::spacer());
    if !active {
        actions = actions.child(button("activate", "Make active", Kind::Plain).on_press(move |s: &mut State| {
            s.data.store.set_active_plan(&id).ok();
            s.data.refresh();
            s.toast("Plan is now active");
        }));
    }
    actions = actions
        .child(button("export", "Export", Kind::Quiet).on_press(move |s: &mut State, tx: &mut rune::Tx| files::export_plan(s, tx, &id2)))
        .child(button("edit", "Edit", Kind::Primary).on_press(move |s: &mut State| s.editor = Some(editors::edit_plan(&p))));
    let mut page = col()
        .key(format!("plan-view-{}", plan.id))
        .child(actions)
        .child(row().gap(12.0).center_y().child(heading(plan.name.clone())).child(if active { chip("Active", ui::good()) } else { el() }))
        .child(muted(format!(
            "{} weeks · {} sessions{}",
            plan.weeks(),
            plan.sessions().len(),
            if active { format!(" · {} done", s.data.done.len()) } else { String::new() }
        )));
    page = page.child(plan_about(s, plan, active));
    let done: &[u32] = if active { &s.data.done } else { &[] };
    let next = if active { next_session(plan, done).map(|n| n.ordinal) } else { None };
    let sessions = plan.sessions();
    let days = plan.columns();
    let mut head = row().key("head").gap(8.0).px(16.0).h(36.0).center_y().child(label("WEEK").w(52.0)).child(label("FOCUS").w(240.0));
    for d in &days {
        head = head.child(label(d.to_uppercase()).grow(1.0).min_w(0.0));
    }
    let mut grid = col().key("plan-grid").radius(radius::LG).fill(t.card).border(1.0, t.card_border).clip_rounded(radius::LG).child(head);
    for (wi, wk) in plan.weeks.iter().enumerate() {
        let mut r = row()
            .key(format!("week-{}", wi + 1))
            .gap(8.0)
            .px(16.0)
            .py(8.0)
            .center_y()
            .child(text(format!("{}", wi + 1)).font(type_::TITLE).color(t.text).w(52.0))
            .child(text(wk.focus.clone()).font(type_::BODY).color(t.text_secondary).w(240.0).wrap());
        for d in &days {
            let cell = match sessions.iter().find(|x| x.week as usize == wi + 1 && x.day == *d) {
                None => el().grow(1.0).min_w(0.0).child(ui::cell_dim("Rest")),
                Some(ps) => {
                    let (fill, mark) = if done.contains(&ps.ordinal) {
                        (ui::good().alpha(0.14), Some(chip("Done", ui::good())))
                    } else if Some(ps.ordinal) == next {
                        (ui::warn().alpha(0.14), Some(chip("Next", ui::warn())))
                    } else {
                        (rune::Color::TRANSPARENT, None)
                    };
                    let wid = ps.workout.id.clone();
                    col()
                        .key(format!("s-{}", ps.ordinal))
                        .role("button")
                        .label(format!("Week {} {}: {}", wi + 1, d, ps.workout.name))
                        .focusable(true)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .padding(8.0)
                        .radius(radius::MD)
                        .fill(fill)
                        .hover(t.hover)
                        .child(text(ps.workout.name.clone()).font(type_::TITLE).color(t.text).truncate())
                        .child(mark.unwrap_or_else(el))
                        .on_press(move |s: &mut State| {
                            s.screen = crate::Screen::Workouts;
                            s.filter = rune::TextEdit::new("");
                            s.workout = Some(wid.clone());
                        })
                }
            };
            r = r.child(cell);
        }
        grid = grid.child(el().h(1.0).w_full().fill(t.card_border)).child(r);
    }
    page.child(grid).child(muted("Click a workout to see it."))
}

// ---- Workouts ----

/// Exercise steps done, counting each set's rounds (warm-up, cool-down and rests aside).
fn main_sets(w: &Workout) -> u32 {
    w.items.iter().map(|i| i.times() * i.steps().iter().filter(|st| st.kind == StepKind::Exercise).count() as u32).sum()
}

fn main_exercises(s: &State, w: &Workout) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for st in w.steps().filter(|st| st.kind == StepKind::Exercise) {
        let n = s.data.exercise_name(st.exercise.as_deref().unwrap_or_default());
        if !names.contains(&n) {
            names.push(n);
        }
    }
    names
}

/// "Warm-up · Exercise · Cool-down": the kinds of step a workout has, routines filled in.
fn kinds(s: &State, w: &Workout) -> String {
    let w = s.data.resolve(w);
    let have: Vec<&str> = StepKind::ALL.iter().filter(|k| **k != StepKind::Rest && w.steps().any(|st| st.kind == **k)).map(|k| k.label()).collect();
    have.join(" · ")
}

/// Where a workout is scheduled: (plan name, sessions).
fn scheduled<'a>(s: &'a State, id: &str) -> Vec<(&'a dekiru_core::model::Plan, Vec<dekiru_core::model::PlanSession<'a>>)> {
    s.data.all_plans.iter().map(|p| (p, p.sessions().into_iter().filter(|x| x.workout.id == id).collect::<Vec<_>>())).filter(|(_, v)| !v.is_empty()).collect()
}

pub fn workouts(s: &State) -> El {
    if let Some(w) = s.workout.as_ref().and_then(|id| s.data.workouts.iter().find(|w| &w.id == id)) {
        return workout_detail(s, w);
    }
    let mut page = col().key("workouts").child(
        row()
            .center_y()
            .gap(12.0)
            .child(heading("Workouts").grow(1.0))
            .child(button("new-workout", "New workout", Kind::Primary).on_press(|s: &mut State| s.editor = Some(editors::new_workout(&s.data.routines)))),
    );
    page = page.child(search("Search workouts by name or exercise", s)).child(workout_filters(s));
    let q = s.filter.text.trim();
    const COLS: &[ui::Column] = &[("Workout", None), ("Stage", Some(110.0)), ("Difficulty", Some(110.0)), ("Sets", Some(60.0)), ("Planned", Some(90.0))];
    let mut rows = Vec::new();
    let mut list: Vec<&Workout> = s.data.workouts.iter().collect();
    // In cycle order: by stage, then name.
    list.sort_by(|a, b| s.data.stage_pos(a.stage.as_deref()).cmp(&s.data.stage_pos(b.stage.as_deref())).then_with(|| a.name.cmp(&b.name)));
    for w in list {
        let ex = main_exercises(s, w);
        let stage = s.data.stage(w.stage.as_deref());
        if !matches(q, &[&w.name, &ex.join(" "), stage.map_or("", |x| x.name.as_str())]) {
            continue;
        }
        if !s.stage_filter.is_empty() && !w.stage.as_ref().is_some_and(|x| s.stage_filter.contains(x)) {
            continue;
        }
        if !s.difficulty_filter.is_empty() && !w.difficulty.is_some_and(|d| s.difficulty_filter.contains(&d)) {
            continue;
        }
        let planned: usize = scheduled(s, &w.id).iter().map(|(_, v)| v.len()).sum();
        let id = w.id.clone();
        rows.push(
            ui::table_row(
                format!("workout-{}", w.id),
                w.name.clone(),
                COLS,
                vec![
                    col().child(text(w.name.clone()).font(type_::TITLE).color(ui::theme().text).truncate()).child(ui::cell_dim(ex.join(", "))),
                    stage.map_or_else(|| ui::cell_dim("–"), |x| ui::cell(x.name.clone()).help(x.description.clone())),
                    w.difficulty.map_or_else(|| ui::cell_dim("–"), |d| row().child(ui::chip(d.label(), difficulty_color(d)))),
                    ui::cell(main_sets(&s.data.resolve(w)).to_string()),
                    ui::cell_dim(match planned {
                        0 => "Not planned".to_string(),
                        1 => "1 session".to_string(),
                        n => format!("{n} sessions"),
                    }),
                ],
            )
            .on_press(move |s: &mut State| s.workout = Some(id.clone())),
        );
    }
    page = page.child(count_line(rows.len(), s.data.workouts.len(), "workout", ""));
    if s.data.workouts.is_empty() {
        return page.child(empty(
            "empty-workouts",
            "No workouts yet",
            "A workout is a list of steps and sets. Build one, or import a plan in Settings.",
            "Create your first workout",
            |s| s.editor = Some(editors::new_workout(&s.data.routines)),
        ));
    }
    if rows.is_empty() {
        return page.child(muted("No workouts match your search and filters."));
    }
    page.child(ui::table("workouts-table", COLS, rows))
}

pub fn difficulty_color(d: dekiru_core::model::Difficulty) -> rune::Color {
    match d {
        dekiru_core::model::Difficulty::Beginner => ui::good(),
        dekiru_core::model::Difficulty::Intermediate => ui::warn(),
        dekiru_core::model::Difficulty::Advanced => rune::Color::srgb(0xFF6B6B),
    }
}

/// Stage and difficulty filters: pick one or more of each; none picked shows all.
fn workout_filters(s: &State) -> El {
    let mut stages = row().key("stage-filter").gap(6.0).center_y().flex_wrap().child(label("Stage".to_string()).w(76.0));
    for st in &s.data.stages {
        let id = st.id.clone();
        let on = s.stage_filter.contains(&st.id);
        stages = stages.child(editors::tag(format!("fs-{}", st.id), st.name.clone(), on).help(st.description.clone()).on_press(move |s: &mut State| {
            match s.stage_filter.iter().position(|x| *x == id) {
                Some(i) => {
                    s.stage_filter.remove(i);
                }
                None => s.stage_filter.push(id.clone()),
            }
        }));
    }
    let mut diffs = row().key("difficulty-filter").gap(6.0).center_y().child(label("Difficulty".to_string()).w(76.0));
    for d in dekiru_core::model::Difficulty::ALL {
        let on = s.difficulty_filter.contains(&d);
        diffs = diffs.child(editors::tag(format!("fd-{}", d.label()), d.label().into(), on).on_press(move |s: &mut State| {
            match s.difficulty_filter.iter().position(|x| *x == d) {
                Some(i) => {
                    s.difficulty_filter.remove(i);
                }
                None => s.difficulty_filter.push(d),
            }
        }));
    }
    if !s.stage_filter.is_empty() || !s.difficulty_filter.is_empty() {
        diffs = diffs.child(button("filters-clear", "Clear filters", Kind::Quiet).h(26.0).px(8.0).on_press(|s: &mut State| {
            s.stage_filter.clear();
            s.difficulty_filter.clear();
        }));
    }
    col().key("filters").gap(8.0).child(stages).child(diffs)
}

fn workout_detail(s: &State, w: &Workout) -> El {
    let (w1, w2, id) = (w.clone(), w.clone(), w.id.clone());
    let mut page = col()
        .key(format!("workout-view-{}", w.id))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(back("back", "Workouts", |s| s.workout = None))
                .child(rune::spacer())
                .child(button("dup", "Duplicate", Kind::Quiet).on_press(move |s: &mut State| s.editor = Some(editors::edit_workout(&w2, true))))
                .child(button("edit", "Edit", Kind::Plain).on_press(move |s: &mut State| s.editor = Some(editors::edit_workout(&w1, false))))
                .child(button("adhoc", "Start ad hoc", Kind::Primary).on_press(move |s: &mut State| s.start_adhoc(&id))),
        )
        .child(heading(w.name.clone()))
        .child(muted(format!("{} · {} exercise sets · starting it here is ad hoc and never moves the plan", kinds(s, w), main_sets(&s.data.resolve(w)))));
    let stage = s.data.stage(w.stage.as_deref());
    if stage.is_some() || w.difficulty.is_some() {
        let mut r = row().key("stage-line").gap(10.0).center_y();
        if let Some(st) = stage {
            r = r.child(ui::chip(st.name.clone(), ui::set_color())).child(muted(st.description.clone()).grow(1.0).min_w(0.0));
        }
        if let Some(d) = w.difficulty {
            r = r.child(ui::chip(d.label(), difficulty_color(d)));
        }
        page = page.child(r);
    }
    if !w.description.is_empty() {
        page = page.child(body(w.description.clone()));
    }
    page = page.child(card().key("lines").child(workout_lines(s, w)));
    let plans = scheduled(s, &w.id);
    let mut c = card().key("planned").child(h2("In plans"));
    if plans.is_empty() {
        c = c.child(muted("Not in any plan."));
    }
    for (p, list) in plans {
        let when: Vec<String> = list.iter().map(|x| format!("Week {} {}", x.week, x.day)).collect();
        let pid = p.id.clone();
        c = c.child(
            row()
                .key(format!("in-{}", p.id))
                .gap(12.0)
                .center_y()
                .child(button(format!("open-{}", p.id), p.name.clone(), Kind::Plain).on_press(move |s: &mut State| {
                    s.screen = crate::Screen::Plan;
                    s.filter = rune::TextEdit::new("");
                    s.plan_view = Some(pid.clone());
                }))
                .child(text(when.join(", ")).font(type_::BODY).color(ui::theme().text_secondary).grow(1.0).min_w(0.0).wrap()),
        );
    }
    page.child(c)
}

// ---- Routines ----

/// The Routines screen: a routine's page, or the table of them.
pub fn routines(s: &State) -> El {
    if let Some(r) = s.routine.as_ref().and_then(|id| s.data.routines.iter().find(|r| &r.id == id)) {
        return routine_detail(s, r);
    }
    let mut page = col().key("routines").child(
        row()
            .center_y()
            .gap(12.0)
            .child(heading("Routines").grow(1.0))
            .child(button("new-routine", "New routine", Kind::Primary).on_press(|s: &mut State| s.editor = Some(editors::new_routine()))),
    );
    page = page.child(muted("A routine is steps saved once and shared, such as a standard warm-up. Change it here and every workout using it changes."));
    if s.data.routines.is_empty() {
        return page.child(empty(
            "empty-routines",
            "No routines yet",
            "Save a warm-up or cool-down once, then add it to any workout.",
            "Create your first routine",
            |s| s.editor = Some(editors::new_routine()),
        ));
    }
    page = page.child(search("Search routines by name or exercise", s));
    let q = s.filter.text.trim();
    const COLS: &[ui::Column] = &[("Routine", None), ("Steps", Some(110.0)), ("Exercises", Some(90.0)), ("Used by", Some(120.0))];
    let mut rows = Vec::new();
    for r in &s.data.routines {
        let names: Vec<String> = r.items.iter().flat_map(Item::steps).filter_map(|st| st.exercise.as_deref()).map(|e| s.data.exercise_name(e)).collect();
        let kind = editors::routine_kind(r).map_or("Mixed", |k| k.label());
        if !matches(q, &[&r.name, kind, &names.join(" ")]) {
            continue;
        }
        let used = s.data.workouts.iter().filter(|w| w.routines().any(|x| x == r.id)).count();
        let rr = r.clone();
        rows.push(
            ui::table_row(
                format!("routine-{}", r.id),
                r.name.clone(),
                COLS,
                vec![
                    col().child(text(r.name.clone()).font(type_::TITLE).color(ui::theme().text).truncate()).child(ui::cell_dim(names.join(", "))),
                    ui::cell(kind),
                    ui::cell(names.len().to_string()),
                    ui::cell_dim(match used {
                        0 => "Not used".to_string(),
                        1 => "1 workout".to_string(),
                        n => format!("{n} workouts"),
                    }),
                ],
            )
            .on_press(move |s: &mut State| s.routine = Some(rr.id.clone())),
        );
    }
    page = page.child(count_line(rows.len(), s.data.routines.len(), "routine", " · click one to see it"));
    if rows.is_empty() {
        return page.child(muted(if s.data.routines.is_empty() { "No routines yet." } else { "No routines match your search." }));
    }
    page.child(ui::table("routines-table", COLS, rows))
}

/// A routine, as a workout is shown: its steps, and the workouts that use it.
fn routine_detail(s: &State, r: &dekiru_core::model::Routine) -> El {
    let (r1, r2) = (r.clone(), r.clone());
    let users: Vec<&Workout> = s.data.workouts.iter().filter(|w| w.routines().any(|x| x == r.id)).collect();
    let steps: u32 = r.items.iter().map(|i| i.times() * i.steps().iter().filter(|st| st.kind != StepKind::Rest).count() as u32).sum();
    let kind = editors::routine_kind(r).map_or("Mixed", |k| k.label());
    let page = col()
        .key(format!("routine-view-{}", r.id))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(back("back", "Routines", |s| s.routine = None))
                .child(rune::spacer())
                .child(button("dup", "Duplicate", Kind::Quiet).on_press(move |s: &mut State| s.editor = Some(editors::edit_routine(&r2, true))))
                .child(button("edit", "Edit", Kind::Primary).on_press(move |s: &mut State| s.editor = Some(editors::edit_routine(&r1, false)))),
        )
        .child(heading(r.name.clone()))
        .child(muted(format!(
            "Shared routine · {kind} · {steps} steps · used by {} · changing it changes every workout that uses it",
            match users.len() {
                1 => "1 workout".to_string(),
                n => format!("{n} workouts"),
            }
        )))
        .child(card().key("lines").child(item_lines(s, col().gap(6.0), &r.items, "r")));
    let mut c = card().key("used-by").gap(8.0).child(h2("Used by"));
    if users.is_empty() {
        c = c.child(muted("No workout uses this routine yet. Add it from a workout's editor with + Add shared routine."));
    }
    let mut list = row().gap(6.0).flex_wrap();
    for w in users {
        let id = w.id.clone();
        list = list.child(button(format!("user-{}", w.id), w.name.clone(), Kind::Plain).on_press(move |s: &mut State| {
            s.screen = crate::Screen::Workouts;
            s.routine = None;
            s.workout = Some(id.clone());
        }));
    }
    page.child(c.child(list))
}

// ---- Exercises ----

pub fn exercises(s: &State) -> El {
    if let Some(e) = s.exercise_view.as_ref().and_then(|id| s.data.exercise(id)) {
        return exercise_detail(s, e);
    }
    let mut page = col().key("exercises").child(
        row()
            .center_y()
            .gap(12.0)
            .child(heading("Exercises").grow(1.0))
            .child(button("add-exercise", "New exercise", Kind::Primary).on_press(|s: &mut State| s.editor = Some(editors::new_exercise()))),
    );
    page = page.child(equipment_card(s));
    page = page.child(search("Search exercises by name, muscle or equipment", s));
    let q = s.filter.text.trim();
    const COLS: &[ui::Column] = &[("Exercise", None), ("Equipment", Some(120.0)), ("Muscles", Some(210.0)), ("Side", Some(70.0)), ("Media", Some(64.0))];
    let mut rows = Vec::new();
    for entry in &s.data.library {
        let e = &entry.exercise;
        let equip = s.data.equipment_name(e.equipment.as_deref());
        if !matches(q, &[&e.name, &e.cue, &e.muscles.join(" "), &equip]) {
            continue;
        }
        let media = if !e.media.video.is_empty() {
            chip("Video", ui::good())
        } else if e.media.image.is_some() {
            chip("Image", ui::accent())
        } else {
            chip("Text", ui::theme().text_secondary)
        };
        let ex = e.clone();
        rows.push(
            ui::table_row(
                format!("ex-{}", e.id),
                e.name.clone(),
                COLS,
                vec![
                    col()
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(text(e.name.clone()).font(type_::TITLE).color(ui::theme().text).truncate())
                                .child(if entry.source == Source::Custom { chip("Yours", ui::accent()) } else { el() }),
                        )
                        .child(ui::cell_dim(e.cue.clone())),
                    ui::cell(equip),
                    ui::cell_dim(e.muscles.join(", ")),
                    ui::cell_dim(if e.per_side { "Per side" } else { "" }),
                    media,
                ],
            )
            .on_press(move |s: &mut State| s.exercise_view = Some(ex.id.clone())),
        );
    }
    page = page.child(count_line(rows.len(), s.data.library.len(), "exercise", " · click one to see its progress"));
    if rows.is_empty() {
        return page.child(muted("No exercises match your search."));
    }
    page.child(ui::table("exercises-table", COLS, rows))
}

fn equipment_card(s: &State) -> El {
    let mut list = row().gap(8.0).flex_wrap().center_y();
    for q in &s.data.equipment {
        let used = s.data.library.iter().filter(|e| e.exercise.equipment.as_deref() == Some(q.id.as_str())).count();
        let (id, name, id2) = (q.id.clone(), q.name.clone(), q.id.clone());
        list = list.child(
            row()
                .key(format!("equip-{}", q.id))
                .gap(2.0)
                .center_y()
                .child(
                    button(
                        format!("equip-name-{}", q.id),
                        format!("{} · {used}", q.name),
                        if s.equip_editing.as_deref() == Some(&q.id) { Kind::Primary } else { Kind::Plain },
                    )
                    .on_press(move |s: &mut State| {
                        s.equip_editing = Some(id.clone());
                        s.equip_input = rune::TextEdit::new(name.clone());
                    }),
                )
                .child(confirm_delete(s, &format!("equip-del-{}", q.id), &q.name, "✕ Delete", move |s: &mut State| {
                    match s.data.store.delete_equipment(&id2) {
                        Ok(()) => s.data.refresh(),
                        Err(e) => s.toast(format!("Can't delete: {e}")),
                    }
                })),
        );
    }
    let renaming = s.equip_editing.is_some();
    card()
        .key("equipment")
        .gap(10.0)
        .child(h2("Equipment"))
        .child(muted("What exercises are done with. Exercises with no equipment are bodyweight. Kettlebell exercises get bell weights in workouts. Click one to rename it."))
        .child(list)
        .child(
            row()
                .gap(8.0)
                .items_end()
                .child(field("equip-input", if renaming { "Rename to" } else { "New equipment" }, &s.equip_input, |s: &mut State| &mut s.equip_input).w(260.0))
                .child(button("equip-save", if renaming { "Rename" } else { "Add" }, Kind::Primary).on_press(|s: &mut State| {
                    let name = s.equip_input.text.trim().to_string();
                    if name.is_empty() {
                        return s.toast("Type a name, such as Dumbbell");
                    }
                    let id = s.equip_editing.clone().unwrap_or_else(|| editors::slug(&name));
                    match s.data.store.save_equipment(&dekiru_core::model::Equipment { id, name }) {
                        Ok(()) => {
                            s.equip_input = rune::TextEdit::new("");
                            s.equip_editing = None;
                            s.data.refresh();
                        }
                        Err(e) => s.toast(e.to_string()),
                    }
                }))
                .child(if renaming {
                    button("equip-cancel", "Cancel", Kind::Quiet).on_press(|s: &mut State| {
                        s.equip_editing = None;
                        s.equip_input = rune::TextEdit::new("");
                    })
                } else {
                    el()
                }),
        )
}

pub fn field(key: &str, title: &str, edit: &rune::TextEdit, lens: fn(&mut State) -> &mut rune::TextEdit) -> El {
    let t = ui::theme();
    col().key(format!("field-{key}")).gap(4.0).child(label(title.to_string())).child(
        el().h(34.0)
            .px(10.0)
            .radius(radius::MD)
            .fill(t.bg)
            .border(1.0, t.card_border)
            .center_y()
            .child(text_input(edit, type_::BODY).key(key.to_string()).label(title.to_string()).color(t.text).w_full().on_edit(lens)),
    )
}

pub fn history(s: &State) -> El {
    let mut page = col().key("history").child(heading("History"));
    if s.data.history.is_empty() {
        return page.child(muted("No workouts yet. Finished sessions appear here, planned and ad hoc."));
    }
    page = page.child(search("Search history by workout or exercise", s));
    let q = s.filter.text.trim();
    let mut shown = 0;
    for (i, r) in s.data.history.iter().enumerate() {
        let sets = s.data.run_sets.get(&r.id).map(Vec::as_slice).unwrap_or_default();
        let mut order: Vec<&str> = Vec::new();
        for set in sets {
            if !order.contains(&set.exercise.as_str()) {
                order.push(&set.exercise);
            }
        }
        let names: Vec<String> = order.iter().map(|e| s.data.exercise_name(e)).collect();
        if !matches(q, &[&r.name, &names.join(" ")]) {
            continue;
        }
        shown += 1;
        let mut c = card()
            .key(format!("run-{}", r.id))
            .gap(8.0)
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(text(r.name.clone()).font(type_::TITLE).color(ui::theme().text).grow(1.0).w(0.0).truncate())
                    .child(if r.adhoc { chip("Ad hoc", ui::theme().text_secondary) } else { chip("Planned", ui::accent()) })
                    .child(label(format!("{} · {}", date_text(r.started), ago(r.started)))),
            )
            .child(muted(format!(
                "{} sets, {} reps{}{}",
                r.sets,
                r.reps,
                r.effort.map(|e| format!(" · effort {e}/10")).unwrap_or_default(),
                r.ended.map(|e| format!(" · {} min", (e - r.started) / 60_000)).unwrap_or_default()
            )));
        for (ex, name) in order.iter().zip(&names) {
            let mine: Vec<_> = sets.iter().filter(|x| x.exercise == *ex).cloned().collect();
            // The same exercise in the next older run, to compare against.
            let before = s.data.history[i + 1..].iter().find_map(|o| {
                let os: Vec<_> = s.data.run_sets.get(&o.id)?.iter().filter(|x| x.exercise == *ex).cloned().collect();
                (!os.is_empty()).then(|| dekiru_store::ExerciseRun { run: o.id.clone(), name: o.name.clone(), started: o.started, sets: os })
            });
            let id = ex.to_string();
            c = c.child(
                exercise_result(format!("res-{}-{ex}", r.id), name, &mine, before.as_ref())
                    .role("button")
                    .label(format!("{name}: see progress"))
                    .help("See this exercise's progress")
                    .hover(ui::theme().hover)
                    .radius(radius::SM)
                    .on_press(move |s: &mut State| open_exercise(s, &id)),
            );
        }
        page = page.child(c);
    }
    if shown == 0 {
        page = page.child(muted("No workouts match your search."));
    }
    page
}

/// A Delete button that asks first: pressed once it becomes "Delete X? [Delete] [Keep]".
/// `key` must be unique on screen; `what` names the thing, such as "this workout".
pub fn confirm_delete(s: &State, key: &str, what: &str, label_text: &str, action: impl Fn(&mut State) + 'static) -> El {
    if s.armed.as_deref() == Some(key) {
        return row()
            .key(format!("{key}-confirm"))
            .gap(6.0)
            .center_y()
            .child(label(format!("Delete {what}? This can't be undone.")))
            .child(button(format!("{key}-yes"), "Delete", Kind::Danger).on_press(move |s: &mut State| {
                s.armed = None;
                action(s);
            }))
            .child(button(format!("{key}-no"), "Keep", Kind::Plain).on_press(|s: &mut State| s.armed = None));
    }
    let k = key.to_string();
    button(key.to_string(), label_text.to_string(), Kind::Quiet).help(format!("Delete {what}")).on_press(move |s: &mut State| s.armed = Some(k.clone()))
}

/// Shows an exercise's page, with its progress, on the Exercises screen.
pub fn open_exercise(s: &mut State, id: &str) {
    s.screen = crate::Screen::Exercises;
    s.filter = rune::TextEdit::new("");
    s.exercise_view = Some(id.to_string());
}

/// A small bar chart: one bar per value, oldest on the left, each with a tooltip.
fn bars(key: &str, title: &str, values: &[(f32, String)], color: rune::Color) -> El {
    let t = ui::theme();
    let max = values.iter().map(|v| v.0).fold(0.0f32, f32::max).max(1.0);
    const H: f32 = 96.0;
    let mut chart = row().key(format!("{key}-bars")).h(H).gap(4.0).w_full();
    for (i, (v, tip)) in values.iter().enumerate() {
        let h = (H * v / max).max(3.0);
        chart = chart.child(
            col()
                .key(format!("{key}-{i}"))
                .w(0.0)
                .grow(1.0)
                .min_w(6.0)
                .h(H)
                .help(tip.clone())
                .child(rune::spacer())
                .child(el().w_full().h(h).radius(3.0).fill(color.alpha(if i + 1 == values.len() { 1.0 } else { 0.55 }))),
        );
    }
    col()
        .key(key.to_string())
        .gap(6.0)
        .w(0.0)
        .grow(1.0)
        .min_w(200.0)
        .child(row().center_y().child(label(title.to_uppercase())).child(rune::spacer()).child(label(values.last().map_or(String::new(), |v| v.1.clone()))))
        .child(chart)
        .child(el().h(1.0).w_full().fill(t.card_border))
}

/// An exercise: what it is, how it has gone over time, and the workouts that use it.
fn exercise_detail(s: &State, e: &dekiru_core::model::Exercise) -> El {
    let ex = e.clone();
    let mut page = col()
        .key(format!("exercise-view-{}", e.id))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(back("back", "Exercises", |s| s.exercise_view = None))
                .child(rune::spacer())
                .child(button("edit", "Edit", Kind::Primary).on_press(move |s: &mut State| s.editor = Some(editors::edit_exercise(&ex)))),
        )
        .child(heading(e.name.clone()));
    let facts: Vec<String> =
        [s.data.equipment_name(e.equipment.as_deref()), e.muscles.join(", "), if e.per_side { "Per side".to_string() } else { String::new() }]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect();
    page = page.child(muted(facts.join(" · ")));
    if !e.cue.is_empty() {
        page = page.child(body(e.cue.clone()));
    }
    let runs = s.data.exercise_runs(&e.id);
    let mut prog = card().key("progress").gap(14.0).child(h2("Progress"));
    if runs.is_empty() {
        prog = prog.child(muted("Not done yet. After a workout with this exercise, its bells and reps show here."));
    } else {
        let recent: Vec<&dekiru_store::ExerciseRun> = runs.iter().take(20).rev().collect();
        let best = runs.iter().filter_map(|r| r.top_kg()).max();
        let most = runs.iter().map(|r| r.reps()).max().unwrap_or(0);
        prog = prog.child(muted(format!(
            "{} session{} · heaviest bell {} · most reps in a session {most}",
            runs.len(),
            if runs.len() == 1 { "" } else { "s" },
            best.map_or("none logged".into(), |k| format!("{k} kg")),
        )));
        let mut charts = row().gap(20.0).flex_wrap().w_full();
        if best.is_some() {
            let kg: Vec<(f32, String)> =
                recent.iter().map(|r| (r.top_kg().unwrap_or(0) as f32, format!("{} kg · {}", r.top_kg().unwrap_or(0), date_text(r.started)))).collect();
            charts = charts.child(bars("chart-kg", "Heaviest bell", &kg, crate::Screen::Workouts.icon().1));
        }
        let reps: Vec<(f32, String)> = recent.iter().map(|r| (r.reps() as f32, format!("{} reps · {}", r.reps(), date_text(r.started)))).collect();
        charts = charts.child(bars("chart-reps", "Total reps", &reps, ui::accent()));
        prog = prog.child(charts);
        for (i, r) in runs.iter().take(12).enumerate() {
            prog = prog.child(
                row()
                    .key(format!("ex-run-{i}"))
                    .gap(12.0)
                    .center_y()
                    .child(label(date_text(r.started)).w(96.0))
                    .child(exercise_result(format!("ex-res-{i}"), &r.name, &r.sets, runs.get(i + 1)).grow(1.0).w(0.0)),
            );
        }
    }
    page = page.child(prog);
    let used: Vec<&Workout> = s.data.workouts.iter().filter(|w| s.data.resolve(w).steps().any(|st| st.exercise.as_deref() == Some(e.id.as_str()))).collect();
    let mut u = card().key("used-by").gap(8.0).child(h2("Used by"));
    if used.is_empty() {
        u = u.child(muted("No workout uses this exercise yet."));
    }
    let mut list = row().gap(8.0).flex_wrap();
    for w in used {
        let id = w.id.clone();
        list = list.child(button(format!("used-{}", w.id), w.name.clone(), Kind::Plain).on_press(move |s: &mut State| {
            s.screen = crate::Screen::Workouts;
            s.exercise_view = None;
            s.workout = Some(id.clone());
        }));
    }
    page.child(u.child(list))
}

/// The stages workouts can be in, in cycle order: add, rename, describe, delete.
fn stages_card(s: &State) -> El {
    let mut c = card()
        .key("stages")
        .gap(10.0)
        .child(h2("Stages"))
        .child(muted("Where a workout sits in a training cycle. Each workout can have one; the Workouts table filters by them."));
    for st in &s.data.stages {
        let used = s.data.workouts.iter().filter(|w| w.stage.as_deref() == Some(&st.id)).count();
        let (edit, del) = (st.clone(), st.id.clone());
        c = c.child(
            row()
                .key(format!("stage-{}", st.id))
                .gap(12.0)
                .center_y()
                .child(text(st.name.clone()).font(type_::TITLE).color(ui::theme().text).w(120.0))
                .child(text(st.description.clone()).font(type_::BODY).color(ui::theme().text_secondary).grow(1.0).min_w(0.0).wrap())
                .child(label(match used {
                    1 => "1 workout".to_string(),
                    n => format!("{n} workouts"),
                }))
                .child(button(format!("stage-edit-{}", st.id), "Edit", Kind::Quiet).h(28.0).px(8.0).on_press(move |s: &mut State| {
                    s.stage_editing = Some(edit.id.clone());
                    s.stage_name = rune::TextEdit::new(edit.name.clone());
                    s.stage_desc = rune::TextEdit::new(edit.description.clone());
                }))
                .child(if used > 0 {
                    button(format!("stage-del-{}", st.id), "Delete", Kind::Quiet)
                        .h(28.0)
                        .px(8.0)
                        .help("Only stages no workout is in can be deleted")
                        .on_press(|s: &mut State| s.toast("Move its workouts to another stage first"))
                } else {
                    confirm_delete(s, &format!("stage-del-{}", st.id), &format!("the {} stage", st.name), "Delete", move |s: &mut State| {
                        match s.data.store.delete_stage(&del) {
                            Ok(()) => s.data.refresh(),
                            Err(e) => s.toast(format!("Can't delete: {e}")),
                        }
                    })
                }),
        );
    }
    let editing = s.stage_editing.is_some();
    c.child(
        row()
            .key("stage-form")
            .gap(8.0)
            .items_end()
            .child(field("stage-name", if editing { "Name" } else { "New stage" }, &s.stage_name, |s| &mut s.stage_name).w(180.0))
            .child(field("stage-desc", "Short description", &s.stage_desc, |s| &mut s.stage_desc).grow(1.0))
            .child(button("stage-save", if editing { "Save" } else { "Add" }, Kind::Primary).on_press(|s: &mut State| {
                let name = s.stage_name.text.trim().to_string();
                if name.is_empty() {
                    return s.toast("Give the stage a name");
                }
                let id = s.stage_editing.clone().unwrap_or_else(|| editors::slug(&name));
                let st = dekiru_core::model::Stage { id, name, description: s.stage_desc.text.trim().to_string() };
                match s.data.store.save_stage(&st) {
                    Ok(()) => {
                        s.data.refresh();
                        s.stage_editing = None;
                        s.stage_name = rune::TextEdit::new("");
                        s.stage_desc = rune::TextEdit::new("");
                    }
                    Err(e) => s.toast(e.to_string()),
                }
            }))
            .child(if editing {
                button("stage-cancel", "Cancel", Kind::Quiet).on_press(|s: &mut State| {
                    s.stage_editing = None;
                    s.stage_name = rune::TextEdit::new("");
                    s.stage_desc = rune::TextEdit::new("");
                })
            } else {
                el()
            }),
    )
}

/// A card for a screen with nothing on it yet, with the button that starts it.
fn empty(key: &str, title: &str, about: &str, action: &str, f: fn(&mut State)) -> El {
    card()
        .key(key.to_string())
        .gap(10.0)
        .padding(24.0)
        .child(h2(title))
        .child(muted(about.to_string()))
        .child(row().child(button(format!("{key}-go"), action.to_string(), Kind::Primary).on_press(move |s: &mut State| f(s))))
}

/// An on/off switch as two tags.
fn toggle(key: &str, on: bool, f: fn(&mut State, bool)) -> El {
    row()
        .gap(4.0)
        .child(editors::tag(format!("{key}-on"), "On".into(), on).on_press(move |s: &mut State| f(s, true)))
        .child(editors::tag(format!("{key}-off"), "Off".into(), !on).on_press(move |s: &mut State| f(s, false)))
}

/// The voice coach: models, what it does, how it sounds.
fn voice_card(s: &State) -> El {
    let t = ui::theme();
    let mut c = card().key("voice").gap(12.0).child(h2("Voice coach")).child(muted(
        "The coach reads out each set, rest and what's next, and listens for commands such as \"done, twelve reps\". Speech is made and understood on this Mac: no audio leaves it.",
    ));
    let downloading = s.download.as_ref().map(|d| d.lock().unwrap().clone());
    if let Some(p) = &downloading {
        let f = if p.total == 0 { 0.0 } else { p.done as f32 / p.total as f32 };
        c = c.child(text(format!("Downloading {}… {} of {} MB", p.current, p.done / 1_000_000, p.total / 1_000_000)).font(type_::BODY).color(t.text)).child(
            el().w_full().h(6.0).radius(3.0).fill(t.control_track).child(
                row()
                    .w_full()
                    .h(6.0)
                    .child(el().w(0.0).grow(f.clamp(0.001, 1.0)).h(6.0).radius(3.0).fill(ui::accent()))
                    .child(el().w(0.0).grow((1.0 - f).clamp(0.001, 1.0))),
            ),
        );
    }
    let missing = crate::talk::missing(s);
    let total: u32 = missing.iter().map(|p| p.mb).sum();
    if !crate::talk::available(s) {
        if downloading.is_some() {
            return c;
        }
        let mut list = col().gap(4.0);
        for p in &missing {
            list = list.child(text(format!("{} · {} MB", p.title, p.mb)).font(type_::BODY).color(t.text_secondary));
        }
        return c
            .child(text(format!("It needs these model files, about {total} MB, downloaded once from the sherpa-onnx releases on GitHub. Other voices download only when you pick them.")).font(type_::BODY).color(t.text).wrap())
            .child(list)
            .child(row().child(button("voice-download", format!("Download voice models ({total} MB)"), Kind::Primary).on_press(crate::talk::download)))
            .child(muted("Licences: Piper (MIT; each voice's model card), Kokoro dictionary (Apache 2.0), Parakeet TDT 0.6B v2 (CC-BY-4.0, NVIDIA), Silero VAD (MIT)."));
    }
    let v = s.voice;
    let dir = crate::voice::models_dir();
    let here = |e: crate::voice::Engine, i: usize| crate::voice::voice_packs(e, i).iter().all(|p| dir.join(&p.check).exists());
    let mut engines = row().gap(6.0);
    for e in crate::voice::Engine::ALL {
        let got = (0..e.voices().len()).any(|i| here(e, i));
        let name = if got { e.label().to_string() } else { format!("{} ↓", e.label()) };
        engines = engines.child(editors::tag(format!("engine-{}", e.key()), name, v.engine == e).help(e.about()).on_press(move |s: &mut State| {
            if s.voice.engine != e {
                // Its first voice that is already here, else its first.
                let dir = crate::voice::models_dir();
                let i = (0..e.voices().len()).find(|&i| crate::voice::voice_packs(e, i).iter().all(|p| dir.join(&p.check).exists())).unwrap_or(0);
                crate::talk::choose(s, e, i);
            }
        }));
    }
    let mut voices = row().gap(6.0).flex_wrap().w(0.0).grow(1.0);
    for (i, vo) in v.engine.voices().iter().enumerate() {
        let got = here(v.engine, i);
        let mb: u32 = crate::voice::voice_packs(v.engine, i).iter().filter(|p| !dir.join(&p.check).exists()).map(|p| p.mb).sum();
        let name = if got { vo.name.to_string() } else { format!("{} ↓", vo.name) };
        let tip = if got { format!("Use {}", vo.name) } else { format!("Downloads {mb} MB, then uses {}", vo.name) };
        voices = voices
            .child(editors::tag(format!("voice-{i}"), name, v.voice == i).help(tip).on_press(move |s: &mut State| crate::talk::choose(s, s.voice.engine, i)));
    }
    let chosen = v.engine.voices()[v.voice.min(v.engine.voices().len() - 1)].name;
    let status: El = match (missing.is_empty(), &downloading, crate::talk::usable(s)) {
        (true, _, _) => el(),
        (false, Some(_), Some(u)) => muted(format!("Using {} until {chosen} has downloaded.", u.engine.voices()[u.voice].name)),
        (false, Some(_), None) => el(),
        (false, None, _) => row()
            .gap(8.0)
            .center_y()
            .child(muted(format!("{chosen} isn't downloaded yet.")))
            .child(button("voice-get", format!("Download ({total} MB)"), Kind::Plain).on_press(crate::talk::download)),
    };
    let mut speeds = row().gap(6.0);
    for (i, sp) in [0.9f32, 1.0, 1.1, 1.2].into_iter().enumerate() {
        speeds = speeds.child(editors::tag(format!("speed-{i}"), format!("{sp:.1}×"), (v.speed - sp).abs() < 0.01).on_press(move |s: &mut State| {
            s.voice.speed = sp;
            s.voice.save(&mut s.data.store);
            crate::talk::test_voice(s);
        }));
    }
    let line = |label_text: &str, control: El| row().gap(12.0).center_y().child(label(label_text.to_string()).w(130.0)).child(control);
    c = c
        .child(line(
            "Spoken cues",
            toggle("cues", v.cues, |s, on| {
                s.voice.cues = on;
                s.voice.save(&mut s.data.store);
                crate::talk::ensure(s);
            }),
        ))
        .child(line(
            "Voice commands",
            toggle("listen", v.listen, |s, on| {
                s.voice.listen = on;
                s.voice.save(&mut s.data.store);
                crate::talk::ensure(s);
            }),
        ))
        .child(line("Engine", engines))
        .child(row().child(el().w(142.0)).child(muted(v.engine.about())))
        .child(line("Voice", voices))
        .child(status)
        .child(line("Speed", speeds))
        .child(row().gap(8.0).child(button("voice-test", "Test voice", Kind::Plain).on_press(crate::talk::test_voice)));
    let says: &[(&str, &str)] = &[
        ("\"Go\", \"start\", \"next set\"", "Start the set"),
        ("\"Done\", \"done, twelve reps\"", "End the set, with its reps"),
        ("\"Twelve\", \"sixteen kilos\"", "Log reps or the bell for the set just done"),
        ("\"Pause\", \"resume\", \"skip\", \"undo\"", "Control the session"),
        ("\"More rest\", \"a minute more rest\"", "Longer rest"),
        ("\"What's next?\", \"how long?\", \"say that again\"", "Ask the coach"),
        ("\"Seven\" (at the end)", "How hard it was, 1 to 10"),
        ("\"Stop listening\"", "Turn voice commands off"),
    ];
    let mut list = col().gap(4.0).child(label("WHAT YOU CAN SAY".to_string()));
    for (k, what) in says {
        list = list.child(
            row()
                .gap(12.0)
                .child(text(k.to_string()).font(type_::BODY).color(t.text).w(300.0))
                .child(text(what.to_string()).font(type_::BODY).color(t.text_secondary)),
        );
    }
    c.child(list).child(muted("While the coach talks it doesn't listen, so wait for it to finish. Licences: Piper (MIT; each voice's model card), Supertonic (OpenRAIL-M), Kokoro (Apache 2.0), Parakeet TDT 0.6B v2 (CC-BY-4.0, NVIDIA), Silero VAD (MIT)."))
}

/// A section heading on Settings.
fn section(title: &str) -> El {
    text(title.to_uppercase()).font(type_::SECTION).color(ui::theme().text_secondary)
}

pub fn settings(s: &State) -> El {
    let db = crate::data::db_path();
    let keys: &[(&str, &str)] = &[
        ("Space", "Start the set, or mark it done"),
        ("0–9", "Type reps for the set just done: 1 then 2 for 12"),
        ("P", "Pause or resume"),
        ("S", "Skip the set"),
        ("R", "30 seconds more rest"),
        ("Z", "Undo the last action"),
        ("M", "Voice commands on or off"),
    ];
    let mut shortcuts = card().key("shortcuts").gap(6.0).child(h2("Keyboard shortcuts")).child(muted("While a workout plays."));
    for (k, what) in keys {
        shortcuts = shortcuts.child(
            row()
                .gap(12.0)
                .center_y()
                .child(el().w(64.0).child(chip(*k, ui::accent())))
                .child(text(what.to_string()).font(type_::BODY).color(ui::theme().text)),
        );
    }
    col()
        .key("settings")
        .gap(16.0)
        .child(heading("Settings"))
        .child(section("Training"))
        .child(stages_card(s))
        .child(section("Player"))
        .child(voice_card(s))
        .child(shortcuts)
        .child(section("Data"))
        .child(
            card()
                .key("data")
                .gap(12.0)
                .child(h2("Import and export"))
                .child(muted("JSON moves data in and out: plans (kbplan/5), workout history (kbhistory/2) and full backups (kbbackup/4). Importing the same file twice changes nothing."))
                .child(
                    row()
                        .gap(8.0)
                        .flex_wrap()
                        .child(button("import", "Import JSON…", Kind::Primary).on_press(|s: &mut State, tx: &mut rune::Tx| files::import(s, tx)))
                        .child(button("export-history", "Export history…", Kind::Plain).on_press(|s: &mut State, tx: &mut rune::Tx| files::export_history(s, tx)))
                        .child(button("export-backup", "Export full backup…", Kind::Plain).on_press(|s: &mut State, tx: &mut rune::Tx| files::export_backup(s, tx))),
                ),
        )
        .child(
            card()
                .key("storage")
                .gap(8.0)
                .child(h2("Where your data is"))
                .child(muted("Everything stays on this Mac, in one SQLite database. Nothing is sent anywhere."))
                .child(text(db.display().to_string()).font(type_::BODY).color(ui::theme().text).wrap())
                .child(muted(format!(
                    "{} workouts · {} routines · {} exercises · {} sessions logged",
                    s.data.workouts.len(),
                    s.data.routines.len(),
                    s.data.library.len(),
                    s.data.history.len()
                ))),
        )
        .child(section("About"))
        .child(card().key("about").gap(6.0).child(h2("Dekiru")).child(muted(format!("Version {} · built with Rust and Rune", env!("CARGO_PKG_VERSION")))))
}
