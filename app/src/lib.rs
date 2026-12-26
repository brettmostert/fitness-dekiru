//! Dekiru, a kettlebell coach: plans, workouts, an exercise library and a session player with a
//! voice coach. The app is this library: `deku` (main.rs) runs it on the desktop, and the
//! `dekiru-android` crate on Android.
//! `cargo run -p dekiru` opens the window. `-- --snap out.png --scene player` renders a
//! screen headless (set `DEKIRU_DB` to a scratch file so the real database is untouched).
//! Voice (feature `voice`, on by default) needs sherpa-onnx; without it the coach is off.

mod active;
#[cfg(all(target_os = "android", feature = "voice"))]
mod android_audio;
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
    /// The places the navigation goes: the bottom bar on a phone, the sidebar on a wider window.
    /// Library holds Exercises and Routines; Settings is reached from Today (on a phone) or the
    /// foot of the sidebar.
    const NAV: [(Screen, &'static str); 5] =
        [(Screen::Today, "Today"), (Screen::Plan, "Plans"), (Screen::Workouts, "Workouts"), (Screen::Exercises, "Library"), (Screen::History, "History")];

    /// The navigation item this screen sits under.
    fn nav(self) -> Screen {
        match self {
            Screen::Routines => Screen::Exercises,
            other => other,
        }
    }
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
    /// Light, dark, or as the system is.
    pub appearance: ui::Appearance,
    /// The local day the screen was last drawn for, to redraw when it changes at midnight.
    pub day: i64,
    /// The last change to the plan's sessions from Today or a workout, offered back with Undo.
    pub undo: Option<screens::Undo>,
    /// The sidebar shows only its icons.
    pub sidebar_min: bool,
    /// Width of the content area, from layout; narrow content shows icon buttons without words.
    pub content_w: f32,
    /// Width of the window, from layout; below `ui::PHONE_BELOW` it is laid out as a phone.
    pub window_w: f32,
    /// Height of the window, from layout, to place the floating New button.
    pub window_h: f32,
    /// The search text on the Plans, Workouts and Exercises tables.
    pub filter: TextEdit,
    /// Asked "end the session?".
    pub confirm_end: bool,
    /// How the player lays out a set, kept as the `player.view` preference.
    pub look: player_view::Look,
    /// The player's view menu is open.
    pub look_menu: bool,
}

impl State {
    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), data::now_ms() + 3500));
    }

    /// Starts the next planned session.
    /// Starts the first session in plan order not yet done or skipped.
    pub fn start_next(&mut self) {
        let Some(plan) = self.data.plan.clone() else { return };
        match dekiru_core::rules::next_session(&plan, &self.data.passed()) {
            Some(next) => self.start_planned(next.ordinal),
            None => self.toast("Plan complete"),
        }
    }

    /// Starts one session of the active plan, by its number: today's, a missed one, or one early.
    pub fn start_planned(&mut self, ordinal: u32) {
        let Some(plan) = self.data.plan.clone() else { return };
        let Some(ps) = plan.sessions().into_iter().find(|x| x.ordinal == ordinal) else { return };
        let name = format!("Week {}, {}: {}", ps.week, data::day_text(ps.date(self.data.plan_start)), ps.workout.name);
        let workout = ps.workout.clone();
        self.picker = None;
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
    voice.apply();
    let appearance = ui::Appearance::load(&data.store);
    let look = player_view::Look::load(&data.store);
    let sidebar_min = data.store.pref("sidebar").as_deref() == Some("collapsed") || std::env::var("DEKIRU_SIDEBAR").as_deref() == Ok("collapsed");
    // Measured on every layout; a snapshot takes them from its window size.
    let (window_w, window_h) = snap_size().unwrap_or((1200.0, 760.0));
    let content_w = std::env::var("DEKIRU_CONTENT_W").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
        let side = match (&active, sidebar_min) {
            (Some(_), _) => 0.0,
            _ if window_w < ui::PHONE_BELOW => 0.0,
            _ if window_w < ui::RAIL_BELOW => 60.0,
            (None, true) => 60.0,
            (None, false) => 200.0,
        };
        window_w - side
    });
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
        undo: None,
        day: data::today(),
        appearance,
        reps_typed: None,
        coach: None,
        voice,
        heard: None,
        confirm: None,
        download: None,
        content_w,
        window_w,
        window_h,
        confirm_end: false,
        look,
        look_menu: false,
    }
}

/// The window size a snapshot asked for (`--size 390x844`); a snapshot renders before any layout.
fn snap_size() -> Option<(f32, f32)> {
    let args: Vec<String> = std::env::args().collect();
    let i = args.iter().position(|a| a == "--size")?;
    let (w, h) = args.get(i + 1)?.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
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
    // The screen stays on through a workout: the clock and cues must not stop when it sleeps.
    tx.set_keep_awake(s.active.is_some());
    KEEP_AWAKE.store(s.active.is_some(), std::sync::atomic::Ordering::Relaxed);
    // The system's own chrome (Android's status and gesture bar icons, the Mac title bar) matches
    // the app's theme, not only the system's.
    tx.set_color_scheme(s.appearance.scheme());
    // A new day: Today, missed sessions and the plan's marks move on, even with nothing touched.
    let today = data::today();
    if today != s.day {
        s.day = today;
        changed = true;
    }
    tx.wake_after(Duration::from_millis(data::ms_to_midnight()));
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

/// Player shortcuts: Space start or done, P pause, S skip, Z undo, R more rest, V the next view,
/// 1–9 reps.
/// Android's Back, which reaches the app as Escape (as Escape does on the desktop): closes the
/// innermost thing open, one layer a press, and on Today lets Android put the app away. In a
/// workout it never ends or hides it.
/// Whether Back has something of the app's to close, rather than leaving it to Android.
fn has_back(s: &State) -> bool {
    s.look_menu
        || s.confirm_end
        || s.picker.is_some()
        || s.armed.is_some()
        || s.active.is_some()
        || s.editor.is_some()
        || s.routine.is_some()
        || s.exercise_view.is_some()
        || s.workout.is_some()
        || s.plan_view.is_some()
        || s.screen != Screen::Today
}

fn back(s: &mut State) -> bool {
    if s.look_menu {
        s.look_menu = false;
    } else if s.confirm_end {
        s.confirm_end = false;
    } else if s.picker.is_some() {
        s.picker = None;
        s.pick_filter = TextEdit::new("");
    } else if s.armed.is_some() && s.armed.as_deref() != Some("discard") {
        s.armed = None;
    } else if s.active.is_some() {
        s.toast("The workout keeps going: End finishes it");
    } else if editors::back(s) {
    } else if s.routine.is_some() {
        s.routine = None;
    } else if s.exercise_view.is_some() {
        s.exercise_view = None;
    } else if s.workout.is_some() {
        s.workout = None;
    } else if s.plan_view.is_some() {
        s.plan_view = None;
    } else if s.screen != Screen::Today {
        go(s, Screen::Today);
    } else {
        return false;
    }
    true
}

fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if matches!(ev.key, Key::Escape) {
        return back(s);
    }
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
        "v" => {
            let next = s.look.next();
            player_view::set_look(s, next);
            return true;
        }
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
    ui::set_dark(s.appearance.dark(cx.system_dark()));
    ui::set_insets(cx.safe_area(), cx.keyboard_inset());
    let t = ui::theme();
    ui::set_layout(s.window_w, s.content_w);
    let [top, right, bottom, left] = ui::safe();
    let typing = ui::keyboard() > 0.0;
    let phone = ui::phone();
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
        let main = col()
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
                    .child(content.padding(ui::page_pad()).gap(16.0).w_full()),
            );
        if phone { main } else { row().w_full().h_full().child(sidebar(s)).child(main) }
    };
    let mut root = col()
        .key("root")
        .w_full()
        .h_full()
        .fill(t.bg)
        // Android's Back: the app takes it while it has something to close (and so the system
        // doesn't preview going home), else lets it through.
        .on_back_gesture(|s: &mut State, ev, _| match ev {
            rune::BackGestureEvent::Committed => back(s),
            _ => has_back(s),
        })
        .on_layout(|s: &mut State, r: [f32; 4]| {
            if (s.window_w - r[2]).abs() > 1.0 {
                s.window_w = r[2];
            }
            if (s.window_h - r[3]).abs() > 1.0 {
                s.window_h = r[3];
            }
        })
        // Below the status bar and inside any side cutout; the background runs under them.
        .child(body.grow(1.0).min_h(0.0).pt(top).pl(left).pr(right));
    if let Some((msg, _)) = &s.toast {
        root = root.child(
            row()
                .key("toast")
                .w_full()
                .min_h(40.0)
                .px(16.0)
                .py(8.0)
                .center()
                .fill(t.card)
                .child(text(msg.clone()).font(rune::tok::type_::BODY).color(t.text).wrap()),
        );
    }
    // A phone has the bottom bar, except in a workout and in an editor, which fill the screen, and
    // while typing, when the keyboard takes its place. The bar reaches down under the gesture bar;
    // without it, what is on screen keeps clear of the gesture bar or keyboard.
    if phone && s.active.is_none() && s.editor.is_none() && !typing {
        root = root.child(bottom_bar(s, bottom));
        if let Some((name, f)) = screens::new_action(s) {
            root = root.child(fab(s, name, f));
        }
    } else {
        root = root.child(rune::el().key("bottom-inset").h(ui::bottom_inset()));
    }
    if phone && s.active.is_none() && s.picker.is_some() {
        root = root.child(editors::picker_sheet(s));
    }
    root
}

/// The floating New button on a phone's list screens, bottom right, over the list and above the
/// bottom bar.
fn fab(s: &State, name: &'static str, f: fn(&mut State)) -> El {
    const W: f32 = 112.0;
    const H: f32 = 56.0;
    let toast = if s.toast.is_some() { 40.0 } else { 0.0 };
    let [_, right, bottom, _] = ui::safe();
    let (x, y) = (s.window_w - right - 16.0 - W, s.window_h - bottom - 72.0 - toast - 16.0 - H);
    row()
        .key("fab")
        .role("button")
        .label(name)
        .help(name)
        .focusable(true)
        .absolute(x, y)
        .size(W, H)
        .gap(8.0)
        .center()
        .radius(16.0)
        .fill(ui::accent())
        .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.45))
        .hover(ui::theme().hover)
        .press(ui::theme().press)
        .child(text("+").font(ui::BIG).color(rune::Color::WHITE))
        .child(text("New").font(rune::tok::type_::TITLE).color(rune::Color::WHITE))
        .on_press(f)
}

/// Goes to a screen from the navigation, closing whatever was open on the one before.
fn go(s: &mut State, screen: Screen) {
    // Library opens on whichever of its two tabs was last open.
    s.screen = if screen == Screen::Exercises && s.screen == Screen::Routines { Screen::Routines } else { screen };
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
}

/// The phone's navigation: five places along the bottom, as on Android.
fn bottom_bar(s: &State, inset: f32) -> El {
    let t = ui::theme();
    let mut bar = row().key("bottom-bar").role("tablist").label("Main").w_full().h(72.0 + inset).pb(inset).fill(t.card).border(1.0, t.card_border);
    for (screen, name) in Screen::NAV {
        let on = s.screen.nav() == screen;
        let (glyph, color) = screen.icon();
        bar = bar.child(
            col()
                .key(format!("tab-{name}"))
                .role("tab")
                .label(name)
                .checked(on)
                .focusable(true)
                .grow(1.0)
                .w(0.0)
                .h_full()
                .gap(4.0)
                .center()
                .press(t.press)
                .child(
                    row()
                        .w(56.0)
                        .h(30.0)
                        .radius(15.0)
                        .center()
                        .fill(if on { color.alpha(0.22) } else { rune::Color::TRANSPARENT })
                        .child(rune::icon(glyph, 20.0).color(if on { color } else { t.text_secondary })),
                )
                .child(text(name).font(rune::tok::type_::LABEL).color(if on { t.text } else { t.text_secondary }))
                .on_press(move |s: &mut State| go(s, screen)),
        );
    }
    bar
}

impl Screen {
    /// The sidebar icon, and its colour: each screen has its own.
    fn icon(self) -> (&'static rune::Icon, rune::Color) {
        use rune::Color;
        match self {
            Screen::Today => (&icons::TODAY, ui::ink(Color::srgb(0x5AA8FF))),
            Screen::Plan => (&icons::PLANS, ui::ink(Color::srgb(0x3CCFC0))),
            Screen::Workouts => (&icons::WORKOUTS, ui::ink(Color::srgb(0xFF9F43))),
            Screen::Routines => (&icons::ROUTINES, ui::ink(Color::srgb(0xB18CFF))),
            Screen::Exercises => (&icons::EXERCISES, ui::ink(Color::srgb(0x5BD67A))),
            Screen::History => (&icons::HISTORY, ui::ink(Color::srgb(0xFF6FA8))),
            Screen::Settings => (&icons::SETTINGS, ui::ink(Color::srgb(0xA0A7B4))),
        }
    }
}

/// The sidebar: an icon and name per screen, or just the icons when collapsed. Every item
/// has a tooltip.
fn sidebar(s: &State) -> El {
    let t = ui::theme();
    // A narrow window gets the icons only, as a rail; the toggle can't open it.
    let forced = s.window_w < ui::RAIL_BELOW;
    let mini = s.sidebar_min || forced;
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
    nav = nav.child(if forced {
        row().h(28.0)
    } else if mini {
        row().h(28.0).center().child(toggle)
    } else {
        row().h(28.0).center_y().child(text("Dekiru").font(ui::H2).color(t.text)).child(rune::spacer()).child(toggle)
    });
    nav = nav.child(rune::el().h(12.0));
    for (screen, name) in Screen::NAV {
        nav = nav.child(nav_item(s, screen, name));
    }
    nav.child(rune::spacer()).child(nav_item(s, Screen::Settings, "Settings"))
}

fn nav_item(s: &State, screen: Screen, name: &'static str) -> El {
    let t = ui::theme();
    let mini = s.sidebar_min || s.window_w < ui::RAIL_BELOW;
    let on = s.screen.nav() == screen;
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
        .on_press(move |s: &mut State| go(s, screen))
        .child(rune::icon(glyph, 18.0).color(color));
    if mini {
        item = item.center();
    } else {
        item = item.child(text(name).font(rune::tok::type_::TITLE).color(if on { t.text } else { t.text_secondary }));
    }
    item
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
        a.send(&mut s.data, EventKind::StartSet { side: None, count_in: 0 });
        a.send(&mut s.data, EventKind::EndSet { reps: None, kg: None });
    }
    a.send(&mut s.data, EventKind::StartSet { side: None, count_in: 0 });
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

/// Whether the screen should stay on (a workout is running), for hosts whose keep-awake Rune
/// doesn't drive yet: Android's activity reads it.
pub static KEEP_AWAKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The voice coach wants the microphone (listening is on): Android's activity asks for the
/// permission, and answers in [`MIC`].
pub static WANTS_MIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The microphone permission, as Android's activity last said: 0 not asked yet, 1 allowed,
/// 2 refused.
pub static MIC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Opens the app's window (the desktop) or screen (Android) and runs it until it closes.
pub fn run() {
    let spec = AppSpec {
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        // As narrow as a phone, so the window can show what Android will.
        min_size: Some((360.0, 560.0)),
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
            ("workouts-filter-sheet", |s| {
                s.screen = Screen::Workouts;
                s.stage_filter = vec!["base".into()];
                s.picker = Some(editors::Pick::Filters);
            }),
            ("edit-stage-sheet", |s| {
                s.screen = Screen::Workouts;
                if let Ok(w) = s.data.store.workout("basics-a-1") {
                    s.editor = Some(editors::edit_workout(&w, false));
                }
                s.picker = Some(editors::Pick::Stage);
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
                    a.send(&mut s.data, EventKind::StartSet { side: None, count_in: 0 });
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
            ("plan-reset-confirm", |s| {
                s.start_next();
                if let Some(a) = s.active.as_mut() {
                    let mut evs = Vec::new();
                    for _ in 0..30 {
                        evs.push(EventKind::StartSet { side: None, count_in: 0 });
                        evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                    }
                    for e in evs {
                        a.send(&mut s.data, e);
                    }
                    a.send(&mut s.data, EventKind::Finish { effort: Some(4), feel: None, notes: None });
                }
                s.end_session();
                s.screen = Screen::Plan;
                s.plan_view = s.data.plan.as_ref().map(|p| p.id.clone());
                s.armed = Some("plan-reset".into());
            }),
            ("plan-repeat-week", |s| {
                s.screen = Screen::Plan;
                let id = s.data.plan.as_ref().map(|p| p.id.clone()).unwrap_or_default();
                screens::repeat_week(s, &id, 1);
                s.plan_view = Some(id);
            }),
            ("plan-remove-week-confirm", |s| {
                s.screen = Screen::Plan;
                let id = s.data.plan.as_ref().map(|p| p.id.clone()).unwrap_or_default();
                screens::repeat_week(s, &id, 1);
                s.plan_view = Some(id);
                s.armed = Some("rm-week-3".into());
            }),
            ("today-skipped", |s| {
                let n = s.data.plan.as_ref().and_then(|p| dekiru_core::rules::on_day(p, s.data.plan_start, data::today()).first().map(|x| x.ordinal));
                screens::skip(s, n.unwrap_or(1));
                s.screen = Screen::Today;
            }),
            ("today-missed", |s| {
                // Week 1 started three weeks ago, with only its first session done.
                let id = s.data.plan.as_ref().map(|p| p.id.clone()).unwrap_or_default();
                let monday = dekiru_core::model::monday_of(data::today()) - 21;
                s.data.store.set_plan_start(&id, monday).ok();
                s.data.refresh();
                s.start_next();
                if let Some(a) = s.active.as_mut() {
                    a.send(&mut s.data, EventKind::Finish { effort: Some(4), feel: None, notes: None });
                }
                s.end_session();
                s.screen = Screen::Today;
            }),
            ("today-reschedule", |s| {
                s.screen = Screen::Today;
                s.picker = Some(editors::Pick::Reschedule(1));
            }),
            ("workout-planned-next", |s| {
                s.screen = Screen::Workouts;
                s.workout = Some("basics-a-1".into());
            }),
            ("player-classic", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..6 {
                    evs.push(EventKind::StartSet { side: None, count_in: 0 });
                    evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                }
                evs.push(EventKind::StartSet { side: None, count_in: 0 });
                scene_events(s, &evs, -20_000);
                s.look = player_view::Look::Classic;
            }),
            ("player-clock", |s| {
                s.start_adhoc("basics-a-1");
                scene_events(s, &[EventKind::StartSet { side: None, count_in: 0 }], -12_000);
                s.look = player_view::Look::Clock;
            }),
            ("player-view-menu", |s| {
                s.start_adhoc("basics-a-1");
                s.look_menu = true;
            }),
            ("player-rest-video", |s| {
                seed_history(s);
                to_first_rest(s, "squat-press-4");
                s.look = player_view::Look::Video;
            }),
            ("player-rest-clock", |s| {
                seed_history(s);
                to_first_rest(s, "squat-press-4");
                s.look = player_view::Look::Clock;
            }),
            ("player-work", |s| {
                s.start_adhoc("basics-a-1");
                scene_events(s, &[EventKind::StartSet { side: None, count_in: 0 }], 0);
            }),
            ("player-count-in", |s| {
                s.start_adhoc("basics-a-1");
                // Started 1 s ago: 2 s of the count-in to go.
                scene_events(s, &[EventKind::start_set()], -39_000);
            }),
            ("player-rest", |s| {
                s.start_adhoc("basics-a-1");
                scene_events(s, &[EventKind::StartSet { side: None, count_in: 0 }, EventKind::EndSet { reps: None, kg: None }], 0);
            }),
            ("player-row", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..6 {
                    evs.push(EventKind::StartSet { side: None, count_in: 0 });
                    evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                }
                evs.push(EventKind::StartSet { side: None, count_in: 0 });
                evs.push(EventKind::SwitchSide { side: None });
                scene_events(s, &evs, 0);
            }),
            ("player-circuit", |s| {
                s.start_adhoc("circuit-a-1");
                scene_events(s, &[EventKind::StartSet { side: None, count_in: 0 }], -25_000);
            }),
            ("player-feedback", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..9 {
                    evs.push(EventKind::StartSet { side: None, count_in: 0 });
                    evs.push(EventKind::EndSet { reps: Some(10), kg: None });
                }
                scene_events(s, &evs, 0);
            }),
            ("player-done", |s| {
                s.start_adhoc("basics-a-1");
                let mut evs = Vec::new();
                for _ in 0..9 {
                    evs.push(EventKind::StartSet { side: None, count_in: 0 });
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
            a.send(data, EventKind::StartSet { side: None, count_in: 0 });
            a.send(data, EventKind::EndSet { reps: None, kg: None });
            a.send(data, EventKind::LogReps { reps: Some(9), kg: None, exercise: None, set: None });
            guard += 1;
            assert!(guard < 100);
        }
        a.send(data, EventKind::Finish { effort: Some(4), feel: None, notes: None });
    }

    #[test]
    fn a_bell_outside_the_range_shows_and_can_be_stepped_past() {
        let mut s = init_with(temp_data("bells"));
        s.start_next();
        let a = s.active.as_ref().expect("started");
        let ex = a.session.exercises.iter().position(|e| e.id == "deadlift").expect("deadlift in the first workout");
        assert_eq!(a.session.exercises[ex].range, Some([8, 8]));
        assert_eq!(a.bell_choices(ex, None), vec![6, 8, 10]);
        assert_eq!(a.bell_choices(ex, Some(8)), vec![6, 8, 10]);
        // Heavier than offered: it shows, with the next size up to step to.
        assert_eq!(a.bell_choices(ex, Some(12)), vec![6, 8, 10, 12, 14]);
        assert_eq!(a.bell_choices(ex, Some(4)), vec![4, 6, 8, 10]);
        // A size no list has still shows.
        assert!(a.bell_choices(ex, Some(30)).contains(&30));
    }

    #[test]
    fn starting_a_plan_over_keeps_history() {
        let mut s = init_with(temp_data("reset"));
        s.start_next();
        let a = s.active.as_mut().expect("started");
        play_all(a, &mut s.data);
        s.end_session();
        assert_eq!(s.data.done, vec![1]);
        let runs = s.data.history.len();
        screens::start_plan_over(&mut s);
        assert!(s.data.done.is_empty(), "the plan is back at its first session");
        assert!(s.data.plan_reset.is_some());
        assert_eq!(s.data.history.len(), runs, "history is kept");
        let next = dekiru_core::rules::next_session(s.data.plan.as_ref().unwrap(), &s.data.done).unwrap();
        assert_eq!(next.ordinal, 1);
        // The next planned workout counts again.
        s.start_next();
        let a = s.active.as_mut().unwrap();
        assert_eq!(a.plan_session, Some(1));
        play_all(a, &mut s.data);
        s.end_session();
        assert_eq!(s.data.done, vec![1]);
        assert_eq!(s.data.history.len(), runs + 1);
    }

    #[test]
    fn skipping_and_rescheduling_move_only_the_one_session() {
        let mut s = init_with(temp_data("skip"));
        let plan = s.data.plan.clone().unwrap();
        let name = |s: &State| {
            let p = s.data.plan.clone().unwrap();
            let n = dekiru_core::rules::next_session(&p, &s.data.passed()).unwrap();
            format!("{} {} {}", n.week, n.day, n.workout.id)
        };
        let first = plan.sessions()[0].workout.id.clone();
        let second = plan.sessions()[1].workout.id.clone();
        assert_eq!(name(&s), format!("1 Mon {first}"));
        screens::skip(&mut s, 1);
        assert_eq!(name(&s), format!("1 Wed {second}"), "skipping moves on to the next");
        assert!(s.data.done.is_empty(), "a skip is not done");
        screens::undo(&mut s);
        assert_eq!(name(&s), format!("1 Mon {first}"));
        // Monday's session goes to Thursday; Wednesday's keeps its day and comes first.
        let thursday = s.data.plan_start + 3;
        screens::reschedule(&mut s, 1, thursday);
        assert_eq!(name(&s), format!("1 Wed {second}"));
        let p = s.data.plan.clone().unwrap();
        assert_eq!(p.weeks[0].on("Thu"), Some(first.as_str()));
        assert!(p.weeks[0].on("Mon").is_none());
        assert_eq!(p.weeks[1..], plan.weeks[1..], "nothing else moves");
        screens::undo(&mut s);
        assert_eq!(s.data.plan.as_ref().unwrap().weeks, plan.weeks, "undo puts it back on Monday");
    }

    #[test]
    fn after_a_break_missed_sessions_go_at_once() {
        let mut s = init_with(temp_data("break"));
        let id = s.data.plan.as_ref().unwrap().id.clone();
        let start = s.data.plan_start - 21; // three weeks ago
        s.data.store.set_plan_start(&id, start).unwrap();
        s.data.refresh();
        let missed = |s: &State| dekiru_core::rules::missed(s.data.plan.as_ref().unwrap(), s.data.plan_start, data::today(), &s.data.passed()).len();
        let before = missed(&s);
        assert!(before >= 9);
        screens::skip_missed(&mut s);
        assert_eq!(missed(&s), 0);
        assert_eq!(s.data.skipped.len(), before);
        screens::undo(&mut s);
        assert_eq!(missed(&s), before, "undo brings them all back");
        screens::resume_today(&mut s);
        assert_eq!(missed(&s), 0, "picking up from today moves the dates instead");
        assert!(s.data.skipped.is_empty());
        screens::undo(&mut s);
        assert_eq!(s.data.plan_start, start);
    }

    #[test]
    fn a_new_plan_starts_with_nothing_missed() {
        let plan = init_with(temp_data("start")).data.plan.unwrap();
        // Days since 1970-01-01: Mon 21 Dec 2026 is 20808.
        let (mon, tue, sat) = (20_808, 20_809, 20_813);
        assert_eq!(data::default_start(&plan, &[], mon), mon, "on Monday, week 1 is this week");
        assert_eq!(data::default_start(&plan, &[], tue), mon + 7, "Monday's session has gone: week 1 is next week");
        assert_eq!(data::default_start(&plan, &[], sat), mon + 7);
        // Week 1 done: on Monday of the next week, week 2 is this week.
        assert_eq!(data::default_start(&plan, &[1, 2, 3], mon + 7), mon);
        assert_eq!(data::parse_day("2026-12-21"), Some(mon));
        assert_eq!(data::day_text(sat), "Sat 26 Dec");
        assert_eq!(data::week_text(mon + 7), "28 Dec – 3 Jan");
    }

    #[test]
    fn the_coach_speaks_with_supertonic_voice_1_by_default() {
        let s = init_with(temp_data("voice"));
        assert!(s.voice.engine == voice::Engine::Supertonic && s.voice.voice == 0);
        assert_eq!(s.voice.engine.voices()[s.voice.voice].name, "1");
    }

    #[test]
    fn editing_a_plan_keeps_progress_with_its_weeks() {
        let mut s = init_with(temp_data("edit-plan"));
        screens::skip(&mut s, 4); // week 2, Monday
        let plan = s.data.plan.clone().unwrap();
        let mut ed = editors::edit_plan(&plan);
        if let editors::Editor::Plan(p) = &mut ed {
            p.weeks.remove(0);
        }
        s.editor = Some(ed);
        editors::save_plan(&mut s);
        assert_eq!(s.data.plan.as_ref().unwrap().weeks.len(), plan.weeks.len() - 1);
        assert_eq!(s.data.skipped, vec![1], "the skip moved up with its week");
    }

    #[test]
    fn a_plan_made_active_again_gets_fresh_dates() {
        let mut s = init_with(temp_data("reactivate"));
        let id = s.data.plan.as_ref().unwrap().id.clone();
        s.data.store.set_plan_start(&id, s.data.plan_start - 70).unwrap(); // ten weeks ago
        screens::make_active(&mut s, &id);
        let plan = s.data.plan.clone().unwrap();
        assert!(dekiru_core::rules::missed(&plan, s.data.plan_start, data::today(), &[]).is_empty());
    }

    #[test]
    fn back_closes_one_layer_at_a_time_and_never_leaves_a_workout() {
        let mut s = init_with(temp_data("back"));
        assert!(!back(&mut s), "on Today, Back is Android's: it puts the app away");
        s.screen = Screen::Workouts;
        s.workout = Some("basics-a-1".into());
        s.picker = Some(editors::Pick::Filters);
        assert!(back(&mut s));
        assert!(s.picker.is_none() && s.workout.is_some(), "the sheet goes first");
        assert!(back(&mut s));
        assert!(s.workout.is_none() && s.screen == Screen::Workouts, "then the workout's page");
        assert!(back(&mut s));
        assert!(s.screen == Screen::Today, "then Today");
        // An editor asks once before it drops its changes.
        let plan = s.data.plan.clone().unwrap();
        s.editor = Some(editors::edit_plan(&plan));
        assert!(back(&mut s));
        assert!(s.editor.is_some());
        assert!(back(&mut s));
        assert!(s.editor.is_none());
        // A workout stays on screen, whatever Back is pressed.
        s.start_adhoc("basics-a-1");
        for _ in 0..3 {
            assert!(back(&mut s));
        }
        assert!(s.active.is_some());
    }

    #[test]
    fn the_player_view_is_kept() {
        let path = std::env::temp_dir().join(format!("dekiru-test-look-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = init_with(Data::open_at(&path).expect("open"));
        assert_eq!(s.look, player_view::Look::Video, "the video view by default");
        player_view::set_look(&mut s, player_view::Look::Clock);
        drop(s);
        let s = init_with(Data::open_at(&path).expect("reopen"));
        assert_eq!(s.look, player_view::Look::Clock);
        let mut l = player_view::Look::Video;
        for _ in 0..3 {
            l = l.next();
        }
        assert_eq!(l, player_view::Look::Video, "V goes round all three");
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
        a.send(&mut s.data, EventKind::StartSet { side: None, count_in: 0 });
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
