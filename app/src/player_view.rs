//! The session player, one column as on a phone: the set (picture, target, clock), or the rest
//! (the clock, logging the set just done, and what comes next). The buttons that move the session
//! on sit in a bar pinned to the bottom, in thumb reach, while the page above them scrolls.
//!
//! A set has three views (`Look`), picked from the icon in the header and kept for next time:
//! the video large, the picture with the details under it, or the clock alone.

use crate::State;
use crate::active::{Active, Media};
use crate::data::{Data, mmss, now_ms};
use crate::ui::{self, Kind, big_button, button, chip, label, muted};
use dekiru_core::player::{EventKind, Phase, Side};
use rune::tok::{radius, type_};
use rune::{Color, Cx, El, SurfaceFit, col, el, row, spacer, text};

/// Space bar: start the set, or mark it done.
pub fn primary_action(a: &mut Active, data: &mut Data) {
    match a.state.phase {
        Phase::Ready | Phase::Rest => a.send(data, EventKind::start_set()),
        Phase::Work => a.send(data, EventKind::EndSet { reps: None, kg: None }),
        _ => {}
    }
}

fn act(kind: EventKind) -> impl Fn(&mut State) + 'static {
    move |s: &mut State| {
        if let Some(a) = s.active.as_mut() {
            a.send(&mut s.data, kind.clone());
            a.sync_media(&s.data, s.images.as_ref());
        }
    }
}

/// The player is one column, as on a phone; a wide window centres it.
const COLUMN: f32 = 520.0;

/// How the player lays out a set.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Look {
    /// The demo across the column, about half the screen; the name and clock in a band under it.
    #[default]
    Video,
    /// A smaller picture, then the name and target, then the clock.
    Classic,
    /// No picture: the clock first, and large.
    Clock,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Video, Look::Classic, Look::Clock];

    fn key(self) -> &'static str {
        match self {
            Look::Video => "video",
            Look::Classic => "classic",
            Look::Clock => "clock",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Look::Video => "Video",
            Look::Classic => "Classic",
            Look::Clock => "No video",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Look::Video => "The demo large, the clock under it",
            Look::Classic => "Picture, details and the clock card",
            Look::Clock => "The clock first and large",
        }
    }

    fn icon(self) -> &'static rune::Icon {
        match self {
            Look::Video => &crate::icons::LOOK_VIDEO,
            Look::Classic => &crate::icons::LOOK_CLASSIC,
            Look::Clock => &crate::icons::LOOK_CLOCK,
        }
    }

    pub fn next(self) -> Look {
        match self {
            Look::Video => Look::Classic,
            Look::Classic => Look::Clock,
            Look::Clock => Look::Video,
        }
    }

    pub fn load(store: &dekiru_store::Store) -> Look {
        let key = store.pref("player.view");
        Look::ALL.into_iter().find(|l| Some(l.key()) == key.as_deref()).unwrap_or_default()
    }
}

/// Switches the view and keeps it for the next workout.
pub fn set_look(s: &mut State, look: Look) {
    s.look = look;
    s.look_menu = false;
    s.data.store.set_pref("player.view", look.key()).ok();
}

pub fn view(s: &State, a: &Active, _cx: &mut Cx<State>) -> El {
    let t = ui::theme();
    let now = now_ms();
    let st = &a.state;
    let total = a.session.steps.len();

    // Once the work is over the view and End have nothing to do; the mic stays for rating effort.
    let over = matches!(st.phase, Phase::Feedback | Phase::Done);
    let mut top = row()
        .key("player-header")
        .h(52.0)
        .px(16.0)
        .gap(6.0)
        .center_y()
        .child(text(a.session.name.clone()).font(ui::H2).color(t.text).truncate().shrink())
        .child(spacer());
    if st.phase != Phase::Done {
        top = top.child(mic(s));
    }
    if !over {
        top = top.child(look_button(s)).child(button("end", "End", Kind::Quiet).h(40.0).on_press(|s: &mut State| s.confirm_end = !s.confirm_end));
    }
    let status = col()
        .key("player-progress")
        .gap(6.0)
        .px(16.0)
        .pb(10.0)
        .child(row().gap(8.0).center_y().child(label(format!("Step {} of {total}", (st.i + 1).min(total)))).child(spacer()).child(heard_line(s)))
        .child(progress(st.logs.len(), total));
    let mut header = col().fill(t.card).child(top).child(status);
    if s.confirm_end {
        header = header.child(
            row()
                .key("end-confirm")
                .gap(8.0)
                .px(16.0)
                .pb(12.0)
                .center_y()
                .flex_wrap()
                .child(label("End now? Logged sets are kept."))
                .child(spacer())
                .child(button("end-yes", "End session", Kind::Primary).h(ui::TOUCH).on_press(|s: &mut State| s.end_session()))
                .child(button("end-no", "Keep going", Kind::Plain).h(ui::TOUCH).on_press(|s: &mut State| s.confirm_end = false)),
        );
    }

    let body = match st.phase {
        Phase::Feedback => feedback(a),
        Phase::Done => done(a),
        Phase::Idle => col().center().child(muted("This workout has no exercises.")),
        Phase::Rest => rest_view(s, a, now),
        _ => set_view(s, a, now),
    };
    let page = col().key("page").w_full().max_w(COLUMN).gap(16.0).padding(16.0).child(body);
    let mut scroller = col().key("player-scroll").w_full().grow(1.0).min_h(0.0).items_center().scroll(rune::ScrollSpec::default());
    // In the Video view the demo runs to the column's edges, above the padded page.
    if look(s, a) == Look::Video
        && matches!(st.phase, Phase::Ready | Phase::Work)
        && let Some(band) = video_band(s, a)
    {
        scroller = scroller.child(band);
    }
    let mut player = col().key("player").w_full().h_full().child(header).child(scroller.child(page));
    if let Some(bar) = action_bar(a) {
        player = player.child(col().key("action-bar").w_full().items_center().fill(t.card).border(1.0, t.card_border).child(bar.w_full().max_w(COLUMN)));
    }
    if s.look_menu {
        player = player
            .child(el().key("look-scrim").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45)).on_press(|s: &mut State| s.look_menu = false));
        player = player.child(look_menu(s));
    }
    player
}

/// The view a set is shown in: the one picked, or Classic's layout for an exercise with no
/// picture to make large.
fn look(s: &State, a: &Active) -> Look {
    match s.look {
        Look::Video if matches!(a.media(&s.data), Media::Text) => Look::Classic,
        l => l,
    }
}

/// The header's view icon: shows the view that is on, and opens the menu of views.
fn look_button(s: &State) -> El {
    let t = ui::theme();
    let open = s.look_menu;
    row()
        .key("look")
        .role("button")
        .label(format!("View: {}. Change view", s.look.name()))
        .help(format!("View: {} (V for the next one)", s.look.name()))
        .focusable(true)
        .size(40.0, 40.0)
        .center()
        .radius(radius::MD)
        .fill(if open { ui::accent().alpha(0.22) } else { Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.press)
        .child(rune::icon(s.look.icon(), 20.0).color(if open { ui::accent() } else { t.text_secondary }))
        .on_press(|s: &mut State| s.look_menu = !s.look_menu)
}

/// The menu of views, under the header's icon at the right; choosing one keeps it.
fn look_menu(s: &State) -> El {
    let t = ui::theme();
    const W: f32 = 300.0;
    let x = (s.window_w - 8.0 - W).max(8.0);
    let mut menu = col()
        .key("look-menu")
        .role("menu")
        .label("Player view")
        .absolute(x, 52.0)
        .w(W)
        .gap(2.0)
        .padding(8.0)
        .radius(16.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(8.0, 24.0, Color::BLACK.alpha(0.5))
        .child(label("PLAYER VIEW").px(10.0).pt(4.0).pb(4.0));
    for l in Look::ALL {
        let on = s.look == l;
        menu = menu.child(
            row()
                .key(format!("look-{}", l.key()))
                .role("menuitemradio")
                .label(l.name())
                .checked(on)
                .focusable(true)
                .w_full()
                .min_h(56.0)
                .px(10.0)
                .gap(12.0)
                .center_y()
                .radius(12.0)
                .fill(if on { ui::accent().alpha(0.14) } else { Color::TRANSPARENT })
                .hover(t.hover)
                .press(t.press)
                .child(rune::icon(l.icon(), 20.0).color(if on { ui::accent() } else { t.text }))
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(l.name()).font(type_::TITLE).color(t.text))
                        .child(text(l.about()).font(type_::LABEL).color(t.text_secondary).wrap()),
                )
                .child(if on { text("✓").font(ui::H2).color(ui::accent()) } else { el() })
                .on_press(move |s: &mut State| set_look(s, l)),
        );
    }
    menu.child(muted("Kept for your next workouts.").px(10.0).pt(4.0).pb(4.0))
}

/// The Video view's demo: across the column, about half the screen tall. Nothing is laid over
/// it, so no caption or move in the demo is hidden.
fn video_band(s: &State, a: &Active) -> Option<El> {
    let h = (s.window_h * 0.48).clamp(200.0, 480.0);
    // Square on a phone, where it meets the screen's edges; rounded in a wide window's column.
    let r = if s.window_w > COLUMN { radius::LG } else { 0.0 };
    let m = media(s, a, r)?;
    let band = col().key("video-band").w_full().h(h).child(m.w_full().h_full());
    Some(if r > 0.0 { col().w_full().max_w(COLUMN).px(16.0).pt(16.0).child(band) } else { band.max_w(COLUMN) })
}

/// The bar at the bottom: the big button for the phase (with the side switch, or more rest), then
/// pause, skip and undo. None once the sets are done: those screens have their own buttons.
fn action_bar(a: &Active) -> Option<El> {
    let st = &a.state;
    let main = match st.phase {
        Phase::Ready | Phase::Work => set_controls(a),
        Phase::Rest => {
            let step = a.session.steps.get(st.i)?;
            let mut go = row().gap(8.0).child(
                big_button("next-set", if step.auto { "Start now" } else { "Start next set" }, Kind::Primary).grow(1.0).on_press(act(EventKind::start_set())),
            );
            if !st.rest_manual(&a.session) {
                go = go.child(big_button("add-rest", "+30 s", Kind::Plain).w(96.0).min_w(96.0).on_press(act(EventKind::AddRest { seconds: Some(30) })));
            }
            go
        }
        _ => return None,
    };
    Some(col().gap(6.0).px(16.0).pt(10.0).pb(12.0).child(main).child(small_controls(a)))
}

/// "Heard “done twelve” · set done, 12 reps", for a few seconds after a phrase.
fn heard_line(s: &State) -> El {
    if let Some(crate::voice::Status::Failed(e)) = s.coach.as_ref().map(|c| c.status()) {
        return text(e).font(type_::LABEL).color(ui::danger()).truncate();
    }
    match &s.heard {
        Some((text_heard, outcome, _)) => row()
            .key("heard")
            .gap(6.0)
            .center_y()
            .shrink()
            .min_w(0.0)
            .child(label(format!("Heard “{text_heard}”")).truncate().shrink())
            .child(chip(outcome.clone(), if outcome == "not a command" || outcome == "not now" { ui::warn() } else { ui::good() })),
        None => el(),
    }
}

/// What the mic button's waveform shows.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    /// Flat dots: voice off, starting, failed or not allowed.
    Still,
    /// Waiting for you: low dots with a wave running across them.
    Listening,
    /// The coach talking, or you: bars as loud as the voice has been lately, newest on the right.
    Voice([f32; 5]),
}

/// The mic button's waveform: five bars, coloured by who has the floor (the coach in the accent,
/// you in green), the same size whatever they show so the word under them never shifts.
///
/// While someone speaks the bars follow the voice's loudness, sent by the voice worker about 14
/// times a second, springing between readings. While listening, the wave is Rune's renderer's own
/// loop at a low frame rate, so a long wait costs the app no redraws and the phone little.
fn waveform(shows: Shows, color: Color) -> El {
    const DOT: f32 = 3.0;
    const TALL: f32 = 18.0;
    const WAVE: &[rune::Beat] = &[
        rune::Beat::new(0.0).opacity(0.45),
        rune::Beat::new(0.35).opacity(1.0).translate(0.0, -3.0),
        rune::Beat::new(0.7).opacity(0.45),
        rune::Beat::new(2.0).opacity(0.45),
    ];
    let bar = || el().w(3.0).radius(1.5).fill(color);
    let key = match shows {
        Shows::Still => "still",
        Shows::Listening => "listening",
        Shows::Voice(_) => "voice",
    };
    (0..5).fold(row().key(key).h(22.0).gap(3.0).center_y(), |r, i| {
        r.child(match shows {
            Shows::Still => bar().h(DOT),
            // Paced at 12 frames a second: plenty for dots, and a long wait stays cheap.
            Shows::Listening => bar().h(DOT).looping(rune::LoopSpec::sequence(rune::Sequence::new(WAVE).delay(i as f64 * 0.18).repeating()).fps(12.0)),
            Shows::Voice(levels) => bar().animated_height(DOT + levels[i] * (TALL - DOT), rune::Spring::SNAPPY),
        })
    })
}

/// The coach's state, and a press to turn listening on or off.
fn mic(s: &State) -> El {
    let t = ui::theme();
    // A build without the voice coach (Android, for now) has no mic to offer.
    if !cfg!(feature = "voice") {
        return el();
    }
    if let Some(d) = &s.download {
        let p = d.lock().unwrap().clone();
        let pct = (p.done * 100).checked_div(p.total).unwrap_or(0);
        return chip(format!("Downloading voice {pct}%"), ui::accent()).key("mic");
    }
    if !crate::talk::available(s) {
        let mb: u32 = crate::talk::missing(s).iter().map(|p| p.mb).sum();
        return button("mic", "Set up voice", Kind::Plain)
            .h(40.0)
            .help(format!("Download the voice models ({mb} MB, once) so the coach can talk and listen"))
            .on_press(crate::talk::download);
    }
    let denied = s.voice.listen && s.coach.as_ref().is_some_and(|c| c.shared.lock().unwrap().mic_denied);
    let off = t.text_secondary.alpha(0.6);
    let (word, color, shows) = match &s.coach {
        None => ("Voice off", off, Shows::Still),
        Some(c) => {
            let g = c.shared.lock().unwrap();
            match &g.status {
                crate::voice::Status::Loading => ("Starting…", off, Shows::Still),
                crate::voice::Status::Failed(_) => ("Voice failed", ui::danger(), Shows::Still),
                crate::voice::Status::Ready if g.speaking => ("Speaking", ui::accent(), Shows::Voice(g.levels)),
                crate::voice::Status::Ready if g.mic_denied && s.voice.listen => ("Mic not allowed", ui::warn(), Shows::Still),
                crate::voice::Status::Ready if g.hearing => ("Hearing you", ui::good(), Shows::Voice(g.levels)),
                crate::voice::Status::Ready if s.voice.listen => ("Listening", ui::good(), Shows::Listening),
                crate::voice::Status::Ready => ("Cues only", off, Shows::Still),
            }
        }
    };
    let tip = match s.coach.as_ref().map(|c| c.status()) {
        Some(crate::voice::Status::Failed(e)) => format!("{e}. Press to try again"),
        _ if denied => "The coach can't hear you: press to be asked again, or allow the microphone in Android's settings for Dekiru".into(),
        _ if s.voice.listen => "Voice commands are on. Press to turn them off (or press M)".into(),
        _ => "Press to turn voice commands on (or press M)".into(),
    };
    col()
        .key("mic")
        .role("button")
        .label(word)
        .help(tip)
        .focusable(true)
        .h(44.0)
        .w(84.0)
        .gap(1.0)
        .center()
        .radius(radius::MD)
        .hover(t.hover)
        .child(waveform(shows, color))
        .child(text(word).font(ui::CAPTION).color(t.text_secondary).truncate())
        .on_press(|s: &mut State| {
            if matches!(s.coach.as_ref().map(|c| c.status()), Some(crate::voice::Status::Failed(_))) {
                // Try again from scratch, on whatever mic and speaker are there now.
                s.coach = None;
                if let Some(a) = s.active.as_mut() {
                    a.mouth = None;
                }
                crate::talk::ensure(s);
                return;
            }
            // The microphone was refused: ask again rather than turning listening off.
            if let Some(c) = s.coach.as_ref().filter(|c| s.voice.listen && c.shared.lock().unwrap().mic_denied) {
                c.listen(true);
                return;
            }
            s.voice.listen = !s.voice.listen;
            if s.coach.is_none() {
                s.voice.cues = true;
            }
            s.voice.save(&mut s.data.store);
            crate::talk::ensure(s);
        })
}

fn progress(done: usize, total: usize) -> El {
    let f = if total == 0 { 0.0 } else { done as f32 / total as f32 };
    bar(f, ui::accent()).key("progress")
}

/// A thin bar, `f` of it filled.
fn bar(f: f32, color: Color) -> El {
    let t = ui::theme();
    el().w_full().h(6.0).radius(3.0).fill(t.control_track).child(el().w_frac(f.clamp(0.0, 1.0)).h(6.0).radius(3.0).fill(color))
}

/// The exercise on now (or up now), as the view has it: what it is, what to aim for and the
/// clock, with the picture large (in a band above, see `video_band`), small, or not at all.
fn set_view(s: &State, a: &Active, now: i64) -> El {
    let t = ui::theme();
    let Some(ex) = a.current_exercise() else { return el() };
    let st = &a.state;
    let step = &a.session.steps[st.i];
    let p = phase_info(a, now);
    let target = target_line(a, ex, step);
    let mut c = col().key("set").gap(14.0);
    match look(s, a) {
        Look::Video => {
            // The name and target beside the clock, then the clock's bar.
            let mut clock = col().items_end().gap(2.0).child(text(p.word.to_uppercase()).font(type_::SECTION).color(p.color));
            if let Some(time) = &p.clock {
                clock = clock.child(text(time.clone()).font(ui::TIMER_S).color(t.text));
            }
            let mut tags = row().gap(6.0).center_y().flex_wrap();
            for chip_ in chips(a, ex, step) {
                tags = tags.child(chip_);
            }
            let what = col()
                .gap(6.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(ex.name.clone()).font(ui::BIG).color(t.text).wrap())
                .child(tags.child(text(target).font(type_::TITLE).color(t.text_secondary).wrap()));
            c = c.child(row().key("set-band").gap(12.0).items_end().child(what).child(clock));
            if let Some(f) = p.frac {
                c = c.child(bar(f, p.color));
            }
            if let Some(h) = p.hint {
                c = c.child(muted(h));
            }
        }
        Look::Classic => {
            if let Some(m) = media(s, a, radius::LG) {
                c = c.child(m.w_full().max_h(240.0).aspect_fit(4.0 / 3.0).self_center());
            }
            let mut tags = row().gap(8.0).center_y().flex_wrap();
            for chip_ in chips(a, ex, step) {
                tags = tags.child(chip_);
            }
            c = c
                .child(text(ex.name.clone()).font(ui::HERO).color(t.text).wrap())
                .child(tags.child(text(target).font(type_::TITLE).color(t.text).wrap()))
                .child(phase_strip(&p));
        }
        Look::Clock => {
            let mut tags = row().gap(6.0).flex_wrap().center();
            for chip_ in chips(a, ex, step) {
                tags = tags.child(chip_);
            }
            let mut card = col()
                .key("phase")
                .w_full()
                .min_h((s.window_h * 0.36).clamp(220.0, 420.0))
                .gap(10.0)
                .padding(20.0)
                .center()
                .radius(20.0)
                .fill(p.color.alpha(0.12))
                .child(text(p.word.to_uppercase()).font(type_::SECTION).color(p.color));
            if let Some(time) = &p.clock {
                card = card.child(text(time.clone()).font(ui::TIMER_XL).color(t.text));
            }
            if let Some(f) = p.frac {
                card = card.child(bar(f, p.color));
            }
            if let Some(h) = p.hint {
                card = card.child(muted(h));
            }
            c = c
                .child(
                    col()
                        .gap(8.0)
                        .items_center()
                        .child(text(ex.name.clone()).font(ui::HERO).color(t.text).align(rune::Align::Center).wrap())
                        .child(tags)
                        .child(text(target).font(ui::H2).color(t.text_secondary).align(rune::Align::Center).wrap()),
                )
                .child(card);
        }
    }
    if st.phase == Phase::Work && step.rest > 0 && !step.rest_manual && st.i + 1 < a.session.steps.len() {
        c = c.child(auto_box(a));
    }
    c.child(muted(ex.cue.clone())).child(last_time(a, &ex.id)).child(keys_hint())
}

/// The rest: how long is left, front and centre, and what comes next.
fn rest_view(s: &State, a: &Active, now: i64) -> El {
    let st = &a.state;
    let Some(step) = a.session.steps.get(st.i) else { return el() };
    let ex = &a.session.exercises[step.ex];
    // Starting early and more rest are in the bar at the bottom.
    let mut c = col().key("rest").gap(14.0).child(phase_card(a, now)).child(auto_box(a));
    if let Some(r) = rep_picker(a) {
        c = c.child(r);
    }
    if let Some(b) = bell_picker(a) {
        c = c.child(b);
    }
    c.child(up_next(s, a, ex, step, look(s, a))).child(keys_hint())
}

/// "Auto-start the next set": a set starts by itself when its rest ends. Saved for later workouts.
fn auto_box(a: &Active) -> El {
    let t = ui::theme();
    let on = a.auto_next();
    let tick = el()
        .size(20.0, 20.0)
        .radius(radius::SM)
        .center()
        .fill(if on { ui::accent() } else { Color::TRANSPARENT })
        .border(1.5, if on { ui::accent() } else { t.text_secondary });
    let tick = if on { tick.child(text("✓").font(type_::LABEL).color(Color::WHITE)) } else { tick };
    row()
        .key("auto-start")
        .role("checkbox")
        .label("Auto-start the next set")
        .checked(on)
        .focusable(true)
        .help("Start each set by itself when its rest ends. A rest held until you're ready still waits.")
        .gap(10.0)
        .min_h(ui::TOUCH)
        .center_y()
        .radius(radius::MD)
        .hover(t.hover)
        .child(tick)
        .child(text("Auto-start the next set when the rest ends").font(type_::BODY).color(t.text))
        .on_press(|s: &mut State| {
            if let Some(a) = s.active.as_mut() {
                let on = !a.auto_next();
                a.set_auto_start(&mut s.data, on);
            }
        })
}

/// "UP NEXT · Goblet squat · Set 1 of 3 · 8–10 reps · 16 kg", with its picture and cue.
/// What comes after the rest: a large preview in the Video view, a thumbnail in Classic, and no
/// picture in No video.
fn up_next(s: &State, a: &Active, ex: &dekiru_core::session::SessionExercise, step: &dekiru_core::session::Step, look: Look) -> El {
    let t = ui::theme();
    let mut info = col()
        .gap(6.0)
        .grow(1.0)
        .min_w(0.0)
        .child(label("UP NEXT"))
        .child(text(ex.name.clone()).font(ui::BIG).color(t.text).wrap())
        .child(text(target_line(a, ex, step)).font(type_::TITLE).color(t.text).wrap());
    let mut chips = row().gap(6.0).flex_wrap();
    let mut any = false;
    if step.of > 1 {
        chips = chips.child(chip(format!("{} {} of {}", if step.circuit { "Round" } else { "Set" }, step.set, step.of), ui::accent()));
        any = true;
    }
    if step.kind != dekiru_core::model::StepKind::Exercise {
        chips = chips.child(chip(step.kind.label(), crate::screens::kind_color(step.kind)));
        any = true;
    }
    if any {
        info = info.child(chips);
    }
    let mut card = ui::card().key("up-next").gap(12.0);
    let mut top = row().gap(14.0).center_y();
    match (look, media(s, a, radius::MD)) {
        (Look::Video, Some(m)) => card = card.child(m.w_full().h(200.0)),
        (Look::Classic, Some(m)) => top = top.child(m.w(112.0).h(112.0)),
        _ => {}
    }
    card.child(top.child(info)).child(last_time(a, &ex.id)).child(muted(ex.cue.clone()))
}

/// The exercise's video or picture, if it has one, its corners rounded by `r`.
fn media(s: &State, a: &Active, r: f32) -> Option<El> {
    let area = el().key("media").radius(r).fill(Color::BLACK).clip_rounded(r);
    match a.media(&s.data) {
        Media::Video(p) => Some(area.child(el().key("video").w_full().h_full().video(p, SurfaceFit::Fit))),
        Media::Image(img) => Some(area.child(el().key("image").w_full().h_full().pixels_fit(img.pixels(), SurfaceFit::Fit))),
        Media::Text => None,
    }
}

/// The set count, the bell to use, the side and the kind of step, as tags.
fn chips(a: &Active, ex: &dekiru_core::session::SessionExercise, step: &dekiru_core::session::Step) -> Vec<El> {
    let st = &a.state;
    let mut chips = Vec::new();
    if step.of > 1 {
        chips.push(chip(format!("{} {} of {}", if step.circuit { "Round" } else { "Set" }, step.set, step.of), ui::accent()));
    }
    if let Some(k) = a.kg_for(step.ex)
        && ex.range.is_some_and(|[lo, hi]| lo != hi)
    {
        chips.push(chip(format!("Use {k} kg"), ui::good()).help("The bell you picked last, in the workout's range"));
    }
    if ex.two_sides() {
        chips.push(chip(format!("{} side", side_word(st.side)), ui::warn()));
    }
    if step.kind != dekiru_core::model::StepKind::Exercise {
        chips.push(chip(step.kind.label(), crate::screens::kind_color(step.kind)));
    }
    chips
}

/// "8–10 reps · each side · 16 kg · alternate arms".
fn target_line(a: &Active, ex: &dekiru_core::session::SessionExercise, step: &dekiru_core::session::Step) -> String {
    let mut target = Vec::new();
    if let Some(w) = step.work {
        target.push(dekiru_core::model::clock(w));
    } else if let Some([lo, hi]) = ex.reps {
        target.push(if lo == hi { format!("{lo} reps") } else { format!("{lo}–{hi} reps") });
    }
    if ex.two_sides() {
        target.push("each side".into());
    }
    match (a.kg_for(step.ex), &ex.weight) {
        (Some(k), _) => target.push(format!("{k} kg")),
        (None, Some(w)) => target.push(w.clone()),
        _ => {}
    }
    if !ex.note.is_empty() {
        target.push(ex.note.clone());
    }
    target.join(" · ")
}

/// "Last time, 3 days ago: 12 kg × 10, 10, 9".
fn last_time(a: &Active, id: &str) -> El {
    match a.last.get(id) {
        Some(r) => row()
            .key("last-time")
            .gap(8.0)
            .center_y()
            .child(label("LAST TIME"))
            .child(text(r.text()).font(type_::TITLE).color(ui::theme().text))
            .child(muted(crate::screens::ago(r.started))),
        None => muted("First time doing this one."),
    }
}

fn side_word(s: Side) -> &'static str {
    match s {
        Side::Right => "Right",
        Side::Left => "Left",
    }
}

/// The phase as each view shows it: its word and colour (work green, rest blue, an overdue rest
/// amber), the clock (none while ready), how far along, and a line on what happens next.
struct PhaseInfo {
    word: &'static str,
    color: Color,
    clock: Option<String>,
    /// The clock's colour: reddish through a set's count-in, else the text's.
    clock_color: Color,
    frac: Option<f32>,
    hint: Option<&'static str>,
}

fn phase_info(a: &Active, now: i64) -> PhaseInfo {
    let t = ui::theme();
    let st = &a.state;
    let paused = st.paused();
    let manual = st.rest_manual(&a.session);
    let left = st.rest_left(&a.session, now);
    let auto_next = a.session.steps.get(st.i).is_some_and(|x| x.auto);
    let (word, color) = match st.phase {
        Phase::Ready => ("Ready", t.text_secondary),
        Phase::Work | Phase::Rest if paused => ("Paused", ui::warn()),
        Phase::Work => ("Work", ui::good()),
        Phase::Rest if manual => ("Rest · until you're ready", ui::accent()),
        Phase::Rest if left < 0.0 => ("Rest's up", ui::warn()),
        Phase::Rest => ("Rest", ui::accent()),
        _ => ("", t.text_secondary),
    };
    let mut p = PhaseInfo { word, color, clock: None, clock_color: t.text, frac: None, hint: None };
    if st.phase == Phase::Ready {
        p.hint = Some("Start when you're set.");
        return p;
    }
    let count_in = st.count_in_left(now);
    p.clock = Some(match st.phase {
        Phase::Rest if !manual && left < 0.0 => format!("+{}", mmss(-left)),
        // The count-in: below zero, in whole seconds, up to the set's start.
        Phase::Work if count_in > 0.0 => format!("-{}", mmss(count_in.ceil())),
        _ => mmss(a.shown_seconds(now)),
    });
    if count_in > 0.0 {
        p.clock_color = ui::danger();
    }
    if st.phase == Phase::Rest && !manual {
        let total = st.i.checked_sub(1).and_then(|p| a.session.steps.get(p)).map_or(0, |p| p.rest) + st.extra;
        if total > 0 {
            p.frac = Some(1.0 - (left.max(0.0) / f64::from(total)) as f32);
        }
        p.hint = Some(if auto_next {
            "Starts by itself when the rest ends."
        } else if left < 0.0 {
            "Start when you're ready."
        } else {
            "Starts when you say go."
        });
    } else if let Some(w) = a.session.steps.get(st.i).and_then(|x| x.work)
        && st.phase == Phase::Work
    {
        let left = st.work_left(&a.session, now).unwrap_or(0.0).max(0.0);
        p.frac = Some(1.0 - (left / f64::from(w)) as f32);
    }
    p
}

/// The clock card, large: the rest in every view.
fn phase_card(a: &Active, now: i64) -> El {
    let p = phase_info(a, now);
    let mut c = col()
        .key("phase")
        .w_full()
        .gap(6.0)
        .padding(20.0)
        .items_center()
        .radius(radius::LG)
        .fill(p.color.alpha(0.12))
        .child(text(p.word.to_uppercase()).font(type_::SECTION).color(p.color));
    if let Some(clock) = p.clock {
        c = c.child(text(clock).font(ui::TIMER).color(p.clock_color));
    }
    if let Some(f) = p.frac {
        c = c.child(bar(f, p.color));
    }
    if let Some(h) = p.hint {
        c = c.child(muted(h));
    }
    c
}

/// The clock card, short: the phase on the left, the clock on the right (Classic's set).
fn phase_strip(p: &PhaseInfo) -> El {
    let mut top = row().gap(12.0).center_y().child(text(p.word.to_uppercase()).font(type_::SECTION).color(p.color).grow(1.0).min_w(0.0));
    if let Some(clock) = &p.clock {
        top = top.child(text(clock.clone()).font(ui::TIMER_S).color(p.clock_color));
    }
    let mut c = col().key("phase").w_full().gap(8.0).px(16.0).py(12.0).radius(radius::LG).fill(p.color.alpha(0.12)).child(top);
    if let Some(f) = p.frac {
        c = c.child(bar(f, p.color));
    }
    if let Some(h) = p.hint {
        c = c.child(muted(h));
    }
    c
}

/// The big button for the phase, then the side switch.
fn set_controls(a: &Active) -> El {
    let st = &a.state;
    let timed = a.session.steps.get(st.i).is_some_and(|x| x.work.is_some());
    let mut c = col().gap(10.0);
    match st.phase {
        Phase::Ready => c = c.child(big_button("start-set", "Start set", Kind::Primary).w_full().on_press(act(EventKind::start_set()))),
        Phase::Work => {
            c = c.child(if timed {
                big_button("set-done", "End early", Kind::Plain).w_full().on_press(act(EventKind::EndSet { reps: None, kg: None }))
            } else {
                big_button("set-done", "Set done", Kind::Primary).w_full().on_press(act(EventKind::EndSet { reps: None, kg: None }))
            });
            // A timed hold switches by itself after the first side; a set switches when you say.
            if a.current_exercise().is_some_and(|e| e.two_sides()) && !(timed && st.side == Side::Left) {
                c = c.child(
                    big_button("switch", format!("Switch to {}", side_word(st.side.other()).to_lowercase()), Kind::Plain)
                        .w_full()
                        .on_press(act(EventKind::SwitchSide { side: None })),
                );
            }
        }
        _ => {}
    }
    c
}

/// Pause or resume, skip, undo.
fn small_controls(a: &Active) -> El {
    let st = &a.state;
    // Side by side, sharing the bar's width; Resume stands out while paused.
    let even = |b: El| b.h(ui::TOUCH).grow(1.0).w(0.0).px(4.0);
    let mut small = row().key("small-controls").gap(4.0);
    if matches!(st.phase, Phase::Work | Phase::Rest) {
        small = small.child(if st.paused() {
            even(button("resume", "Resume", Kind::Plain)).on_press(act(EventKind::Resume))
        } else {
            even(button("pause", "Pause", Kind::Quiet)).on_press(act(EventKind::Pause))
        });
    }
    small = small.child(even(button("skip", if st.phase == Phase::Rest { "Skip next" } else { "Skip set" }, Kind::Quiet)).on_press(act(EventKind::SkipSet)));
    if !a.events.is_empty() {
        small = small.child(even(button("undo", "Undo", Kind::Quiet)).on_press(act(EventKind::Undo)));
    }
    small
}

/// Keyboard shortcuts, for a window wide enough to have a keyboard; a phone has none.
fn keys_hint() -> El {
    if ui::phone() {
        return el();
    }
    text("Space start / done · type reps, such as 1 2 for 12 · P pause · S skip · R +30 s · Z undo · V view")
        .font(type_::LABEL)
        .color(ui::theme().text_secondary)
        .wrap()
}

/// The bell used for the set just finished, while it can still be changed (until the next set
/// starts). Only for steps with a weight.
/// A rep or bell square: under the 48 dp touch size, so a row holds more, and spaced so a
/// thumb still finds the right one.
const PICK: f32 = 40.0;

fn bell_picker(a: &Active) -> Option<El> {
    let st = &a.state;
    let log = st.last_log()?;
    if log.skipped || !matches!(st.phase, Phase::Rest | Phase::Ready | Phase::Feedback) {
        return None;
    }
    let choices = a.bell_choices(log.ex, log.kg);
    if choices.is_empty() {
        return None;
    }
    let ex = &a.session.exercises[log.ex];
    let [lo, hi] = ex.range?;
    let mut grid = row().gap(6.0).flex_wrap();
    for k in choices {
        let on = log.kg == Some(k);
        let kind = if on { Kind::Primary } else { Kind::Plain };
        let mut b = button(format!("kg-{k}"), format!("{k}"), kind).size(PICK, PICK).px(0.0).on_press(act(EventKind::LogReps {
            reps: None,
            kg: Some(k),
            exercise: None,
            set: None,
        }));
        if !(lo..=hi).contains(&k) {
            b = b.help(if k < lo { "Lighter than the workout's range" } else { "Heavier than the workout's range" });
        }
        grid = grid.child(b);
    }
    Some(
        col()
            .key("bell-picker")
            .gap(8.0)
            .child(text(format!("Bell for {} set {} (kg)", ex.name, log.set)).font(type_::TITLE).color(ui::theme().text))
            .child(grid),
    )
}

/// The rep picker is showing, so number keys log reps.
pub fn wants_reps(a: &Active) -> bool {
    rep_picker(a).is_some()
}

/// Rep buttons for the set just finished, shown until reps are entered. Reps are never guessed.
fn rep_picker(a: &Active) -> Option<El> {
    let st = &a.state;
    let log = st.last_log()?;
    if log.skipped || !matches!(st.phase, Phase::Rest | Phase::Ready | Phase::Feedback) {
        return None;
    }
    let ex = &a.session.exercises[log.ex];
    let step = &a.session.steps[log.step];
    if step.work.is_some() || step.kind != dekiru_core::model::StepKind::Exercise {
        return None;
    }
    let [lo, hi] = ex.reps.unwrap_or([5, 12]);
    let (from, to) = (lo.saturating_sub(3).max(1), hi + 3);
    let mut grid = row().gap(6.0).flex_wrap();
    // The target range is outlined; the reps given, filled. It stays, to change the answer.
    for n in from..=to {
        let mut b = button(format!("reps-{n}"), n.to_string(), if log.reps == Some(n) { Kind::Primary } else { Kind::Plain })
            .size(PICK, PICK)
            .px(0.0)
            .on_press(act(EventKind::LogReps { reps: Some(n), kg: None, exercise: None, set: None }));
        if (lo..=hi).contains(&n) && log.reps != Some(n) {
            b = b.border(1.5, ui::accent());
        }
        grid = grid.child(b);
    }
    Some(
        col()
            .key("rep-picker")
            .gap(8.0)
            .child(
                text(match log.reps {
                    Some(r) => format!("{} set {}: {r} reps{}", ex.name, log.set, if ex.per_side { " per side" } else { "" }),
                    None => format!("Reps for {} set {}{}?", ex.name, log.set, if ex.per_side { " (per side)" } else { "" }),
                })
                .font(type_::TITLE)
                .color(ui::theme().text),
            )
            .child(grid),
    )
}

fn feedback(a: &Active) -> El {
    let t = ui::theme();
    let mut efforts = row().gap(8.0).flex_wrap().center();
    for n in 1..=10u8 {
        efforts = efforts.child(big_button(format!("effort-{n}"), n.to_string(), Kind::Plain).w(56.0).px(0.0).on_press(act(EventKind::Finish {
            effort: Some(n),
            feel: None,
            notes: None,
        })));
    }
    let mut c = col().key("feedback").center().gap(20.0).py(24.0).child(text("All sets done").font(ui::HERO).color(t.text));
    if let Some(r) = rep_picker(a) {
        c = c.child(r);
    }
    if let Some(b) = bell_picker(a) {
        c = c.child(b);
    }
    c.child(muted("How hard was that? 1 is easy, 10 is all-out.")).child(efforts).child(
        row()
            .gap(8.0)
            .child(button("finish-skip", "Skip rating", Kind::Quiet).h(ui::TOUCH).on_press(act(EventKind::Finish { effort: None, feel: None, notes: None })))
            .child(button("undo-fb", "Undo", Kind::Quiet).h(ui::TOUCH).on_press(act(EventKind::Undo))),
    )
}

fn done(a: &Active) -> El {
    let t = ui::theme();
    let st = &a.state;
    let done_sets = st.logs.iter().filter(|l| !l.skipped).count();
    let reps: u32 = st.logs.iter().filter_map(|l| l.reps).sum();
    let mins = match (st.begun, st.ended) {
        (Some(b), Some(e)) => (e - b) / 60_000,
        _ => 0,
    };
    let mut rows = col().gap(6.0);
    let sets = dekiru_core::player::set_rows(&a.session, st);
    let mut seen: Vec<&str> = Vec::new();
    for set in &sets {
        if seen.contains(&set.exercise.as_str()) {
            continue;
        }
        seen.push(&set.exercise);
        let mine: Vec<dekiru_core::player::SetRow> = sets.iter().filter(|x| x.exercise == set.exercise).cloned().collect();
        let name = a.session.exercises.iter().find(|e| e.id == set.exercise).map_or(set.exercise.clone(), |e| e.name.clone());
        rows = rows.child(crate::screens::exercise_result(format!("sum-{}", set.exercise), &name, &mine, a.last.get(&set.exercise)));
    }
    col()
        .key("done")
        .center()
        .gap(20.0)
        .py(24.0)
        .child(text("Session complete").font(ui::HERO).color(t.text))
        .child(muted(format!("{done_sets} sets · {reps} reps · {mins} min{}", st.effort.map(|e| format!(" · effort {e}/10")).unwrap_or_default())))
        .child(ui::card().w_full().child(rows))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(big_button("save", "Save and close", Kind::Primary).on_press(|s: &mut State| s.end_session()))
                .child(button("undo-done", "Undo", Kind::Quiet).h(ui::TOUCH).on_press(act(EventKind::Undo))),
        )
}
