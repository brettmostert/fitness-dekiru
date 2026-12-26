//! The session player, one column as on a phone: the set (picture, target, clock, buttons), or
//! the rest (the clock, logging the set just done, and what comes next).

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
        Phase::Ready | Phase::Rest => a.send(data, EventKind::StartSet { side: None }),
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

pub fn view(s: &State, a: &Active, _cx: &mut Cx<State>) -> El {
    let t = ui::theme();
    let now = now_ms();
    let st = &a.state;
    let total = a.session.steps.len();

    let top = row()
        .key("player-header")
        .h(52.0)
        .px(16.0)
        .gap(10.0)
        .center_y()
        .child(text(a.session.name.clone()).font(ui::H2).color(t.text).truncate().shrink())
        .child(spacer())
        .child(mic(s))
        .child(button("end", "End", Kind::Quiet).on_press(|s: &mut State| s.confirm_end = !s.confirm_end));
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
                .child(button("end-yes", "End session", Kind::Primary).on_press(|s: &mut State| s.end_session()))
                .child(button("end-no", "Keep going", Kind::Plain).on_press(|s: &mut State| s.confirm_end = false)),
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
    let scroller = col().key("player-scroll").w_full().grow(1.0).min_h(0.0).items_center().scroll(rune::ScrollSpec::default()).child(page);
    col().key("player").w_full().h_full().child(header).child(scroller)
}

/// "Heard “done twelve” · set done, 12 reps", for a few seconds after a phrase.
fn heard_line(s: &State) -> El {
    if let Some(crate::voice::Status::Failed(e)) = s.coach.as_ref().map(|c| c.status()) {
        return text(e).font(type_::LABEL).color(Color::srgb(0xE5484D)).truncate();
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

/// The coach's state, and a press to turn listening on or off.
fn mic(s: &State) -> El {
    let t = ui::theme();
    if let Some(d) = &s.download {
        let p = d.lock().unwrap().clone();
        let pct = (p.done * 100).checked_div(p.total).unwrap_or(0);
        return chip(format!("Downloading voice {pct}%"), ui::accent()).key("mic");
    }
    if !crate::talk::available(s) {
        let mb: u32 = crate::talk::missing(s).iter().map(|p| p.mb).sum();
        return button("mic", "Set up voice", Kind::Plain)
            .h(28.0)
            .help(format!("Download the voice models ({mb} MB, once) so the coach can talk and listen"))
            .on_press(crate::talk::download);
    }
    let (word, color) = match &s.coach {
        None => ("Voice off", t.text_secondary),
        Some(c) => {
            let g = c.shared.lock().unwrap();
            match &g.status {
                crate::voice::Status::Loading => ("Voice starting…", t.text_secondary),
                crate::voice::Status::Failed(_) => ("Voice failed", Color::srgb(0xE5484D)),
                crate::voice::Status::Ready if g.speaking => ("Speaking", ui::accent()),
                crate::voice::Status::Ready if g.hearing => ("Hearing you", ui::good()),
                crate::voice::Status::Ready if s.voice.listen => ("Listening", ui::good()),
                crate::voice::Status::Ready => ("Cues only", t.text_secondary),
            }
        }
    };
    let tip = match s.coach.as_ref().map(|c| c.status()) {
        Some(crate::voice::Status::Failed(e)) => format!("{e}. Press to try again"),
        _ if s.voice.listen => "Voice commands are on. Press to turn them off (or press M)".into(),
        _ => "Press to turn voice commands on (or press M)".into(),
    };
    row()
        .key("mic")
        .role("button")
        .label(word)
        .help(tip)
        .focusable(true)
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::MD)
        .fill(color.alpha(0.16))
        .hover(t.hover)
        .child(el().w(8.0).h(8.0).radius(4.0).fill(color))
        .child(text(word).font(type_::LABEL).color(color))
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

/// The exercise on now (or up now): the picture, what it is and what to aim for.
fn set_view(s: &State, a: &Active, now: i64) -> El {
    let t = ui::theme();
    let Some(ex) = a.current_exercise() else { return el() };
    let st = &a.state;
    let step = &a.session.steps[st.i];
    let mut c = col().key("set").gap(14.0);
    if let Some(m) = media(s, a) {
        c = c.child(m.w_full().max_h(320.0).aspect_fit(4.0 / 3.0).self_center());
    }
    c = c.child(title(a, ex, step)).child(text(target_line(a, ex, step)).font(ui::H2).color(t.text)).child(phase_card(a, now)).child(set_controls(a));
    if st.phase == Phase::Work && step.rest > 0 && !step.rest_manual && st.i + 1 < a.session.steps.len() {
        c = c.child(auto_box(a));
    }
    c.child(last_time(a, &ex.id)).child(muted(ex.cue.clone())).child(keys_hint())
}

/// The rest: how long is left, front and centre, and what comes next.
fn rest_view(s: &State, a: &Active, now: i64) -> El {
    let st = &a.state;
    let Some(step) = a.session.steps.get(st.i) else { return el() };
    let ex = &a.session.exercises[step.ex];
    let mut c = col().key("rest").gap(14.0).child(phase_card(a, now));
    // Starting early, or more rest: right under the clock.
    let mut go = row().gap(8.0).child(
        big_button("next-set", if step.auto { "Start now" } else { "Start next set" }, Kind::Primary)
            .grow(1.0)
            .on_press(act(EventKind::StartSet { side: None })),
    );
    if !st.rest_manual(&a.session) {
        go = go.child(big_button("add-rest", "+30 s", Kind::Plain).w(96.0).on_press(act(EventKind::AddRest { seconds: Some(30) })));
    }
    c = c.child(go).child(auto_box(a));
    if let Some(r) = rep_picker(a) {
        c = c.child(r);
    }
    if let Some(b) = bell_picker(a) {
        c = c.child(b);
    }
    c.child(up_next(s, a, ex, step)).child(small_controls(a)).child(keys_hint())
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
        .py(6.0)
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
fn up_next(s: &State, a: &Active, ex: &dekiru_core::session::SessionExercise, step: &dekiru_core::session::Step) -> El {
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
    let mut top = row().gap(14.0).center_y();
    if let Some(m) = media(s, a) {
        top = top.child(m.w(112.0).h(112.0));
    }
    ui::card().key("up-next").gap(12.0).child(top.child(info)).child(last_time(a, &ex.id)).child(muted(ex.cue.clone()))
}

/// The exercise's video or picture, if it has one.
fn media(s: &State, a: &Active) -> Option<El> {
    let area = el().key("media").radius(radius::LG).fill(Color::BLACK).clip_rounded(radius::LG);
    match a.media(&s.data) {
        Media::Video(p) => Some(area.child(el().key("video").w_full().h_full().video(p, SurfaceFit::Fit))),
        Media::Image(img) => Some(area.child(el().key("image").w_full().h_full().pixels_fit(img.pixels(), SurfaceFit::Fit))),
        Media::Text => None,
    }
}

/// The name, with the set count, the bell to use, the side and the kind of step.
fn title(a: &Active, ex: &dekiru_core::session::SessionExercise, step: &dekiru_core::session::Step) -> El {
    let t = ui::theme();
    let st = &a.state;
    let mut chips = row().gap(6.0).flex_wrap();
    if step.of > 1 {
        chips = chips.child(chip(format!("{} {} of {}", if step.circuit { "Round" } else { "Set" }, step.set, step.of), ui::accent()));
    }
    if let Some(k) = a.kg_for(step.ex)
        && ex.range.is_some_and(|[lo, hi]| lo != hi)
    {
        chips = chips.child(chip(format!("Use {k} kg"), ui::good()).help("The bell you picked last, in the workout's range"));
    }
    if ex.two_sides() {
        chips = chips.child(chip(format!("{} side", side_word(st.side)), ui::warn()));
    }
    if step.kind != dekiru_core::model::StepKind::Exercise {
        chips = chips.child(chip(step.kind.label(), crate::screens::kind_color(step.kind)));
    }
    col().gap(8.0).child(text(ex.name.clone()).font(ui::HERO).color(t.text).wrap()).child(chips)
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

/// The phase and its clock, tinted by phase: work green, rest blue, an overdue rest amber.
fn phase_card(a: &Active, now: i64) -> El {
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
    let secs = a.shown_seconds(now);
    let clock = match st.phase {
        Phase::Rest if !manual && left < 0.0 => format!("+{}", mmss(-left)),
        _ => mmss(secs),
    };
    let mut c = col()
        .key("phase")
        .w_full()
        .gap(6.0)
        .padding(20.0)
        .items_center()
        .radius(radius::LG)
        .fill(color.alpha(0.12))
        .child(text(word.to_uppercase()).font(type_::SECTION).color(color));
    if st.phase == Phase::Ready {
        return c.child(muted("Start when you're set."));
    }
    c = c.child(text(clock).font(ui::TIMER).color(t.text));
    if st.phase == Phase::Rest && !manual {
        let total = st.i.checked_sub(1).and_then(|p| a.session.steps.get(p)).map_or(0, |p| p.rest) + st.extra;
        if total > 0 {
            c = c.child(bar(1.0 - (left.max(0.0) / f64::from(total)) as f32, color));
        }
        c = c.child(muted(if auto_next {
            "Starts by itself when the rest ends."
        } else if left < 0.0 {
            "Start when you're ready."
        } else {
            "Starts when you say go."
        }));
    } else if let Some(w) = a.session.steps.get(st.i).and_then(|x| x.work)
        && st.phase == Phase::Work
    {
        let left = st.work_left(&a.session, now).unwrap_or(0.0).max(0.0);
        c = c.child(bar(1.0 - (left / f64::from(w)) as f32, color));
    }
    c
}

/// The big button for the phase, then the side switch.
fn set_controls(a: &Active) -> El {
    let st = &a.state;
    let timed = a.session.steps.get(st.i).is_some_and(|x| x.work.is_some());
    let mut c = col().gap(10.0);
    match st.phase {
        Phase::Ready => c = c.child(big_button("start-set", "Start set", Kind::Primary).w_full().on_press(act(EventKind::StartSet { side: None }))),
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
    c.child(small_controls(a))
}

/// Pause or resume, skip, undo.
fn small_controls(a: &Active) -> El {
    let st = &a.state;
    let mut small = row().key("small-controls").gap(8.0).flex_wrap();
    if matches!(st.phase, Phase::Work | Phase::Rest) {
        small = small.child(if st.paused() {
            button("resume", "Resume", Kind::Plain).on_press(act(EventKind::Resume))
        } else {
            button("pause", "Pause", Kind::Plain).on_press(act(EventKind::Pause))
        });
    }
    small = small.child(button("skip", if st.phase == Phase::Rest { "Skip next" } else { "Skip set" }, Kind::Quiet).on_press(act(EventKind::SkipSet)));
    if !a.events.is_empty() {
        small = small.child(button("undo", "Undo", Kind::Quiet).on_press(act(EventKind::Undo)));
    }
    small
}

fn keys_hint() -> El {
    text("Space start / done · type reps, such as 1 2 for 12 · P pause · S skip · R +30 s · Z undo").font(type_::LABEL).color(ui::theme().text_secondary).wrap()
}

/// The bell used for the set just finished, while it can still be changed (until the next set
/// starts). Only for steps with a weight.
fn bell_picker(a: &Active) -> Option<El> {
    let st = &a.state;
    let log = st.last_log()?;
    if log.skipped || !matches!(st.phase, Phase::Rest | Phase::Ready | Phase::Feedback) {
        return None;
    }
    let choices = a.bell_choices(log.ex);
    if choices.is_empty() {
        return None;
    }
    let ex = &a.session.exercises[log.ex];
    let [lo, hi] = ex.range?;
    let mut grid = row().gap(6.0).flex_wrap();
    for k in choices {
        let on = log.kg == Some(k);
        let kind = if on { Kind::Primary } else { Kind::Plain };
        let mut b = button(format!("kg-{k}"), format!("{k}"), kind).w(44.0).px(0.0).on_press(act(EventKind::LogReps {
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
            .w(44.0)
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
            .child(button("finish-skip", "Skip rating", Kind::Quiet).on_press(act(EventKind::Finish { effort: None, feel: None, notes: None })))
            .child(button("undo-fb", "Undo", Kind::Quiet).on_press(act(EventKind::Undo))),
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
                .child(button("undo-done", "Undo", Kind::Quiet).on_press(act(EventKind::Undo))),
        )
}
