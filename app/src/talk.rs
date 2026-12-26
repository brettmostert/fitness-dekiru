//! The voice coach in the app: its settings, starting and stopping it with a session, and turning
//! what it hears into player events. Which event a phrase means depends on what is on screen: a
//! bare "twelve" is reps after a set and effort at the end.

use crate::voice::{self, Coach, VoiceStyle};
use crate::{State, data};
use dekiru_core::coach::{self, Style};
use dekiru_core::player::{EventKind as E, Phase};
use dekiru_core::voice::{Command, parse};

/// Voice settings, kept in prefs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoicePrefs {
    /// Speak cues: set starts, rests, what's next.
    pub cues: bool,
    /// Listen for commands.
    pub listen: bool,
    pub engine: voice::Engine,
    /// Index into `engine.voices()`.
    pub voice: usize,
    pub speed: f32,
    /// Keep recordings of what was said (and its words in voice.log), to check recognition.
    pub keep_clips: bool,
}

impl VoicePrefs {
    pub fn load(store: &dekiru_store::Store) -> VoicePrefs {
        let get = |k: &str| store.pref(k);
        VoicePrefs {
            cues: get("voice.cues").as_deref() != Some("off"),
            listen: get("voice.listen").as_deref() != Some("off"),
            // Supertonic's voice 1 unless another was chosen.
            engine: get("voice.engine").and_then(|k| voice::Engine::from_key(&k)).unwrap_or(voice::Engine::Supertonic),
            voice: get("voice.voice").and_then(|v| v.parse().ok()).unwrap_or(0),
            speed: get("voice.speed").and_then(|v| v.parse().ok()).unwrap_or(1.0),
            keep_clips: get("voice.keep_clips").as_deref() == Some("on"),
        }
    }

    pub fn save(&self, store: &mut dekiru_store::Store) {
        let on = |b: bool| if b { "on" } else { "off" };
        store.set_pref("voice.cues", on(self.cues)).ok();
        store.set_pref("voice.listen", on(self.listen)).ok();
        store.set_pref("voice.engine", self.engine.key()).ok();
        store.set_pref("voice.voice", &self.voice.to_string()).ok();
        store.set_pref("voice.speed", &format!("{:.2}", self.speed)).ok();
        store.set_pref("voice.keep_clips", on(self.keep_clips)).ok();
        self.apply();
    }

    /// Puts the settings the voice worker reads directly into effect.
    pub fn apply(&self) {
        voice::KEEP_RECORDINGS.store(self.keep_clips, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn style(&self) -> VoiceStyle {
        VoiceStyle { engine: self.engine, voice: self.voice.min(self.engine.voices().len() - 1), speed: self.speed }
    }
}

/// Snapshots and tests (a `DEKIRU_DB` of their own) never open the microphone unless asked to.
fn allowed() -> bool {
    !cfg!(test) && (std::env::var("DEKIRU_DB").is_err() || std::env::var("DEKIRU_VOICE").as_deref() == Ok("1"))
}

/// The voice the coach can use now: the chosen one, or while that downloads, one already here.
pub fn usable(s: &State) -> Option<VoiceStyle> {
    voice::usable(&voice::models_dir(), s.voice.style())
}

pub fn available(s: &State) -> bool {
    usable(s).is_some()
}

/// What still has to download for the chosen voice.
pub fn missing(s: &State) -> Vec<voice::Pack> {
    voice::missing(&voice::models_dir(), &s.voice.style())
}

/// Starts downloading whatever the chosen voice still needs.
pub fn download(s: &mut State) {
    let packs = missing(s);
    if s.download.is_none() && !packs.is_empty() {
        s.download = Some(voice::download(voice::models_dir(), packs, s.waker.clone()));
    }
}

/// Picks a voice: saved, fetched if it isn't here yet, and heard once it is.
pub fn choose(s: &mut State, engine: voice::Engine, idx: usize) {
    s.voice.engine = engine;
    s.voice.voice = idx;
    s.voice.save(&mut s.data.store);
    if missing(s).is_empty() {
        test_voice(s);
    } else {
        download(s);
    }
}

/// After a download: switch to the voice it brought.
pub fn downloaded(s: &mut State) {
    if let (Some(c), Some(st)) = (&s.coach, usable(s)) {
        c.set_voice(st);
    }
    ensure(s);
    if s.active.is_none() && missing(s).is_empty() {
        test_voice(s);
    }
}

/// Starts the coach if a session is playing and voice is on, and hands the player its mouth.
pub fn ensure(s: &mut State) {
    let p = s.voice;
    let Some(style) = usable(s) else {
        if s.active.is_some() {
            stop(s);
        }
        return;
    };
    let want = s.active.is_some() && (p.cues || p.listen) && allowed();
    if !want {
        if s.active.is_some() {
            stop(s);
        }
        return;
    }
    if s.coach.is_none() {
        s.coach = Some(Coach::start(voice::models_dir(), style, p.listen, s.waker.clone()));
    }
    let coach = s.coach.as_ref().expect("just started");
    coach.listen(p.listen);
    if let Some(a) = s.active.as_mut() {
        let first = a.mouth.is_none();
        a.mouth = p.cues.then(|| coach.mouth());
        a.style = Style { listening: p.listen };
        if first && p.cues {
            // Say what's on screen, so a session picked up mid-way starts with its bearings.
            let line = coach::now_line(&a.session, &a.state, |e| a.kg_for(e));
            coach.say(if a.state.begun.is_none() { format!("{}. {line}", a.session.name) } else { line });
        }
    }
}

/// Stops the coach and frees the microphone.
pub fn stop(s: &mut State) {
    s.coach = None;
    if let Some(a) = s.active.as_mut() {
        a.mouth = None;
    }
}

/// Starts the coach just to hear a voice, from Settings.
pub fn test_voice(s: &mut State) {
    let Some(style) = usable(s) else { return };
    if !allowed() {
        return;
    }
    if s.coach.is_none() {
        s.coach = Some(Coach::start(voice::models_dir(), style, false, s.waker.clone()));
    }
    if let Some(c) = &s.coach {
        c.set_voice(style);
        c.say("Set 1 of 3. Goblet squat. 10 to 12 reps, 16 kilos.");
    }
}

/// Handles what the coach heard. Returns true when anything changed.
pub fn poll(s: &mut State) -> bool {
    // Models installed while a session plays (or a session resumed): bring the coach in.
    if s.coach.is_none()
        && s.active.as_ref().is_some_and(|a| a.mouth.is_none())
        && (s.voice.cues || s.voice.listen)
        && allowed()
        && s.download.is_none()
        && available(s)
    {
        ensure(s);
        return true;
    }
    let Some(c) = &s.coach else { return false };
    // What's on screen, for the command model to understand the next phrase against.
    c.set_screen(s.active.as_ref().map(|a| coach::screen_line(&a.session, &a.state, |e| a.kg_for(e))));
    let heard = c.take_heard();
    // A phrase to act on, or the coach's state moving (speaking, hearing you, the waveform).
    let changed = c.changed() | !heard.is_empty();
    for h in heard {
        handle(s, &h);
    }
    if s.confirm.as_ref().is_some_and(|(_, until)| data::now_ms() > *until) {
        s.confirm = None;
    }
    changed
}

/// Whether the last set still wants its reps (the rep buttons are showing).
fn wants_reps(s: &State) -> bool {
    s.active.as_ref().is_some_and(crate::player_view::wants_reps)
}

/// At or above this the model's pick is acted on; below `ASK`, ignored; between, asked about.
const ACT: f32 = 0.6;
const ASK: f32 = 0.35;
/// Skipping and undoing are hard to notice when wrong, so they need more certainty.
const ACT_RISKY: f32 = 0.9;
/// How long a "did you mean…" waits for its yes or no.
const CONFIRM_MS: i64 = 10_000;

/// What to do with a phrase: act on it, ask first, or leave it.
#[derive(Debug, PartialEq)]
enum Verdict {
    Act(Command),
    Ask(Command),
    Ignore,
}

/// Puts the model's pick together with the numbers the word rules found. Without the model
/// the rules decide alone, as before.
fn verdict(text: &str, decision: Option<&crate::decide::Decision>) -> Verdict {
    let rule = parse(text);
    let Some(d) = decision else {
        return match rule {
            Some(Command::EndWorkout) => Verdict::Ask(Command::EndWorkout),
            Some(c) => Verdict::Act(c),
            None => Verdict::Ignore,
        };
    };
    let (reps, kg, n) = match rule {
        Some(Command::Done { reps, kg }) => (reps, kg, reps),
        Some(Command::Reps(r)) => (Some(r), None, Some(r)),
        Some(Command::Kg(k)) => (None, Some(k), None),
        Some(Command::Number(x)) => (None, None, Some(x)),
        _ => (None, None, None),
    };
    let cmd = match d.intent.as_str() {
        "end_set" => Some(Command::Done { reps: reps.or(n), kg }),
        // With units the rules know which is which; without, read "ten with the twenty".
        "log" => match (reps, kg) {
            (None, None) => match loose_numbers(text) {
                (None, None) => None,
                (r, k) => Some(Command::Done { reps: r, kg: k }),
            },
            (r, k) => Some(Command::Done { reps: r, kg: k }),
        },
        "start" => Some(Command::Start),
        "pause" => Some(Command::Pause),
        "resume" => Some(Command::Resume),
        "skip" => Some(Command::Skip),
        "undo" => Some(Command::Undo),
        "more_rest" => Some(match rule {
            Some(Command::MoreRest(sec)) => Command::MoreRest(sec),
            _ => Command::MoreRest(if text.to_lowercase().contains("minute") { 60 } else { 30 }),
        }),
        "switch_side" => Some(Command::Switch),
        "effort" => n.filter(|e| (1..=10).contains(e)).map(Command::Number),
        "tell_whats_next" => Some(Command::WhatNext),
        "tell_time_left" => Some(Command::TimeLeft),
        "tell_current_exercise" => Some(Command::Repeat),
        "stop_listening" => Some(Command::StopListening),
        "end_workout" => Some(Command::EndWorkout),
        _ => None,
    };
    let Some(cmd) = cmd else { return Verdict::Ignore };
    // The rules and the model agreeing is as sure as it gets.
    let agree = rule.is_some_and(|r| std::mem::discriminant(&r) == std::mem::discriminant(&cmd));
    let risky = matches!(cmd, Command::Skip | Command::Undo);
    match cmd {
        Command::EndWorkout if d.p >= ASK => Verdict::Ask(cmd),
        _ if d.p >= ACT_RISKY || (agree && !risky) || (d.p >= ACT && !risky) => Verdict::Act(cmd),
        _ if d.p >= ASK => Verdict::Ask(cmd),
        _ => Verdict::Ignore,
    }
}

/// Reps and bell from a phrase without units, once the model has said it is a log: "ten with
/// the twenty" is ten reps on the 20, and "the eighteen" on its own is the bell.
fn loose_numbers(text: &str) -> (Option<u32>, Option<u32>) {
    let w = dekiru_core::voice::normalise(text);
    let nums: Vec<(usize, u32)> = w.iter().enumerate().filter_map(|(i, x)| x.parse().ok().map(|n| (i, n))).collect();
    let bell = |i: usize| i > 0 && w[i - 1] == "the";
    match nums.as_slice() {
        [] => (None, None),
        [(i, n)] if bell(*i) => (None, Some(*n)),
        [(_, n)] => (Some(*n), None),
        [(_, r), (_, k), ..] => (Some(*r), Some(*k)),
    }
}

/// The question for a command that wants a yes first.
fn question(cmd: Command) -> String {
    match cmd {
        Command::Done { reps: Some(r), .. } => format!("{r} reps?"),
        Command::Done { kg: Some(k), .. } => format!("{k} kilos?"),
        Command::Done { .. } => "Did you finish the set?".into(),
        Command::Start => "Start the set?".into(),
        Command::Pause => "Pause?".into(),
        Command::Resume => "Carry on?".into(),
        Command::Skip => "Skip this one?".into(),
        Command::Undo => "Undo the last thing?".into(),
        Command::MoreRest(sec) => format!("{} more rest?", coach::duration(sec)),
        Command::Switch => "Switch sides?".into(),
        Command::Number(n) => format!("Effort {n}?"),
        Command::EndWorkout => "End the workout?".into(),
        Command::StopListening => "Stop listening?".into(),
        Command::WhatNext | Command::TimeLeft | Command::Repeat | Command::Reps(_) | Command::Kg(_) => "Did you mean that?".into(),
    }
}

/// "yes" and "no" to a question, in the ways people say them.
fn answer(text: &str) -> Option<bool> {
    let w = dekiru_core::voice::normalise(text);
    let has = |ps: &[&str]| w.iter().any(|x| ps.contains(&x.as_str()));
    if has(&["no", "nope", "nah", "cancel", "don't", "dont", "not"]) {
        Some(false)
    } else if has(&["yes", "yeah", "yep", "yup", "sure", "ok", "okay", "correct", "right", "please", "do"]) {
        Some(true)
    } else {
        None
    }
}

fn handle(s: &mut State, h: &voice::Heard) {
    let now = data::now_ms();
    let text = h.text.as_str();
    // A yes or no to the last question settles it; anything else drops the question.
    if let Some((cmd, until)) = s.confirm.take()
        && now <= until
    {
        match answer(text) {
            Some(true) => return act(s, cmd, text),
            Some(false) => {
                if let Some(c) = &s.coach {
                    c.say("Okay.");
                }
                s.heard = Some((text.to_string(), "cancelled".into(), now));
                return;
            }
            None => {}
        }
    }
    match verdict(text, h.decision.as_ref()) {
        Verdict::Act(cmd) => act(s, cmd, text),
        Verdict::Ask(cmd) => {
            if let Some(c) = &s.coach {
                c.say(question(cmd));
            }
            s.confirm = Some((cmd, now + CONFIRM_MS));
            s.heard = Some((text.to_string(), format!("asking: {}", question(cmd)), now));
        }
        Verdict::Ignore => s.heard = Some((text.to_string(), "not a command".into(), now)),
    }
}

/// Does what a command asks, if it makes sense on this screen.
fn act(s: &mut State, cmd: Command, text: &str) {
    let now = data::now_ms();
    if cmd == Command::EndWorkout {
        if let Some(c) = &s.coach {
            c.say("Ending the workout.");
        }
        s.heard = Some((text.to_string(), "ended the workout".into(), now));
        s.end_session();
        return;
    }
    let phase = s.active.as_ref().map(|a| a.state.phase);
    let reps_wanted = wants_reps(s);
    let after_set = matches!(phase, Some(Phase::Rest | Phase::Ready | Phase::Feedback));
    let log = |reps: Option<u32>, kg: Option<u32>| E::LogReps { reps, kg, exercise: None, set: None };
    let (event, outcome): (Option<E>, String) = match (cmd, phase) {
        (_, None) => (None, "no session playing".into()),
        (Command::Done { reps, kg }, Some(Phase::Work)) => (Some(E::EndSet { reps, kg }), "set done".into()),
        (Command::Done { reps: None, kg: None }, Some(Phase::Feedback)) => (Some(E::Finish { effort: None, feel: None, notes: None }), "finished".into()),
        (Command::Done { reps, kg }, _) if after_set && (reps.is_some() || kg.is_some()) => (Some(log(reps, kg)), "logged".into()),
        (Command::Reps(n), Some(Phase::Work)) => (Some(E::EndSet { reps: Some(n), kg: None }), format!("set done, {n} reps")),
        (Command::Reps(n), _) if after_set => (Some(log(Some(n), None)), format!("{n} reps")),
        (Command::Kg(k), _) if after_set => (Some(log(None, Some(k))), format!("{k} kg")),
        (Command::Number(n), _) if reps_wanted => (Some(log(Some(n), None)), format!("{n} reps")),
        (Command::Number(n), Some(Phase::Feedback)) if (1..=10).contains(&n) => {
            (Some(E::Finish { effort: Some(n as u8), feel: None, notes: None }), format!("effort {n}"))
        }
        (Command::Number(n), Some(Phase::Work)) => (Some(E::EndSet { reps: Some(n), kg: None }), format!("set done, {n} reps")),
        (Command::Start, Some(Phase::Ready | Phase::Rest)) => (Some(E::start_set()), "start".into()),
        (Command::Pause, Some(Phase::Work | Phase::Rest)) => (Some(E::Pause), "pause".into()),
        (Command::Resume, Some(Phase::Work | Phase::Rest)) => (Some(E::Resume), "resume".into()),
        (Command::Skip, Some(Phase::Ready | Phase::Rest | Phase::Work)) => (Some(E::SkipSet), "skip".into()),
        (Command::Undo, _) => (Some(E::Undo), "undo".into()),
        (Command::MoreRest(sec), Some(Phase::Rest)) => (Some(E::AddRest { seconds: Some(sec) }), format!("+{sec} s rest")),
        (Command::Switch, Some(Phase::Work)) => (Some(E::SwitchSide { side: None }), "switch sides".into()),
        (Command::WhatNext | Command::TimeLeft | Command::Repeat, _) => {
            if let (Some(a), Some(c)) = (&s.active, &s.coach) {
                let line = match cmd {
                    Command::TimeLeft => coach::time_left(&a.session, &a.state, now),
                    Command::WhatNext => {
                        let i = if a.state.phase == Phase::Work { a.state.i + 1 } else { a.state.i };
                        coach::next_line(&a.session, i, a.session.steps.get(i).and_then(|st| a.kg_for(st.ex))).unwrap_or_else(|| "That's the last one.".into())
                    }
                    _ => coach::now_line(&a.session, &a.state, |e| a.kg_for(e)),
                };
                c.say(line);
            }
            (None, "answered".into())
        }
        (Command::StopListening, _) => {
            s.voice.listen = false;
            s.voice.save(&mut s.data.store);
            ensure(s);
            if let Some(c) = &s.coach {
                c.say("Okay. I'll stop listening. Press M to turn it back on.");
            }
            (None, "stopped listening".into())
        }
        _ => (None, "not now".into()),
    };
    s.heard = Some((text.to_string(), outcome, now));
    if let (Some(e), Some(a)) = (event, s.active.as_mut()) {
        a.send(&mut s.data, e);
        a.sync_media(&s.data, s.images.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decide::Decision;

    fn d(intent: &str, p: f32) -> Decision {
        Decision { intent: intent.into(), p, second: None }
    }

    #[test]
    fn the_model_decides_and_the_rules_give_the_numbers() {
        assert_eq!(verdict("that's me done, twelve", Some(&d("end_set", 0.9))), Verdict::Act(Command::Done { reps: Some(12), kg: None }));
        assert_eq!(verdict("I did ten with the twenty", Some(&d("log", 0.8))), Verdict::Act(Command::Done { reps: Some(10), kg: Some(20) }));
        assert_eq!(verdict("used the eighteen", Some(&d("log", 0.8))), Verdict::Act(Command::Done { reps: None, kg: Some(18) }));
        assert_eq!(verdict("give me another minute", Some(&d("more_rest", 0.95))), Verdict::Act(Command::MoreRest(60)));
        assert_eq!(verdict("nine, I'm wrecked", Some(&d("effort", 0.9))), Verdict::Act(Command::Number(9)));
        // Effort with no number in it is nothing to act on.
        assert_eq!(verdict("pretty hard", Some(&d("effort", 0.9))), Verdict::Ignore);
    }

    #[test]
    fn unsure_asks_and_chatter_is_ignored() {
        assert_eq!(verdict("Don.", Some(&d("end_set", 0.47))), Verdict::Ask(Command::Done { reps: None, kg: None }));
        assert_eq!(verdict("honey can you grab the door", Some(&d("not_for_coach", 0.99))), Verdict::Ignore);
        assert_eq!(verdict("mm", Some(&d("pause", 0.2))), Verdict::Ignore);
        // The rules alone would have resumed on this; the model knows better.
        assert_eq!(verdict("So, then you have to take a hot drain. Resume.", Some(&d("not_for_coach", 0.8))), Verdict::Ignore);
    }

    #[test]
    fn risky_commands_want_more_certainty_and_ending_always_asks() {
        assert_eq!(verdict("I'll leave the third one", Some(&d("skip", 0.8))), Verdict::Ask(Command::Skip));
        assert_eq!(verdict("skip it", Some(&d("skip", 0.97))), Verdict::Act(Command::Skip));
        assert_eq!(verdict("End the session.", Some(&d("end_workout", 0.99))), Verdict::Ask(Command::EndWorkout));
        assert_eq!(verdict("End the session.", None), Verdict::Ask(Command::EndWorkout));
    }

    #[test]
    fn yes_and_no_in_the_ways_people_say_them() {
        assert_eq!(answer("Yeah."), Some(true));
        assert_eq!(answer("yes please"), Some(true));
        assert_eq!(answer("No, don't."), Some(false));
        assert_eq!(answer("nah"), Some(false));
        assert_eq!(answer("what's next"), None);
    }
}
