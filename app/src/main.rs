//! Dekiru (`deku`), a kettlebell coach: plans, workouts, an exercise library and a session player
//! with a voice coach.
//! `cargo run -p dekiru` opens the window. `-- --snap out.png --scene player` renders a
//! screen headless (set `DEKIRU_DB` to a scratch file so the real database is untouched).

mod active;
mod data;
mod decide;
mod editors;
mod files;
mod icons;
mod phonemes;
mod player_view;
mod screens;
mod talk;
mod ui;
mod voice;

use active::Active;
use data::Data;
use dekiru_core::player::EventKind;
use rune::{App, AppSpec, Cx, El, ImageCache, Key, KeyEvent, TextEdit, Tx, Waker, col, row, text};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Today,
    Plan,
    Workouts,
    Routines,
    Exercises,
    History,
    Settings,
}

impl Screen {
    const ALL: [(Screen, &'static str); 7] = [
        (Screen::Today, "Today"),
        (Screen::Plan, "Plans"),
        (Screen::Workouts, "Workouts"),
        (Screen::Routines, "Routines"),
        (Screen::Exercises, "Exercises"),
        (Screen::History, "History"),
        (Screen::Settings, "Settings"),
    ];
}

pub struct State {
    pub data: Data,
    pub screen: Screen,
    pub active: Option<Active>,
    pub waker: Option<Waker>,
    pub images: Option<ImageCache>,
    /// A short message at the bottom of the window, and when it goes away.
    pub toast: Option<(String, i64)>,
    /// An editor open over the screen, and what its inline picker fills in.
    pub editor: Option<editors::Editor>,
    pub picker: Option<editors::Pick>,
    pub pick_filter: TextEdit,
    /// Exercises screen: the equipment name being typed, and which one is being renamed.
    pub equip_input: TextEdit,
    pub equip_editing: Option<String>,
    /// Workouts table: show only these stages and difficulties (empty: all).
    pub stage_filter: Vec<String>,
    pub difficulty_filter: Vec<dekiru_core::model::Difficulty>,
    /// Settings, Stages card: the stage being added or changed.
    pub stage_name: TextEdit,
    pub stage_desc: TextEdit,
    pub stage_editing: Option<String>,
    /// Workouts screen: the workout being viewed.
    pub workout: Option<String>,
    /// The exercise whose page is shown on the Exercises screen.
    pub exercise_view: Option<String>,
    /// Plans screen: the plan being viewed.
    pub plan_view: Option<String>,
    /// Routines screen: the routine being viewed.
    pub routine: Option<String>,
    /// The voice coach, while it runs (a session playing with voice on, or a voice test).
    pub coach: Option<voice::Coach>,
    pub voice: talk::VoicePrefs,
    /// The last thing the coach heard, what it did with it, and when.
    pub heard: Option<(String, String, i64)>,
    /// A spoken command waiting for "yes" or "no", and until when.
    pub confirm: Option<(dekiru_core::voice::Command, i64)>,
    /// Voice models downloading.
    pub download: Option<std::sync::Arc<std::sync::Mutex<voice::Progress>>>,
    /// Digits typed for reps in the player, and when the last came.
    pub reps_typed: Option<(String, i64)>,
    /// A delete button waiting for its confirmation, by key.
    pub armed: Option<String>,
    /// The sidebar shows only its icons.
    pub sidebar_min: bool,
    /// Width of the content area, from layout; narrow content shows icon buttons without words.
    pub content_w: f32,
    /// The search text on the Plans, Workouts and Exercises tables.
    pub filter: TextEdit,
    /// Asked "end the session?".
    pub confirm_end: bool,
}

impl State {
    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), data::now_ms() + 3500));
    }

    /// Starts the next planned session.
    pub fn start_next(&mut self) {
        let Some(plan) = self.data.plan.clone() else { return };
        let Some(next) = dekiru_core::rules::next_session(&plan, &self.data.done) else {
            self.toast("Plan complete");
            return;
        };
        let name = format!("Week {}, {}: {}", next.week, next.day, next.workout.name);
        let (workout, ordinal) = (next.workout.clone(), next.ordinal);
        self.start(Some(&plan), &workout, Some(ordinal), name);
    }

    /// Starts any workout ad hoc. It never changes which session is next.
    pub fn start_adhoc(&mut self, workout: &str) {
        let Ok(w) = self.data.store.workout(workout) else { return };
        let name = w.name.clone();
        let plan = self.data.plan.clone();
        self.start(plan.as_ref(), &w, None, name);
    }

    fn start(&mut self, plan: Option<&dekiru_core::model::Plan>, workout: &dekiru_core::model::Workout, plan_session: Option<u32>, name: String) {
        if self.active.is_some() {
            self.toast("Finish the current session first");
            return;
        }
        match Active::start(&mut self.data, plan, workout, plan_session, name, self.waker.as_ref()) {
            Ok(mut a) => {
                a.sync_media(&self.data, self.images.as_ref());
                self.active = Some(a);
                talk::ensure(self);
            }
            Err(e) => self.toast(format!("Could not start: {e}")),
        }
    }

    pub fn end_session(&mut self) {
        talk::stop(self);
        if let Some(mut a) = self.active.take() {
            let kept = a.finish(&mut self.data);
            self.data.refresh();
            self.toast(if kept { "Session saved" } else { "Session discarded: nothing was logged" });
        }
        self.confirm_end = false;
    }
}

fn init() -> State {
    match Data::open() {
        Ok(d) => init_with(d),
        Err(e) => {
            eprintln!("deku: {e}");
            std::process::exit(1);
        }
    }
}

fn init_with(mut data: Data) -> State {
    let active = data.store.open_run().ok().flatten().and_then(|r| Active::resume(&mut data, &r, None));
    let voice = talk::VoicePrefs::load(&data.store);
    let sidebar_min = data.store.pref("sidebar").as_deref() == Some("collapsed") || std::env::var("DEKIRU_SIDEBAR").as_deref() == Ok("collapsed");
    State {
        data,
        screen: Screen::Today,
        active,
        waker: None,
        images: None,
        toast: None,
        editor: None,
        picker: None,
        pick_filter: TextEdit::new(""),
        equip_input: TextEdit::new(""),
        equip_editing: None,
        stage_filter: Vec::new(),
        difficulty_filter: Vec::new(),
        stage_name: TextEdit::new(""),
        stage_desc: TextEdit::new(""),
        stage_editing: None,
        workout: None,
        filter: TextEdit::new(""),
        plan_view: None,
        routine: None,
        sidebar_min,
        exercise_view: None,
        armed: None,
        reps_typed: None,
        coach: None,
        voice,
        heard: None,
        confirm: None,
        download: None,
        // Measured on the first layout; a snapshot sets it from its window size.
        content_w: std::env::var("DEKIRU_CONTENT_W").ok().and_then(|v| v.parse().ok()).unwrap_or(1200.0),
        confirm_end: false,
    }
}

fn setup(s: &mut State, waker: Waker) {
    let w = waker.clone();
    s.images = Some(ImageCache::new(Arc::new(move || w())));
    s.waker = Some(waker);
    // A session picked up after a restart gets its coach back.
    talk::ensure(s);
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some((_, until)) = &s.toast {
        if data::now_ms() >= *until {
            s.toast = None;
            changed = true;
        } else {
            tx.wake_after(Duration::from_millis(250));
        }
    }
    changed |= talk::poll(s);
    if let Some(d) = &s.download {
        let p = d.lock().unwrap().clone();
        changed = true;
        if p.finished {
            s.download = None;
            match p.error {
                Some(e) => s.toast(format!("Download failed: {e}")),
                None => {
                    s.toast("Voice models installed");
                    talk::downloaded(s);
                }
            }
        }
    }
    if let Some((_, _, at)) = &s.heard {
        if data::now_ms() - at > 5_000 {
            s.heard = None;
            changed = true;
        } else {
            tx.wake_after(Duration::from_millis(500));
        }
    }
    if let Some(a) = s.active.as_mut() {
        changed |= a.tick(&mut s.data);
        a.sync_media(&s.data, s.images.as_ref());
        if a.ticking() {
            tx.wake_after(Duration::from_millis(100));
        }
    }
    changed
}

/// Player shortcuts: Space start or done, P pause, S skip, Z undo, R more rest, 1–9 reps.
fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    let Some(a) = s.active.as_mut() else { return false };
    let Key::Text(t) = &ev.key else { return false };
    use dekiru_core::player::{EventKind as E, Phase};
    let live = matches!(a.state.phase, Phase::Work | Phase::Rest);
    let kind = match t.to_lowercase().as_str() {
        " " => {
            player_view::primary_action(a, &mut s.data);
            a.sync_media(&s.data, s.images.as_ref());
            return true;
        }
        "p" if live => Some(if a.state.paused() { E::Resume } else { E::Pause }),
        "s" if matches!(a.state.phase, Phase::Ready | Phase::Rest | Phase::Work) => Some(E::SkipSet),
        "z" if !a.events.is_empty() => Some(E::Undo),
        "m" => {
            s.voice.listen = !s.voice.listen;
            s.voice.save(&mut s.data.store);
            talk::ensure(s);
            if let Some(c) = &s.coach {
                c.say(if s.voice.listen { "Listening." } else { "Not listening." });
            }
            return true;
        }
        "r" if a.state.phase == Phase::Rest => Some(E::AddRest { seconds: Some(30) }),
        // Reps, typed: a second digit within a second makes two digits ("1", "2": 12).
        d if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => {
            let now = data::now_ms();
            let typed = match &s.reps_typed {
                Some((so_far, at)) if now - at < 1_000 && so_far.len() < 2 => format!("{so_far}{d}"),
                _ if player_view::wants_reps(a) && d != "0" => d.to_string(),
                _ => return false,
            };
            s.reps_typed = Some((typed.clone(), now));
            Some(E::LogReps { reps: typed.parse().ok(), kg: None, exercise: None, set: None })
        }
        _ => None,
    };
    let Some(kind) = kind else { return false };
    a.send(&mut s.data, kind);
    a.sync_media(&s.data, s.images.as_ref());
    true
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = ui::theme();
    ui::set_compact(s.content_w < ui::COMPACT_BELOW);
    let body = if let Some(a) = &s.active {
        player_view::view(s, a, cx)
    } else {
        let content = if s.editor.is_some() {
            editors::view(s)
        } else {
            match s.screen {
                Screen::Today => screens::today(s),
                Screen::Plan => screens::plan(s),
                Screen::Workouts => screens::workouts(s),
                Screen::Exercises => screens::exercises(s),
                Screen::History => screens::history(s),
                Screen::Routines => screens::routines(s),
                Screen::Settings => screens::settings(s),
            }
        };
        row().w_full().h_full().child(sidebar(s)).child(
            col()
                .key("content")
                .grow(1.0)
                .h_full()
                .min_w(0.0)
                // The scroll view fills what is left of the window and scrolls its content; sized
                // to its content instead, it would just overflow with nothing to scroll.
                .child(
                    col()
                        .key("scroll")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(rune::ScrollSpec::default())
                        .on_layout(|s: &mut State, r: [f32; 4]| {
                            if (s.content_w - r[2]).abs() > 1.0 {
                                s.content_w = r[2];
                            }
                        })
                        .child(content.padding(32.0).gap(16.0).w_full()),
                ),
        )
    };
    let mut root = col().w_full().h_full().fill(t.bg).child(body.grow(1.0).min_h(0.0));
    if let Some((msg, _)) = &s.toast {
        root = root.child(row().key("toast").w_full().h(40.0).center().fill(t.card).child(text(msg.clone()).font(rune::tok::type_::BODY).color(t.text)));
    }
    root
}

impl Screen {
    /// The sidebar icon, and its colour: each screen has its own.
    fn icon(self) -> (&'static rune::Icon, rune::Color) {
        use rune::Color;
        match self {
            Screen::Today => (&icons::TODAY, Color::srgb(0x5AA8FF)),
            Screen::Plan => (&icons::PLANS, Color::srgb(0x3CCFC0)),
            Screen::Workouts => (&icons::WORKOUTS, Color::srgb(0xFF9F43)),
            Screen::Routines => (&icons::ROUTINES, Color::srgb(0xB18CFF)),
            Screen::Exercises => (&icons::EXERCISES, Color::srgb(0x5BD67A)),
            Screen::History => (&icons::HISTORY, Color::srgb(0xFF6FA8)),
            Screen::Settings => (&icons::SETTINGS, Color::srgb(0xA0A7B4)),
        }
    }
}

/// The sidebar: an icon and name per screen, or just the icons when collapsed. Every item
/// has a tooltip.
fn sidebar(s: &State) -> El {
    let t = ui::theme();
    let mini = s.sidebar_min;
    let mut nav = col().key("sidebar").w(if mini { 60.0 } else { 200.0 }).h_full().py(16.0).px(if mini { 10.0 } else { 16.0 }).gap(4.0).fill(t.card);
    let toggle = row()
        .key("sidebar-toggle")
        .role("button")
        .label(if mini { "Open sidebar" } else { "Collapse sidebar" })
        .help(if mini { "Open sidebar" } else { "Collapse sidebar" })
        .focusable(true)
        .size(28.0, 28.0)
        .center()
        .radius(rune::tok::radius::SM)
        .hover(t.hover)
        .press(t.press)
        .child(rune::icon(if mini { &icons::EXPAND } else { &icons::COLLAPSE }, 16.0).color(t.text_secondary))
        .on_press(|s: &mut State| {
            s.sidebar_min = !s.sidebar_min;
            let v = if s.sidebar_min { "collapsed" } else { "open" };
            s.data.store.set_pref("sidebar", v).ok();
        });
    nav = nav.child(if mini {
        row().h(28.0).center().child(toggle)
    } else {
        row().h(28.0).center_y().child(text("Dekiru").font(ui::H2).color(t.text)).child(rune::spacer()).child(toggle)
    });
    nav = nav.child(rune::el().h(12.0));
    for (screen, name) in Screen::ALL {
        let on = s.screen == screen;
        let (glyph, color) = screen.icon();
        let mut item = row()
            .key(format!("nav-{name}"))
            .role("tab")
            .label(name)
            .help(name)
            .checked(on)
            .focusable(true)
            .h(36.0)
            .gap(10.0)
            .px(if mini { 0.0 } else { 10.0 })
            .center_y()
            .radius(rune::tok::radius::MD)
            .fill(if on { color.alpha(0.18) } else { rune::Color::TRANSPARENT })
            .hover(t.hover)
            .on_press(move |s: &mut State| {
                s.screen = screen;
                s.editor = None;
                s.picker = None;
                s.workout = None;
                s.plan_view = None;
                s.routine = None;
                s.exercise_view = None;
                s.armed = None;
                if s.active.is_none() {
                    s.coach = None;
                }
                s.filter = TextEdit::new("");
            })
            .child(rune::icon(glyph, 18.0).color(color));
        if mini {
            item = item.center();
        } else {
            item = item.child(text(name).font(rune::tok::type_::TITLE).color(if on { t.text } else { t.text_secondary }));
        }
        nav = nav.child(item);
    }
    nav
}

/// Logs five past sessions of Squat & Press, a few days apart, the bell going up, for scenes.
fn seed_history(s: &mut State) {
    use dekiru_core::player::SetRow;
    let day = 86_400_000;
    let now = data::now_ms();
    for (k, kg) in [8u32, 8, 12, 12, 12].into_iter().enumerate() {
        let started = now - (5 - k as i64) * 3 * day;
        let Ok(run) = s.data.store.start_run(&dekiru_store::NewRun {
            plan_id: None,
            plan_session: None,
            workout_id: "squat-press-3".into(),
            name: "Squat & Press 3".into(),
            started,
        }) else {
            return;
        };
        let mut sets = Vec::new();
        for ex in ["two-hand-swing", "goblet-squat", "floor-press", "single-arm-row"] {
            for n in 1..=4u32 {
                let reps = 10 + (k as u32 % 3) - u32::from(n == 4 && k == 4);
                sets.push(SetRow {
                    exercise: ex.into(),
                    set: n,
                    reps: Some(reps),
                    kg: Some(kg + if ex == "two-hand-swing" { 4 } else { 0 }),
                    seconds: 40,
                    skipped: false,
                    target: Some([10, 12]),
                });
            }
        }
        s.data.store.finish_run(&run, started + 35 * 60_000, Some(6 + k as u8 % 3), None, None, &sets).ok();
    }
    s.data.refresh();
}

/// Starts a workout and plays through to the rest after its first exercise set.
fn to_first_rest(s: &mut State, workout: &str) {
    s.start_adhoc(workout);
    let Some(a) = s.active.as_mut() else { return };
    while a.session.steps.get(a.state.i).is_some_and(|st| st.kind != dekiru_core::model::StepKind::Exercise) {
        a.send(&mut s.data, EventKind::StartSet { side: None });
        a.send(&mut s.data, EventKind::EndSet { reps: None, kg: None });
    }
    a.send(&mut s.data, EventKind::StartSet { side: None });
    a.send(&mut s.data, EventKind::EndSet { reps: None, kg: None });
    a.sync_media(&s.data, s.images.as_ref());
}

/// Plays events into the scene's session, ending `ago_ms` before now.
fn scene_events(s: &mut State, kinds: &[EventKind], ago_ms: i64) {
    let Some(a) = s.active.as_mut() else { return };
    let n = kinds.len() as i64;
    for (i, k) in kinds.iter().enumerate() {
        let at = data::now_ms() - ago_ms - (n - i as i64) * 40_000;
        a.send_at(&mut s.data, at, k.clone());
    }
    a.sync_media(&s.data, s.images.as_ref());
}

fn main() {
    let spec = AppSpec {
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        min_size: Some((820.0, 560.0)),
        scenes: &[
            ("today", |s| s.screen = Screen::Today),
            ("plan", |s| s.screen = Screen::Plan),
            ("workouts", |s| {
                s.screen = Screen::Workouts;
            }),
            ("workouts-search", |s| {
                s.screen = Screen::Workouts;
                s.filter = TextEdit::new("swing l2");
            }),
            ("workout-view", |s| {
                s.screen = Screen::Workouts;
                s.workout = Some("circuit-a-1".into());
            }),
            ("routines", |s| {
                s.screen = Screen::Routines;
            }),
            ("plan-view", |s| {
                s.screen = Screen::Plan;
                s.plan_view = s.data.plan.as_ref().map(|p| p.id.clone());
            }),
            ("exercises", |s| s.screen = Screen::Exercises),
            ("history", |s| s.screen = Screen::History),
            ("settings", |s| s.screen = Screen::Settings),
            ("edit-workout", |s| {
                s.screen = Screen::Workouts;
                if let Ok(w) = s.data.store.workout("basics-a-1") {
                    s.editor = Some(editors::edit_workout(&w, false));
                }
            }),
            ("workouts-filtered", |s| {
                s.screen = Screen::Workouts;
                s.stage_filter = vec!["heavy".into(), "peak".into()];
                s.difficulty_filter = vec![dekiru_core::model::Difficulty::Advanced];
            }),
            ("routine-view", |s| {
                s.screen = Screen::Routines;
                s.routine = Some("standard-warm-up".into());
            }),
            ("edit-step", |s| {
                s.screen = Screen::Workouts;
                if let Ok(w) = s.data.store.workout("circuit-a-1") {
                    let mut e = editors::edit_workout(&w, false);
                    if let editors::Editor::Workout(d) = &mut e
                        && let dekiru_core::model::Item::Set { steps, .. } = &d.items[1]
                    {
                        d.form = Some(editors::StepForm::of(&steps[0], editors::At { item: 1, step: Some(0) }, false));
                    }
                    s.editor = Some(e);
                }
            }),
            ("edit-plan", |s| {
                s.screen = Screen::Plan;
                if let Some(p) = s.data.plan.clone() {
                    s.editor = Some(editors::edit_plan(&p));
                    s.picker = Some(editors::Pick::Workout(2, 2));
                }
            }),
            ("edit-plan-alt", |s| {
                s.screen = Screen::Plan;
                if let Some(p) = s.data.plan.clone() {
                    let mut e = editors::edit_plan(&p);
                    if let editors::Editor::Plan(d) = &mut e {
                        d.alternate = Some(vec!["Tue", "Thu", "Sat"]);
                        d.apply_pattern();
                        d.weeks[2].custom = true;
                        d.weeks[2].train = vec!["Mon", "Wed", "Fri", "Sun"];
                    }
                    s.editor = Some(e);
                }
            }),
            ("edit-exercise", |s| {
                s.screen = Screen::Exercises;
                if let Some(e) = s.data.exercise("deadlift").cloned() {
                    s.editor = Some(editors::edit_exercise(&e));
                }
            }),
            ("player", |s| s.start_adhoc("basics-a-1")),
            ("today-history", |s| {
                seed_history(s);
                s.screen = Screen::Today;
            }),
            ("history-seeded", |s| {
                seed_history(s);
                s.screen = Screen::History;
            }),
            ("exercise-view", |s| {
                seed_history(s);
                screens::open_exercise(s, "goblet-squat");
            }),
            ("player-bell", |s| {
                seed_history(s);
                to_first_rest(s, "squat-press-4");
            }),
            ("player-bell-work", |s| {
                seed_history(s);
                to_first_rest(s, "squat-press-4");
                if let Some(a) = s.active.as_mut() {
                    a.send(&mut s.data, EventKind::LogReps { reps: Some(12), kg: Some(16), exercise: None, set: None });
                    a.send(&mut s.data, EventKind::StartSet { side: None });
                }
            }),
            ("delete-confirm", |s| {
                if let Ok(w) = s.data.store.workout("basics-a-1") {
                    s.editor = Some(editors::edit_workout(&w, false));
                }
                s.armed = Some("delete".into());
            }),
            ("settings-all", |s| s.screen = Screen::Settings),
            ("settings-voice", |s| {
                s.screen = Screen::Settings;
                s.heard = None;
            }),
            ("player-heard", |s| {
                to_first_rest(s, "squat-press-4");
                s.heard = Some(("Done, twelve reps.".into(), "12 reps".into(), data::now_ms()));
            }),
            ("player-work", |s| {
                s.start_adhoc("basics-a-1");
                scene_events(s, &[EventKind::StartSet { side: None }], 0);
            }),
            ("player-rest", |s| {
                s.start_adhoc("basics-a-1");
                scene_events(s, &[EventKind::StartSet { side: None }, EventKind::EndSet { reps: None, kg: None }], 0);
            }),
            ("player-row", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..6 {
                    evs.push(EventKind::StartSet { side: None });
                    evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                }
                evs.push(EventKind::StartSet { side: None });
                evs.push(EventKind::SwitchSide { side: None });
                scene_events(s, &evs, 0);
            }),
            ("player-circuit", |s| {
                s.start_adhoc("circuit-a-1");
                scene_events(s, &[EventKind::StartSet { side: None }], -25_000);
            }),
            ("player-feedback", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..9 {
                    evs.push(EventKind::StartSet { side: None });
                    evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                }
                scene_events(s, &evs, 0);
            }),
            ("player-done", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..9 {
                    evs.push(EventKind::StartSet { side: None });
                    evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                }
                evs.push(EventKind::Finish { effort: Some(5), feel: None, notes: None });
                scene_events(s, &evs, 0);
            }),
        ],
        ..AppSpec::new("Dekiru", (1120.0, 760.0), init, view)
    };
    App::new(spec).run();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_data(name: &str) -> Data {
        let path = std::env::temp_dir().join(format!("dekiru-test-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Data::open_at(&path).expect("open")
    }

    fn play_all(a: &mut Active, data: &mut Data) {
        let mut guard = 0;
        while matches!(a.state.phase, dekiru_core::player::Phase::Ready | dekiru_core::player::Phase::Rest | dekiru_core::player::Phase::Work) {
            a.send(data, EventKind::StartSet { side: None });
            a.send(data, EventKind::EndSet { reps: None, kg: None });
            a.send(data, EventKind::LogReps { reps: Some(9), kg: None, exercise: None, set: None });
            guard += 1;
            assert!(guard < 100);
        }
        a.send(data, EventKind::Finish { effort: Some(4), feel: None, notes: None });
    }

    #[test]
    fn planned_session_moves_the_plan_and_ad_hoc_does_not() {
        let mut s = init_with(temp_data("flow"));
        s.start_next();
        let a = s.active.as_mut().expect("started");
        assert_eq!(a.plan_session, Some(1));
        assert_eq!(a.session.steps.len(), 18, "5 warm-up, 9 main, 4 cool-down");
        play_all(a, &mut s.data);
        s.end_session();
        assert_eq!(s.data.done, vec![1]);
        let h = &s.data.history[0];
        assert_eq!((h.sets, h.reps, h.effort), (9, 81, Some(4)));
        let next = dekiru_core::rules::next_session(s.data.plan.as_ref().unwrap(), &s.data.done).unwrap();
        assert_eq!(next.ordinal, 2);

        s.start_adhoc("circuit-a-1");
        let a = s.active.as_mut().unwrap();
        assert!(a.adhoc);
        play_all(a, &mut s.data);
        s.end_session();
        assert_eq!(s.data.done, vec![1], "ad hoc runs never move the plan");
        assert_eq!(s.data.history.len(), 2);
    }

    #[test]
    fn open_run_is_recovered_and_empty_run_discarded() {
        let mut s = init_with(temp_data("recover"));
        s.start_next();
        let a = s.active.as_mut().unwrap();
        a.send(&mut s.data, EventKind::StartSet { side: None });
        a.send(&mut s.data, EventKind::EndSet { reps: Some(10), kg: None });
        let id = a.run_id.clone();
        // The app quits here; on the next launch the run comes back where it was.
        let mut data = std::mem::replace(&mut s.data, temp_data("recover-2"));
        let run = data.store.open_run().unwrap().expect("open run");
        assert_eq!(run.id, id);
        let back = Active::resume(&mut data, &run, None).unwrap();
        assert_eq!(back.state.i, 1);
        assert_eq!(back.state.logs[0].reps, Some(10));

        // A run with nothing logged is thrown away rather than saved.
        let mut s2 = init_with(temp_data("discard"));
        s2.start_next();
        s2.end_session();
        assert!(s2.data.history.is_empty());
        assert!(s2.data.done.is_empty());
    }
}
