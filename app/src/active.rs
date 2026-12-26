//! A workout being played: its session, event log, video clips and beeps.

use crate::data::{Data, now_ms};
use dekiru_core::model::{Plan, Workout};
use dekiru_core::player::{self, Event, EventKind, Phase, Side};
use dekiru_core::session::{self, ExerciseInfo, Session};
use dekiru_store::NewRun;
use rune::{Image, ImageCache, Player, Waker};
use std::collections::HashMap;
use std::path::PathBuf;

/// What the media area should show for the current exercise, best first.
pub enum Media<'a> {
    Video(&'a Player),
    Image(&'a Image),
    Text,
}

pub struct Active {
    pub run_id: String,
    pub session: Session,
    pub events: Vec<Event>,
    pub state: player::State,
    pub adhoc: bool,
    /// Plan session ordinal for planned runs.
    pub plan_session: Option<u32>,
    clips: HashMap<String, Player>,
    tick: Option<Player>,
    go: Option<Player>,
    /// The countdown second last beeped, so each beep plays once.
    beeped: Option<(usize, Phase, i64)>,
    shown_clip: Option<String>,
    image: Option<(PathBuf, Image)>,
    /// Last drawn (phase, step, whole seconds), to redraw only on change.
    drawn: (Phase, usize, i64),
    /// Each exercise as it went the last time it was done, by exercise id.
    pub last: HashMap<String, dekiru_store::ExerciseRun>,
    /// The coach's voice, when cues are on.
    pub mouth: Option<crate::voice::Mouth>,
    pub style: dekiru_core::coach::Style,
    /// The countdown at the last tick (phase, step, seconds left), for timer cues.
    last_left: Option<(Phase, usize, f64)>,
}

/// Standard kettlebell sizes, in kg.
pub const BELLS: [u32; 18] = [4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 32, 36, 40, 44, 48];

/// The saved auto-start choice: "on", "off", or unset (as each workout has it).
const AUTO_START: &str = "player.auto_start";

fn auto_start_pref(data: &Data) -> Option<bool> {
    match data.store.pref(AUTO_START).as_deref() {
        Some("on") => Some(true),
        Some("off") => Some(false),
        _ => None,
    }
}

pub fn build_session(data: &Data, workout: &Workout) -> Session {
    let workout = &data.resolve(workout);
    session::build(&workout.name, workout, |id| match data.exercise(id) {
        Some(e) => ExerciseInfo { name: e.name.clone(), cue: e.cue.clone(), per_side: e.per_side },
        None => ExerciseInfo { name: id.to_string(), cue: String::new(), per_side: false },
    })
}

impl Active {
    /// Starts a run of a plan session or, with `plan_session` None, an ad hoc run.
    pub fn start(
        data: &mut Data,
        plan: Option<&Plan>,
        workout: &Workout,
        plan_session: Option<u32>,
        name: String,
        waker: Option<&Waker>,
    ) -> Result<Active, String> {
        let session = build_session(data, workout);
        let run_id = data
            .store
            .start_run(&NewRun { plan_id: plan.map(|p| p.id.clone()), plan_session, workout_id: workout.id.clone(), name: name.clone(), started: now_ms() })
            .map_err(|e| e.to_string())?;
        Ok(Self::with(data, run_id, Session { name, ..session }, Vec::new(), plan_session, waker))
    }

    /// Picks up a run that was open when the app last closed.
    pub fn resume(data: &mut Data, run: &dekiru_store::RunSummary, waker: Option<&Waker>) -> Option<Active> {
        let workout = data.store.workout(&run.workout_id).ok()?;
        let session = Session { name: run.name.clone(), ..build_session(data, &workout) };
        let events = data.store.events(&run.id).ok()?;
        Some(Self::with(data, run.id.clone(), session, events, run.plan_session, waker))
    }

    fn with(data: &Data, run_id: String, mut session: Session, events: Vec<Event>, plan_session: Option<u32>, waker: Option<&Waker>) -> Active {
        session.auto_start(auto_start_pref(data));
        let mut clips = HashMap::new();
        for ex in &session.exercises {
            if let Some(e) = data.exercise(&ex.id) {
                for f in &e.media.video {
                    let path = data.video_path(f);
                    if path.exists() && !clips.contains_key(f) {
                        let p = Player::new(path.into());
                        p.set_looping(true);
                        p.set_muted(true);
                        if let Some(w) = waker {
                            p.set_waker(w.clone());
                        }
                        clips.insert(f.clone(), p);
                    }
                }
            }
        }
        let sound = |f: &str| {
            let path = data.sound_path(f);
            path.exists().then(|| Player::audio(path))
        };
        let state = player::replay(&session, &events);
        let mut last = HashMap::new();
        for ex in &session.exercises {
            if last.contains_key(&ex.id) {
                continue;
            }
            if let Some(r) = data.store.exercise_history(&ex.id).ok().and_then(|h| h.into_iter().find(|r| r.run != run_id)) {
                last.insert(ex.id.clone(), r);
            }
        }
        Active {
            last,
            mouth: None,
            style: dekiru_core::coach::Style { listening: false },
            last_left: None,
            run_id,
            adhoc: plan_session.is_none(),
            plan_session,
            state,
            session,
            events,
            clips,
            tick: sound("tick.wav"),
            go: sound("go.wav"),
            beeped: None,
            shown_clip: None,
            image: None,
            drawn: (Phase::Idle, usize::MAX, i64::MIN),
        }
    }

    pub fn send(&mut self, data: &mut Data, kind: EventKind) {
        self.push(data, Event::new(now_ms(), kind));
    }

    pub fn send_at(&mut self, data: &mut Data, at: i64, kind: EventKind) {
        self.push(data, Event::new(at, kind));
    }

    fn push(&mut self, data: &mut Data, mut e: Event) {
        // A set ending records the bell: the one picked last for this exercise, or a guess.
        if let EventKind::EndSet { kg: kg @ None, .. } = &mut e.kind
            && self.state.phase == Phase::Work
        {
            *kg = self.session.steps.get(self.state.i).and_then(|st| self.kg_for(st.ex));
        }
        if let Err(err) = data.store.append_event(&self.run_id, &e) {
            eprintln!("deku: could not save event: {err}");
        }
        self.events.push(e);
        let before = std::mem::replace(&mut self.state, player::replay(&self.session, &self.events));
        if let Some(m) = &self.mouth {
            let lines = dekiru_core::coach::lines(&self.session, &before, &self.state, self.style, |ex| self.kg_for(ex));
            // A new phase makes what was being said old news.
            if before.phase != self.state.phase && !lines.is_empty() {
                m.hush();
            }
            for l in lines {
                m.say(l);
            }
        }
    }

    /// Whether the set after the current rest (or the next one, mid-set) starts by itself.
    pub fn auto_next(&self) -> bool {
        let i = if self.state.phase == Phase::Rest { self.state.i } else { self.state.i + 1 };
        self.session.steps.get(i).is_some_and(|st| st.auto)
    }

    /// Auto-start on or off, from now on and for later workouts too.
    pub fn set_auto_start(&mut self, data: &mut Data, on: bool) {
        data.store.set_pref(AUTO_START, if on { "on" } else { "off" }).ok();
        self.session.auto_start(Some(on));
        self.state = player::replay(&self.session, &self.events);
    }

    /// Runs the timers. Returns true when what is shown changed.
    pub fn tick(&mut self, data: &mut Data) -> bool {
        let now = now_ms();
        if let Some(e) = player::due(&self.session, &self.state, now) {
            self.push(data, e);
        }
        self.beep(now);
        self.timer_cue(now);
        let shown = (self.state.phase, self.state.i, self.shown_seconds(now).floor() as i64);
        let changed = shown != self.drawn;
        self.drawn = shown;
        changed
    }

    /// "10 seconds", "rest's up", "halfway": spoken as the countdown passes each mark.
    fn timer_cue(&mut self, now: i64) {
        let st = &self.state;
        let left = match st.phase {
            Phase::Rest if !st.paused() => st.rest_left(&self.session, now),
            Phase::Work if !st.paused() => st.work_left(&self.session, now).unwrap_or(f64::MAX),
            _ => f64::MAX,
        };
        if let (Some(m), Some((p, i, before))) = (&self.mouth, self.last_left)
            && p == st.phase
            && i == st.i
            && let Some(line) = dekiru_core::coach::timer(&self.session, st, before, left, |ex| self.kg_for(ex))
        {
            m.say(line);
        }
        self.last_left = Some((st.phase, st.i, left));
    }

    pub fn ticking(&self) -> bool {
        matches!(self.state.phase, Phase::Work | Phase::Rest) && !self.state.paused()
    }

    /// The number the big timer shows: a countdown when there is one, else time worked.
    pub fn shown_seconds(&self, now: i64) -> f64 {
        match self.state.phase {
            Phase::Rest if self.state.rest_manual(&self.session) => self.state.elapsed(now),
            Phase::Rest => self.state.rest_left(&self.session, now).max(0.0),
            Phase::Work => self.state.work_left(&self.session, now).map_or_else(|| self.state.elapsed(now), |l| l.max(0.0)),
            _ => 0.0,
        }
    }

    /// 3-2-1 ticks and a "go" at zero, on every countdown: a set's count-in too.
    fn beep(&mut self, now: i64) {
        let count_in = self.state.count_in_left(now);
        let left = match self.state.phase {
            Phase::Work if count_in > 0.0 && !self.state.paused() => count_in,
            Phase::Rest if self.state.rest_manual(&self.session) => return,
            // A rest that ends into the next set leads into its count-in, which beeps instead.
            Phase::Rest if self.session.steps.get(self.state.i).is_some_and(|s| s.auto) => return,
            Phase::Rest if !self.state.paused() => self.state.rest_left(&self.session, now),
            Phase::Work if !self.state.paused() => match self.state.work_left(&self.session, now) {
                Some(l) => l,
                None => return,
            },
            _ => return,
        };
        let sec = left.ceil() as i64;
        let key = (self.state.i, self.state.phase, sec);
        if self.beeped == Some(key) {
            return;
        }
        let clip = match sec {
            1..=3 => &self.tick,
            0 => &self.go,
            _ => return,
        };
        self.beeped = Some(key);
        if let Some(p) = clip {
            p.seek(0.0);
            p.play();
        }
    }

    /// The video file for the current exercise and side, if the library has one.
    fn clip_name(&self, data: &Data) -> Option<String> {
        let ex = self.current_exercise()?;
        let e = data.exercise(&ex.id)?;
        let i = usize::from(self.state.side == Side::Left && e.media.video.len() > 1);
        e.media.video.get(i).cloned()
    }

    fn sync_clip(&mut self) {
        // Plays only the clip on screen; the rest stay paused.
        let want = self.shown_clip.clone();
        for (name, p) in &self.clips {
            let on = want.as_deref() == Some(name.as_str());
            if on && !p.is_playing() {
                p.play();
            } else if !on && p.is_playing() {
                p.pause();
            }
        }
    }

    pub fn media(&self, data: &Data) -> Media<'_> {
        if let Some(p) = self.clip_name(data).and_then(|n| self.clips.get(&n)) {
            return Media::Video(p);
        }
        match &self.image {
            Some((_, img)) => Media::Image(img),
            None => Media::Text,
        }
    }

    /// Keeps the playing clip and the loaded still in step with the current exercise.
    pub fn sync_media(&mut self, data: &Data, images: Option<&ImageCache>) {
        self.shown_clip = self.clip_name(data);
        let want = if self.shown_clip.as_ref().is_some_and(|n| self.clips.contains_key(n)) {
            None
        } else {
            self.current_exercise().and_then(|ex| data.exercise(&ex.id)).and_then(|e| e.media.image.clone()).map(|f| data.video_path(&f)).filter(|p| p.exists())
        };
        match (want, images) {
            (Some(path), Some(cache)) if self.image.as_ref().is_none_or(|(p, _)| *p != path) => {
                let img = cache.file(&path, 480.0, 2.0);
                self.image = Some((path, img));
            }
            (None, _) => self.image = None,
            _ => {}
        }
        self.sync_clip();
    }

    /// The bell to use for an exercise: what was picked earlier this session, else what was
    /// used last time unless it's lighter than the workout asks (heavier is progress, and
    /// stays), else the low end of the workout's range.
    pub fn kg_for(&self, ex: usize) -> Option<u32> {
        let e = self.session.exercises.get(ex)?;
        let [lo, _] = e.range?;
        let same = |l: &&player::Log| self.session.exercises[l.ex].id == e.id && !l.skipped;
        if let Some(k) = self.state.logs.iter().rev().filter(same).find_map(|l| l.kg) {
            return Some(k);
        }
        match self.last.get(&e.id).and_then(|r| r.top_kg()) {
            Some(k) if k >= lo => Some(k),
            _ => Some(lo),
        }
    }

    /// Bells to offer for an exercise: its range, with one size either side, stretched to take
    /// in `used` (the bell logged, whatever its size) and one size past it, so a heavier or
    /// lighter bell can be picked a size at a time.
    pub fn bell_choices(&self, ex: usize, used: Option<u32>) -> Vec<u32> {
        let Some([lo, hi]) = self.session.exercises.get(ex).and_then(|e| e.range) else { return Vec::new() };
        let (lo_any, hi_any) = used.map_or((lo, hi), |k| (lo.min(k), hi.max(k)));
        let from = BELLS.iter().rposition(|&b| b < lo_any).unwrap_or(0);
        let to = BELLS.iter().position(|&b| b > hi_any).unwrap_or(BELLS.len() - 1);
        let mut out: Vec<u32> = BELLS[from..=to].to_vec();
        for k in [lo, hi].into_iter().chain(used) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
        out.sort_unstable();
        out
    }

    pub fn current_exercise(&self) -> Option<&session::SessionExercise> {
        let step = self.session.steps.get(self.state.i)?;
        self.session.exercises.get(step.ex)
    }

    /// Ends the run and stores its sets. Returns false if nothing was logged (run discarded).
    pub fn finish(&mut self, data: &mut Data) -> bool {
        let sets = player::set_rows(&self.session, &self.state);
        if sets.iter().all(|s| s.skipped) && self.state.phase != Phase::Done {
            data.store.discard_run(&self.run_id).ok();
            return false;
        }
        let ended = self.state.ended.unwrap_or_else(now_ms);
        let notes = if self.state.phase == Phase::Done { self.state.notes.clone() } else { Some("Ended early".into()) };
        data.store.finish_run(&self.run_id, ended, self.state.effort, self.state.feel.as_deref(), notes.as_deref(), &sets).ok();
        for p in self.clips.values() {
            p.pause();
        }
        true
    }
}
