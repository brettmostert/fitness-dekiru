//! Editors for exercises, routines, workouts and plans. Each edits a draft; Save checks it and
//! stores it. Workouts (and routines) are a list of steps and sets; a step is edited in a form
//! like a watch's step screen: type, exercise, target, weight, note, then Done.

use crate::State;
use crate::ui::{self, Kind, button, card, h2, heading, label, muted};
use dekiru_core::model::{
    DAYS, Day, Difficulty, Exercise, Item, KETTLEBELL, Media, PLAN_FORMAT, Plan, PlanWeek, Routine, Step, StepKind, Target, Weight, Workout, clock,
    parse_clock, step_text,
};
use rune::tok::{radius, type_};
use rune::{El, TextEdit, col, el, row, spacer, text, text_input};

/// A boxed press handler, such as Delete on an editor's toolbar.
type Action = Box<dyn Fn(&mut State)>;

pub enum Editor {
    Exercise(ExerciseDraft),
    Workout(Box<WorkoutDraft>),
    Plan(PlanDraft),
}

/// What an inline picker fills in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// The exercise of the step open in the step form.
    Exercise,
    /// Week of the plan being edited, and the day (an index into `DAYS`).
    Workout(usize, usize),
    /// A shared routine to add to the workout being edited.
    Routine,
    /// The stage of the workout being edited (a phone's dropdown).
    Stage,
    /// The difficulty of the workout being edited (a phone's dropdown).
    Difficulty,
    /// The Workouts screen's stage and difficulty filters (a phone's Filters button).
    Filters,
    /// A free day to move one planned session (its number) to.
    Reschedule(u32),
}

pub struct ExerciseDraft {
    pub id: Option<String>,
    pub name: TextEdit,
    pub cue: TextEdit,
    pub muscles: TextEdit,
    pub per_side: bool,
    pub equipment: Option<String>,
    pub media: Media,
}

/// A workout, or a routine (steps saved to share): both edit steps and sets the same way.
pub struct WorkoutDraft {
    pub id: Option<String>,
    /// Editing a routine: no description, no routines inside, saved as a routine.
    pub routine: bool,
    pub name: TextEdit,
    pub description: TextEdit,
    pub stage: Option<String>,
    pub difficulty: Option<Difficulty>,
    pub items: Vec<Item>,
    /// The step being edited, if any.
    pub form: Option<StepForm>,
    /// The "Repeat N sets" box of each item, by index (empty text for items that aren't sets).
    pub repeats: Vec<TextEdit>,
}

impl WorkoutDraft {
    /// Rebuilds the repeat boxes after items are added, moved or removed.
    pub fn sync(&mut self) {
        self.repeats = self.items.iter().map(|i| TextEdit::new(if let Item::Set { times, .. } = i { times.to_string() } else { String::new() })).collect();
    }
}

/// Where a step sits: a top-level item, or step `step` inside the set at `item`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct At {
    pub item: usize,
    pub step: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetKind {
    Reps,
    Time,
    Manual,
}

/// The step form: what the step is, its exercise, its target and weight, and a note.
pub struct StepForm {
    pub at: At,
    /// Just added: Cancel takes it away again.
    pub fresh: bool,
    pub kind: StepKind,
    pub exercise: Option<String>,
    pub target: TargetKind,
    pub min: TextEdit,
    pub max: TextEdit,
    pub time: TextEdit,
    pub weighted: bool,
    pub w_min: TextEdit,
    pub w_max: TextEdit,
    pub note: TextEdit,
}

impl StepForm {
    pub fn of(st: &Step, at: At, fresh: bool) -> StepForm {
        let (target, min, max, time) = match st.target {
            Target::Reps { min, max } => (TargetKind::Reps, min.to_string(), max.map(|m| m.to_string()).unwrap_or_default(), "0:30".into()),
            Target::Time { seconds } => (TargetKind::Time, "8".into(), String::new(), clock(seconds)),
            Target::Manual => (TargetKind::Manual, "8".into(), String::new(), "1:00".into()),
        };
        StepForm {
            at,
            fresh,
            kind: st.kind,
            exercise: st.exercise.clone(),
            target,
            min: TextEdit::new(min),
            max: TextEdit::new(max),
            time: TextEdit::new(time),
            weighted: st.weight.is_some(),
            w_min: TextEdit::new(st.weight.map(|w| w.min.to_string()).unwrap_or_else(|| "8".into())),
            w_max: TextEdit::new(st.weight.and_then(|w| w.max).map(|m| m.to_string()).unwrap_or_default()),
            note: TextEdit::new(st.note.clone()),
        }
    }

    /// The step as the form describes it, or what to fix. `equipped`: the exercise uses equipment.
    fn read(&self, equipped: bool) -> Result<Step, String> {
        let num = |t: &TextEdit, what: &str| -> Result<Option<u32>, String> {
            let v = t.text.trim();
            if v.is_empty() {
                return Ok(None);
            }
            v.parse::<u32>().map(Some).map_err(|_| format!("{what} should be a whole number"))
        };
        let rest = self.kind == StepKind::Rest;
        let exercise = if rest { None } else { Some(self.exercise.clone().ok_or("Pick an exercise for this step")?) };
        let target = match self.target {
            TargetKind::Manual if rest => Target::Manual,
            TargetKind::Reps if !rest => {
                let min = num(&self.min, "Reps")?.filter(|n| *n > 0).ok_or("Enter at least 1 rep")?;
                let max = num(&self.max, "Max reps")?.filter(|m| *m != min);
                if max.is_some_and(|m| m < min) {
                    return Err("Max reps should be more than min".into());
                }
                Target::Reps { min, max }
            }
            _ => {
                let seconds = parse_clock(&self.time.text).filter(|s| *s > 0).ok_or("Enter a time like 0:30 or 1:30")?;
                Target::Time { seconds }
            }
        };
        let weight = if self.weighted && equipped && !rest {
            let min = num(&self.w_min, "Weight")?.ok_or("Enter a weight, or choose Not set")?;
            let max = num(&self.w_max, "Max weight")?.filter(|m| *m != min);
            if max.is_some_and(|m| m < min) {
                return Err("Max weight should be more than min".into());
            }
            Some(Weight { min, max })
        } else {
            None
        };
        Ok(Step { kind: self.kind, exercise, target, weight, note: self.note.text.trim().to_string() })
    }
}

pub struct WeekDraft {
    pub focus: TextEdit,
    /// The days this week trains on, in weekday order; a day may not have its workout yet.
    pub train: Vec<&'static str>,
    /// The week's own days, rather than the plan's pattern.
    pub custom: bool,
    /// Added with "Repeat week" on the plan's page; kept as it is saved.
    pub repeat: bool,
    /// The week of the saved plan this came from (from 0), so finished and skipped sessions
    /// follow it when weeks are added, removed or moved; None for a new week.
    pub from: Option<usize>,
    pub days: Vec<Day>,
}

pub struct PlanDraft {
    pub id: Option<String>,
    pub name: TextEdit,
    pub description: TextEdit,
    pub notes: TextEdit,
    /// The usual training days, in weekday order.
    pub pattern: Vec<&'static str>,
    /// Alternate weeks on: every second week trains on these days instead.
    pub alternate: Option<Vec<&'static str>>,
    pub weeks: Vec<WeekDraft>,
}

// ---- Opening editors ----

pub fn new_exercise() -> Editor {
    Editor::Exercise(ExerciseDraft {
        id: None,
        name: TextEdit::new(""),
        cue: TextEdit::new(""),
        muscles: TextEdit::new(""),
        per_side: false,
        equipment: Some(KETTLEBELL.into()),
        media: Media::default(),
    })
}

pub fn edit_exercise(e: &Exercise) -> Editor {
    Editor::Exercise(ExerciseDraft {
        id: Some(e.id.clone()),
        name: TextEdit::new(e.name.clone()),
        cue: TextEdit::new(e.cue.clone()),
        muscles: TextEdit::new(e.muscles.join(", ")),
        per_side: e.per_side,
        equipment: e.equipment.clone(),
        media: e.media.clone(),
    })
}

/// What a routine is for, from its steps: warm-up or cool-down when all its steps are.
pub fn routine_kind(r: &Routine) -> Option<StepKind> {
    let mut kinds = r.items.iter().flat_map(Item::steps).map(|s| s.kind).filter(|k| *k != StepKind::Rest);
    let first = kinds.next()?;
    kinds.all(|k| k == first).then_some(first)
}

fn draft(id: Option<String>, routine: bool, name: String, description: String, items: Vec<Item>) -> Editor {
    let mut w = WorkoutDraft {
        id,
        routine,
        name: TextEdit::new(name),
        description: TextEdit::new(description),
        stage: None,
        difficulty: None,
        items,
        form: None,
        repeats: Vec::new(),
    };
    w.sync();
    Editor::Workout(Box::new(w))
}

/// A new workout, starting with the first shared warm-up and cool-down there are.
pub fn new_workout(routines: &[Routine]) -> Editor {
    let link = |k: StepKind| routines.iter().find(|r| routine_kind(r) == Some(k)).map(|r| Item::Routine { routine: r.id.clone() });
    let items = link(StepKind::Warmup).into_iter().chain(link(StepKind::Cooldown)).collect();
    draft(None, false, String::new(), String::new(), items)
}

/// Edits `w`, or with `copy` starts a new workout from it.
pub fn edit_workout(w: &Workout, copy: bool) -> Editor {
    let name = if copy { format!("{} (copy)", w.name) } else { w.name.clone() };
    let mut e = draft((!copy).then(|| w.id.clone()), false, name, w.description.clone(), w.items.clone());
    if let Editor::Workout(d) = &mut e {
        d.stage = w.stage.clone();
        d.difficulty = w.difficulty;
    }
    e
}

pub fn new_routine() -> Editor {
    draft(None, true, String::new(), String::new(), Vec::new())
}

/// Edits `r`, or with `copy` starts a new routine from it.
pub fn edit_routine(r: &Routine, copy: bool) -> Editor {
    let name = if copy { format!("{} (copy)", r.name) } else { r.name.clone() };
    draft((!copy).then(|| r.id.clone()), true, name, String::new(), r.items.clone())
}

pub fn new_plan() -> Editor {
    let pattern = vec!["Mon", "Wed", "Fri"];
    Editor::Plan(PlanDraft {
        id: None,
        name: TextEdit::new(""),
        description: TextEdit::new(""),
        notes: TextEdit::new(""),
        weeks: vec![WeekDraft { focus: TextEdit::new(""), train: pattern.clone(), custom: false, repeat: false, from: None, days: Vec::new() }],
        pattern,
        alternate: None,
    })
}

/// Day names as the fixed `DAYS` strings, in weekday order, unknown names dropped.
fn day_list<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    let names: Vec<&str> = names.into_iter().collect();
    DAYS.into_iter().filter(|d| names.contains(d)).collect()
}

pub fn edit_plan(p: &Plan) -> Editor {
    let mut pattern = day_list(p.training_days.iter().map(String::as_str));
    if pattern.is_empty() {
        pattern = p.columns();
    }
    if pattern.is_empty() {
        pattern = vec!["Mon", "Wed", "Fri"];
    }
    let alternate = Some(day_list(p.alternate_days.iter().map(String::as_str))).filter(|a| !a.is_empty());
    let mut draft = PlanDraft {
        id: Some(p.id.clone()),
        name: TextEdit::new(p.name.clone()),
        description: TextEdit::new(p.description.clone()),
        notes: TextEdit::new(p.notes.clone()),
        pattern,
        alternate,
        weeks: Vec::new(),
    };
    for (n, w) in p.weeks.iter().enumerate() {
        let used = day_list(w.days.iter().map(|d| d.day.as_str()));
        let expected = draft.expected(n);
        let train = if used.is_empty() { expected.clone() } else { used };
        draft.weeks.push(WeekDraft {
            focus: TextEdit::new(w.focus.clone()),
            custom: train != expected,
            train,
            repeat: w.repeat,
            from: Some(n),
            days: w.days.clone(),
        });
    }
    Editor::Plan(draft)
}

impl PlanDraft {
    /// The days week `n` (from 0) trains on by the pattern.
    fn expected(&self, n: usize) -> Vec<&'static str> {
        match &self.alternate {
            Some(alt) if n % 2 == 1 && !alt.is_empty() => alt.clone(),
            _ => self.pattern.clone(),
        }
    }

    /// Puts every week that follows the pattern back on the pattern's days for its place.
    pub(crate) fn apply_pattern(&mut self) {
        for n in 0..self.weeks.len() {
            if !self.weeks[n].custom {
                let days = self.expected(n);
                self.weeks[n].retarget(days);
            }
        }
    }

    /// The grid columns: every day any week trains on, in weekday order.
    fn columns(&self) -> Vec<&'static str> {
        DAYS.into_iter().filter(|d| self.weeks.iter().any(|w| w.train.contains(d)) || self.pattern.contains(d)).collect()
    }
}

impl WeekDraft {
    /// Moves the week onto `days`. With as many days as before, workouts keep their order
    /// (Mon/Wed/Fri → Tue/Thu/Sat); otherwise each keeps its day, and dropped days lose theirs.
    fn retarget(&mut self, days: Vec<&'static str>) {
        if days == self.train {
            return;
        }
        if days.len() == self.train.len() {
            for d in &mut self.days {
                if let Some(i) = self.train.iter().position(|x| *x == d.day) {
                    d.day = days[i].to_string();
                }
            }
        } else {
            self.days.retain(|d| days.contains(&d.day.as_str()));
        }
        self.train = days;
    }

    fn copy(&self) -> WeekDraft {
        WeekDraft {
            focus: TextEdit::new(self.focus.text.clone()),
            train: self.train.clone(),
            custom: self.custom,
            repeat: false,
            from: None,
            days: self.days.clone(),
        }
    }
}

// ---- Small helpers ----

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "item".into() } else { out }
}

/// `slug(name)`, with -2, -3 … added until `taken` says no.
fn unique_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

fn wd(s: &mut State) -> Option<&mut WorkoutDraft> {
    match s.editor.as_mut()? {
        Editor::Workout(w) => Some(w),
        _ => None,
    }
}

fn pd(s: &mut State) -> Option<&mut PlanDraft> {
    match s.editor.as_mut()? {
        Editor::Plan(p) => Some(p),
        _ => None,
    }
}

fn xd(s: &mut State) -> Option<&mut ExerciseDraft> {
    match s.editor.as_mut()? {
        Editor::Exercise(x) => Some(x),
        _ => None,
    }
}

/// A change to the list itself (add, move, remove): the open step form closes, as its place moves.
fn on_items(f: impl Fn(&mut Vec<Item>) + 'static) -> impl Fn(&mut State) + 'static {
    move |s: &mut State| {
        if let Some(w) = wd(s) {
            w.form = None;
            f(&mut w.items);
            w.sync();
        }
        s.picker = None;
    }
}

fn form(s: &mut State) -> Option<&mut StepForm> {
    wd(s)?.form.as_mut()
}

fn step_at_mut(items: &mut [Item], at: At) -> Option<&mut Step> {
    match (items.get_mut(at.item)?, at.step) {
        (Item::Step(st), None) => Some(st),
        (Item::Set { steps, .. }, Some(j)) => steps.get_mut(j),
        _ => None,
    }
}

fn remove_at(items: &mut Vec<Item>, at: At) {
    match at.step {
        None if at.item < items.len() => {
            items.remove(at.item);
        }
        Some(j) => {
            if let Some(Item::Set { steps, .. }) = items.get_mut(at.item)
                && j < steps.len()
            {
                steps.remove(j);
            }
        }
        None => {}
    }
}

fn on_plan(f: impl Fn(&mut PlanDraft) + 'static) -> impl Fn(&mut State) + 'static {
    move |s: &mut State| {
        if let Some(p) = pd(s) {
            f(p)
        }
    }
}

fn swap<T>(v: &mut [T], i: usize, up: bool) {
    let j = if up { i.checked_sub(1) } else { (i + 1 < v.len()).then_some(i + 1) };
    if let Some(j) = j {
        v.swap(i, j);
    }
}

/// A small action: its symbol and a short word, or just the symbol when space is short. The
/// tooltip always says what it does.
fn icon(key: impl Into<String>, glyph: &str, a11y: &str) -> El {
    let t = ui::theme();
    let word = match glyph {
        "↑" => "Up",
        "↓" => "Down",
        "✕" => "Remove",
        "⧉" => "Repeat",
        "⇄" => "Pair",
        "⇵" => "Split",
        _ => a11y,
    };
    let mut r = row()
        .key(key.into())
        .role("button")
        .label(a11y.to_string())
        .help(a11y.to_string())
        .focusable(true)
        .h(if ui::phone() { 40.0 } else { 28.0 })
        .min_w(if ui::phone() { 36.0 } else { 0.0 })
        .px(8.0)
        .gap(4.0)
        .radius(radius::SM)
        .center_y()
        .hover(t.hover)
        .press(t.press)
        .child(text(glyph.to_string()).font(type_::LABEL).color(t.text));
    if !ui::compact() {
        r = r.child(text(word.to_string()).font(type_::LABEL).color(t.text_secondary));
    }
    r
}

/// A one-letter day toggle for a week's own days.
fn day_chip(key: String, day: &str, on: bool) -> El {
    let t = ui::theme();
    el().key(key)
        .role("checkbox")
        .label(day.to_string())
        .checked(on)
        .focusable(true)
        .size(if ui::phone() { 36.0 } else { 26.0 }, if ui::phone() { 32.0 } else { 22.0 })
        .radius(radius::SM)
        .center()
        .fill(if on { ui::accent().alpha(0.8) } else { ui::tag_off(0.35) })
        .hover(t.hover)
        .child(text(day[..2].to_string()).font(type_::LABEL).color(if on { rune::Color::WHITE } else { t.text_secondary }))
}

pub fn tag(key: String, label: String, on: bool) -> El {
    let t = ui::theme();
    el().key(key)
        .role("checkbox")
        .label(label.clone())
        .checked(on)
        .focusable(true)
        .h(if ui::phone() { 36.0 } else { 26.0 })
        .px(if ui::phone() { 12.0 } else { 8.0 })
        .radius(if ui::phone() { 18.0 } else { 13.0 })
        .center()
        .fill(if on { ui::accent() } else { ui::tag_off(0.5) })
        .hover(t.hover)
        .child(text(label).font(type_::LABEL).color(if on { rune::Color::WHITE } else { t.text }))
}

fn field_el(title: &str, edit: &TextEdit, key: String, lens: impl for<'a> Fn(&'a mut State) -> Option<&'a mut TextEdit> + 'static) -> El {
    let t = ui::theme();
    col().key(format!("f-{key}")).gap(4.0).grow(1.0).child(label(title.to_string())).child(
        el().h(if ui::phone() { ui::TOUCH } else { 32.0 })
            .px(10.0)
            .radius(radius::MD)
            .fill(t.bg)
            .border(1.0, t.card_border)
            .center_y()
            .child(text_input(edit, type_::BODY).key(key).label(title.to_string()).color(t.text).w_full().on_edit_opt(lens)),
    )
}

/// The editor's bar, and what goes at its foot. A wide window has Cancel, Save and Delete in the
/// bar; a phone has close (✕), the title and Save, as a full-screen dialog does on Android, and
/// Delete at the foot, out of the way.
fn toolbar(s: &State, title: &str, what: &str, save: impl Fn(&mut State) + 'static, delete: Option<Action>) -> (El, El) {
    let t = ui::theme();
    if ui::phone() {
        let bar = row()
            .key("editor-bar")
            .gap(4.0)
            .center_y()
            .child(
                row()
                    .key("cancel")
                    .role("button")
                    .label("Close without saving")
                    .help("Close without saving")
                    .focusable(true)
                    .size(ui::TOUCH, ui::TOUCH)
                    .center()
                    .radius(ui::TOUCH / 2.0)
                    .hover(t.hover)
                    .press(t.press)
                    .child(text("✕").font(ui::H2).color(t.text))
                    .on_press(|s: &mut State| close(s)),
            )
            .child(text(title.to_string()).font(ui::H2).color(t.text).grow(1.0).min_w(0.0).truncate())
            .child(button("save", "Save", Kind::Primary).h(40.0).on_press(save));
        let foot = match delete {
            Some(d) => {
                row().key("editor-foot").pt(8.0).child(crate::screens::confirm_delete(s, "delete", what, &format!("Delete {what}"), move |s: &mut State| d(s)))
            }
            None => el(),
        };
        return (bar, foot);
    }
    let mut r = row()
        .key("editor-bar")
        .gap(8.0)
        .center_y()
        .child(heading(title.to_string()).grow(1.0))
        .child(button("cancel", "Cancel", Kind::Plain).on_press(|s: &mut State| close(s)))
        .child(button("save", "Save", Kind::Primary).on_press(save));
    if let Some(d) = delete {
        r = r.child(crate::screens::confirm_delete(s, "delete", what, "Delete", move |s: &mut State| d(s)));
    }
    (r, el())
}

/// Android's Back (Escape on the desktop) in an editor: closes the step form it has open, else
/// asks once and closes on a second Back, so a stray gesture never loses an edit.
pub fn back(s: &mut State) -> bool {
    if s.editor.is_none() {
        return false;
    }
    if wd(s).is_some_and(|w| w.form.is_some()) {
        cancel_form(s);
        return true;
    }
    if s.armed.as_deref() == Some("discard") {
        close(s);
    } else {
        s.armed = Some("discard".into());
        s.toast("Back again to close without saving");
    }
    true
}

fn close(s: &mut State) {
    s.armed = None;
    s.editor = None;
    s.picker = None;
    s.pick_filter = TextEdit::new("");
}

pub fn view(s: &State) -> El {
    match &s.editor {
        Some(Editor::Exercise(x)) => exercise_view(s, x),
        Some(Editor::Workout(w)) => workout_view(s, w),
        Some(Editor::Plan(p)) => plan_view(s, p),
        None => el(),
    }
}

// ---- Exercise ----

fn exercise_view(s: &State, x: &ExerciseDraft) -> El {
    let mut equip = row().gap(6.0).flex_wrap().child(tag("eq-none".into(), "None".into(), x.equipment.is_none()).on_press(|s: &mut State| {
        if let Some(x) = xd(s) {
            x.equipment = None
        }
    }));
    for q in &s.data.equipment {
        let id = q.id.clone();
        equip = equip.child(tag(format!("eq-{}", q.id), q.name.clone(), x.equipment.as_deref() == Some(&q.id)).on_press(move |s: &mut State| {
            if let Some(x) = xd(s) {
                x.equipment = Some(id.clone())
            }
        }));
    }
    let media = match (x.media.video.len(), &x.media.image) {
        (0, None) => "No video or image: the player shows the name and cue.".to_string(),
        (0, Some(_)) => "Image only.".to_string(),
        (1, _) => "One video clip.".to_string(),
        (n, _) => format!("{n} video clips (right, then left)."),
    };
    let delete: Option<Action> = x.id.clone().map(|id| {
        Box::new(move |s: &mut State| match s.data.store.delete_exercise(&id) {
            Ok(()) => {
                s.data.refresh();
                close(s);
                s.toast("Exercise deleted");
            }
            Err(e) => s.toast(format!("Can't delete: {e}")),
        }) as Action
    });
    let (bar, foot) = toolbar(s, if x.id.is_some() { "Edit exercise" } else { "New exercise" }, "this exercise", save_exercise, delete);
    col()
        .key("exercise-editor")
        .gap(16.0)
        .child(bar)
        .child(
            card()
                .gap(12.0)
                .child(field_el("Name", &x.name, "x-name".into(), |s| xd(s).map(|x| &mut x.name)))
                .child(field_el("Form cue", &x.cue, "x-cue".into(), |s| xd(s).map(|x| &mut x.cue)))
                .child(field_el("Muscles (comma separated)", &x.muscles, "x-muscles".into(), |s| xd(s).map(|x| &mut x.muscles)))
                .child(label("EQUIPMENT"))
                .child(equip)
                .child(row().gap(8.0).center_y().child(tag("x-side".into(), "One side at a time".into(), x.per_side).on_press(|s: &mut State| {
                    if let Some(x) = xd(s) {
                        x.per_side = !x.per_side
                    }
                })))
                .child(muted(media)),
        )
        .child(foot)
}

fn save_exercise(s: &mut State) {
    let Some(x) = xd(s) else { return };
    let name = x.name.text.trim().to_string();
    let (id, cue, muscles, per_side, equipment, media) = (
        x.id.clone(),
        x.cue.text.trim().to_string(),
        x.muscles.text.split(',').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect(),
        x.per_side,
        x.equipment.clone(),
        x.media.clone(),
    );
    let id = id.unwrap_or_else(|| unique_id(&name, |i| s.data.exercise(i).is_some()));
    let e = Exercise { id, name, equipment, per_side, muscles, cue, media };
    match s.data.store.save_exercise(&e) {
        Ok(()) => {
            s.data.refresh();
            close(s);
            s.toast(format!("Saved {}", e.name));
        }
        Err(err) => s.toast(err.to_string()),
    }
}

// ---- Workout ----

fn workout_view(s: &State, w: &WorkoutDraft) -> El {
    let delete: Option<Action> = w.id.clone().map(|id| {
        let routine = w.routine;
        Box::new(move |s: &mut State| {
            let r = if routine { s.data.store.delete_routine(&id) } else { s.data.store.delete_workout(&id) };
            match r {
                Ok(()) => {
                    s.data.refresh();
                    close(s);
                    if routine {
                        s.routine = None;
                    } else {
                        s.workout = None;
                    }
                    s.toast(if routine { "Routine deleted" } else { "Workout deleted" });
                }
                Err(e) => s.toast(format!("Can't delete: {e}")),
            }
        }) as Action
    });
    let title = match (w.routine, w.id.is_some()) {
        (true, true) => "Edit routine",
        (true, false) => "New routine",
        (false, true) => "Edit workout",
        (false, false) => "New workout",
    };
    let mut info = card().gap(12.0);
    if w.routine {
        let users = w.id.as_deref().map_or(0, |id| s.data.workouts.iter().filter(|x| x.routines().any(|r| r == id)).count());
        info = info.child(field_el("Name", &w.name, "w-name".into(), |s| wd(s).map(|w| &mut w.name))).child(muted(match users {
            0 => "A routine is steps saved once and shared. No workout uses this one yet.".to_string(),
            1 => "Used by 1 workout: saving changes it there.".to_string(),
            n => format!("Used by {n} workouts: saving changes all of them."),
        }));
    } else {
        info = info.child(field_el("Name", &w.name, "w-name".into(), |s| wd(s).map(|w| &mut w.name))).child(field_el(
            "Description (optional)",
            &w.description,
            "w-desc".into(),
            |s| wd(s).map(|w| &mut w.description),
        ));
        info = if ui::phone() {
            // Two dropdowns side by side; what the stage means, under them.
            let stage = s.data.stage(w.stage.as_deref());
            info.child(row().gap(10.0).child(dropdown("w-stage", "Stage", stage.map_or("None".into(), |x| x.name.clone()), Pick::Stage)).child(dropdown(
                "w-difficulty",
                "Difficulty",
                w.difficulty.map_or("None".into(), |d| d.label().to_string()),
                Pick::Difficulty,
            )))
            .child(muted(
                stage.map_or_else(|| "Where this workout sits in a training cycle. Manage stages in Settings.".to_string(), |x| x.description.clone()),
            ))
        } else {
            info.child(stage_row(s, w)).child(difficulty_row(w))
        };
    }
    let mut list = col().key("items").gap(10.0);
    for (i, item) in w.items.iter().enumerate() {
        list = list.child(item_view(s, w, i, item));
    }
    if w.items.is_empty() {
        list = list.child(card().child(muted("No steps yet. Add a step, or a set to repeat steps.")));
    }
    let mut add =
        row().key("add-row").gap(8.0).flex_wrap().child(button("add-step", "+ Add step", Kind::Plain).on_press(|s: &mut State| add_step(s, None))).child(
            button("add-set", "+ Add set", Kind::Plain).on_press(|s: &mut State| {
                let routines = s.data.routines.clone();
                let Some(w) = wd(s) else { return };
                let i = insert_point(&w.items, &routines);
                w.items.insert(i, Item::Set { times: 3, steps: Vec::new() });
                add_step(s, Some(i));
            }),
        );
    if !w.routine {
        add = add.child(button("add-routine", "+ Add shared routine", Kind::Plain).on_press(|s: &mut State| {
            s.picker = if s.picker == Some(Pick::Routine) { None } else { Some(Pick::Routine) };
        }));
    }
    // On a phone an open step is a page of its own, over the workout.
    if ui::phone()
        && let Some(f) = &w.form
    {
        return step_page(s, f);
    }
    let (bar, foot) = toolbar(s, title, if w.routine { "this routine" } else { "this workout" }, save_workout, delete);
    let mut page = col()
        .key("workout-editor")
        .gap(16.0)
        .child(bar)
        .child(info)
        .child(row().gap(12.0).center_y().flex_wrap().child(h2("Steps")).child(muted(summary(s, w))))
        .child(list)
        .child(add);
    // On a phone pickers open as a sheet over the editor instead (`picker_sheet`).
    if s.picker == Some(Pick::Routine) && !ui::phone() {
        page = page.child(routine_picker(s));
    }
    page.child(foot)
}

/// Stage choice, with what the chosen stage means.
fn stage_row(s: &State, w: &WorkoutDraft) -> El {
    let mut tags = row().gap(6.0).flex_wrap().child(tag("st-none".into(), "None".into(), w.stage.is_none()).on_press(|s: &mut State| {
        if let Some(w) = wd(s) {
            w.stage = None;
        }
    }));
    for st in &s.data.stages {
        let id = st.id.clone();
        tags = tags.child(tag(format!("st-{}", st.id), st.name.clone(), w.stage.as_deref() == Some(&st.id)).help(st.description.clone()).on_press(
            move |s: &mut State| {
                if let Some(w) = wd(s) {
                    w.stage = Some(id.clone());
                }
            },
        ));
    }
    let about = s
        .data
        .stage(w.stage.as_deref())
        .map(|st| st.description.clone())
        .unwrap_or_else(|| "Where this workout sits in a training cycle. Manage stages in Settings.".into());
    col().gap(6.0).child(label("Stage".to_string())).child(tags).child(muted(about))
}

fn difficulty_row(w: &WorkoutDraft) -> El {
    let mut tags = row().gap(6.0).flex_wrap().child(tag("df-none".into(), "None".into(), w.difficulty.is_none()).on_press(|s: &mut State| {
        if let Some(w) = wd(s) {
            w.difficulty = None;
        }
    }));
    for d in Difficulty::ALL {
        tags = tags.child(tag(format!("df-{}", d.label()), d.label().into(), w.difficulty == Some(d)).on_press(move |s: &mut State| {
            if let Some(w) = wd(s) {
                w.difficulty = Some(d);
            }
        }));
    }
    col().gap(6.0).child(label("Difficulty".to_string())).child(tags)
}

/// "18 steps · about 32 min", counting each set's rounds.
fn summary(s: &State, w: &WorkoutDraft) -> String {
    let full = Workout { items: w.items.clone(), ..Default::default() }.resolved(&s.data.routines);
    let mut steps = 0;
    let mut secs = 0;
    for i in &full.items {
        for st in i.steps() {
            let n = i.times();
            if st.kind != StepKind::Rest {
                steps += n;
            }
            secs += n * st.target.seconds().unwrap_or(if st.kind == StepKind::Rest { 0 } else { 30 });
        }
    }
    format!("{steps} steps · about {} min", secs.div_ceil(60))
}

/// New steps and sets go before a trailing cool-down, so the cool-down stays last.
fn insert_point(items: &[Item], routines: &[Routine]) -> usize {
    let cool = |i: &Item, s: &[Routine]| match i {
        Item::Routine { routine } => s.iter().find(|r| r.id == *routine).and_then(routine_kind) == Some(StepKind::Cooldown),
        _ => !i.steps().is_empty() && i.steps().iter().all(|st| st.kind == StepKind::Cooldown),
    };
    let mut n = items.len();
    while n > 0 && cool(&items[n - 1], routines) {
        n -= 1;
    }
    n
}

/// Adds an exercise step (at the end, or into set `set`) and opens it in the form.
fn add_step(s: &mut State, set: Option<usize>) {
    let routines = s.data.routines.clone();
    let Some(w) = wd(s) else { return };
    // Follow the step before: same kind and target, so a run of steps is quick to enter.
    let template = match set {
        Some(i) => w.items.get(i).and_then(|x| x.steps().iter().rev().find(|st| st.kind != StepKind::Rest).cloned()),
        None => None,
    };
    let st = template.map(|t| Step { exercise: None, note: String::new(), ..t }).unwrap_or(Step {
        kind: StepKind::Exercise,
        exercise: None,
        target: Target::Reps { min: 8, max: Some(10) },
        weight: None,
        note: String::new(),
    });
    let at = match set {
        Some(i) => match w.items.get_mut(i) {
            Some(Item::Set { steps, .. }) => {
                steps.push(st.clone());
                At { item: i, step: Some(steps.len() - 1) }
            }
            _ => return,
        },
        None => {
            // Steps always sit in a set; added on its own, the set is done once.
            let i = insert_point(&w.items, &routines);
            w.items.insert(i, Item::Set { times: 1, steps: vec![st.clone()] });
            At { item: i, step: Some(0) }
        }
    };
    w.form = Some(StepForm::of(&st, at, true));
    w.sync();
    s.picker = Some(Pick::Exercise);
    s.pick_filter = TextEdit::new("");
}

fn move_actions(key: String, at: At, n: usize, set_len: Option<usize>) -> El {
    let idx = at.step.unwrap_or(at.item);
    let len = set_len.unwrap_or(n);
    // A fixed width, buttons to the right, so rows line up whether or not Up or Down shows.
    let mut r = row()
        .w(if ui::phone() {
            116.0
        } else if ui::compact() {
            96.0
        } else {
            240.0
        })
        .gap(2.0)
        .center_y()
        .child(spacer());
    let shift = move |up: bool| {
        on_items(move |items| match at.step {
            None => swap(items, at.item, up),
            Some(j) => {
                if let Some(Item::Set { steps, .. }) = items.get_mut(at.item) {
                    swap(steps, j, up)
                }
            }
        })
    };
    if idx > 0 {
        r = r.child(icon(format!("{key}-up"), "↑", "Move up").on_press(shift(true)));
    }
    if idx + 1 < len {
        r = r.child(icon(format!("{key}-down"), "↓", "Move down").on_press(shift(false)));
    }
    r.child(icon(format!("{key}-del"), "✕", "Remove").on_press(on_items(move |items| remove_at(items, at))))
}

fn item_view(s: &State, w: &WorkoutDraft, i: usize, item: &Item) -> El {
    let t = ui::theme();
    let n = w.items.len();
    let at = At { item: i, step: None };
    match item {
        Item::Step(st) => step_view(s, w, st, at, move_actions(format!("it-{i}"), at, n, None)),
        Item::Set { steps, .. } => {
            let pad = if ui::phone() { 8.0 } else { 12.0 };
            let mut c = col().key(format!("set-{i}")).gap(8.0).padding(pad).radius(radius::LG).fill(t.card).border(1.0, ui::set_color().alpha(0.7)).child(
                row()
                    .gap(if ui::phone() { 4.0 } else { 10.0 })
                    .center_y()
                    .child(text("REPEAT").font(type_::LABEL).color(ui::set_color()))
                    .child(repeat_box(w, i))
                    .child(spacer())
                    .child(if matches!(w.items.get(i + 1), Some(Item::Set { .. })) {
                        icon(format!("pair-{i}"), "⇄", "Pair with next set")
                            .help("Pair with the next set: do one exercise, then the other, and rest after both")
                            .on_press(on_items(move |items| {
                                dekiru_core::model::pair_sets(items, i);
                            }))
                    } else {
                        el()
                    })
                    .child(if steps.iter().filter(|s| s.kind != StepKind::Rest).count() > 1 {
                        icon(format!("split-{i}"), "⇵", "Split").help("Split into one set per exercise").on_press(on_items(move |items| {
                            dekiru_core::model::split_set(items, i);
                        }))
                    } else {
                        el()
                    })
                    .child(move_actions(format!("it-{i}"), at, n, None)),
            );
            for (j, st) in steps.iter().enumerate() {
                let sat = At { item: i, step: Some(j) };
                c = c.child(el().pl(if ui::phone() { 0.0 } else { 12.0 }).w_full().child(step_view(
                    s,
                    w,
                    st,
                    sat,
                    move_actions(format!("st-{i}-{j}"), sat, n, Some(steps.len())),
                )));
            }
            c.child(
                row()
                    .pl(if ui::phone() { 0.0 } else { 12.0 })
                    .gap(8.0)
                    .child(button(format!("set-add-{i}"), "+ Add step", Kind::Quiet).on_press(move |s: &mut State| add_step(s, Some(i))))
                    .child(button(format!("set-rest-{i}"), "+ Add rest", Kind::Quiet).on_press(on_items(move |items| {
                        if let Some(Item::Set { steps, .. }) = items.get_mut(i) {
                            steps.push(Step::rest(Target::Time { seconds: 60 }));
                        }
                    }))),
            )
        }
        Item::Routine { routine } => {
            let r = s.data.routines.iter().find(|r| r.id == *routine);
            let name = r.map_or_else(|| format!("{routine} (missing)"), |r| r.name.clone());
            let steps: Vec<String> = r
                .map(|r| r.items.iter().flat_map(Item::steps).filter_map(|st| st.exercise.as_deref()).map(|e| s.data.exercise_name(e)).collect())
                .unwrap_or_default();
            let copy = r.cloned();
            card()
                .key(format!("rt-{i}"))
                .gap(6.0)
                .child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .flex_wrap()
                        .child(text("SHARED ROUTINE").font(type_::LABEL).color(t.text_secondary))
                        .child(text(name).font(type_::TITLE).color(t.text))
                        .child(spacer())
                        .child(button(format!("rt-copy-{i}"), "Copy in to change", Kind::Quiet).on_press(on_items(move |items| {
                            if let Some(r) = &copy {
                                items.splice(i..=i, r.items.clone());
                            }
                        })))
                        .child(move_actions(format!("it-{i}"), at, n, None)),
                )
                .child(muted(format!("{} · edit it on the Routines screen", steps.join(", "))))
        }
    }
}

/// "[ 3 | Sets ]": the number of times a set repeats, typed in. A whole number from 1 to 50
/// takes effect as you type; anything else is ignored until it reads as one.
fn repeat_box(w: &WorkoutDraft, i: usize) -> El {
    let t = ui::theme();
    let Some(edit) = w.repeats.get(i) else { return el() };
    row()
        .key(format!("repeat-{i}"))
        .h(30.0)
        .radius(radius::MD)
        .border(1.0, t.card_border)
        .center_y()
        .child(
            el().w(52.0).px(10.0).center_y().child(
                text_input(edit, type_::BODY)
                    .key(format!("repeat-in-{i}"))
                    .label("Repeat, number of sets")
                    .color(t.text)
                    .w_full()
                    .on_edit_opt(move |s| wd(s).and_then(|w| w.repeats.get_mut(i)))
                    .on_input_change(move |s: &mut State, _| {
                        if let Some(w) = wd(s)
                            && let Some(n) = w.repeats.get(i).and_then(|e| e.text.trim().parse::<u32>().ok()).filter(|n| (1..=50).contains(n))
                            && let Some(Item::Set { times, .. }) = w.items.get_mut(i)
                        {
                            *times = n;
                        }
                    }),
            ),
        )
        .child(el().w(1.0).h_full().fill(t.card_border))
        .child(text("Sets").font(type_::BODY).color(t.text_secondary).px(10.0))
}

/// One step as a row; pressing it opens the step form in its place.
fn step_view(s: &State, w: &WorkoutDraft, st: &Step, at: At, actions: El) -> El {
    let t = ui::theme();
    let key = match at.step {
        Some(j) => format!("step-{}-{j}", at.item),
        None => format!("step-{}", at.item),
    };
    if let Some(f) = w.form.as_ref().filter(|f| f.at == at) {
        return step_form(s, f, key);
    }
    let name = match &st.exercise {
        Some(e) => s.data.exercise_name(e),
        None if st.kind == StepKind::Rest => "Rest".into(),
        None => "Pick an exercise".into(),
    };
    let what = if st.kind == StepKind::Rest { st.target.text() } else { step_text(st) };
    let mut body = if ui::phone() {
        // The colour bar says the kind; the name, then the target and note under it.
        let under = if st.note.is_empty() { what } else { format!("{what} · {}", st.note) };
        row()
            .key(format!("{key}-open"))
            .role("button")
            .label(format!("Edit {name}"))
            .focusable(true)
            .grow(1.0)
            .min_w(0.0)
            .min_h(ui::TOUCH)
            .gap(10.0)
            .px(6.0)
            .radius(radius::MD)
            .center_y()
            .hover(t.hover)
            .child(el().w(4.0).h(32.0).radius(2.0).fill(crate::screens::kind_color(st.kind)))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(name).font(type_::TITLE).color(t.text).truncate())
                    .child(text(under).font(type_::LABEL).color(t.text_secondary).truncate()),
            )
    } else {
        row()
            .key(format!("{key}-open"))
            .role("button")
            .label(format!("Edit {name}"))
            .focusable(true)
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .py(6.0)
            .px(8.0)
            .radius(radius::MD)
            .center_y()
            .hover(t.hover)
            .child(el().w(4.0).h(28.0).radius(2.0).fill(crate::screens::kind_color(st.kind)))
            .child(text(st.kind.label().to_uppercase()).font(type_::LABEL).color(crate::screens::kind_color(st.kind)).w(78.0))
            .child(text(name).font(type_::TITLE).color(t.text).w(0.0).grow(2.0).min_w(80.0).truncate())
            .child(text(what).font(type_::BODY).color(t.text).w(0.0).grow(1.5).min_w(70.0).truncate())
            .child(text(st.note.clone()).font(type_::BODY).color(t.text_secondary).w(0.0).grow(1.0).min_w(0.0).truncate())
    };
    let st2 = st.clone();
    body = body.on_press(move |s: &mut State| {
        if let Some(w) = wd(s) {
            w.form = Some(StepForm::of(&st2, at, false));
        }
        s.picker = None;
    });
    let row_el = row().key(key).w_full().gap(if ui::phone() { 2.0 } else { 6.0 }).center_y().child(body).child(actions);
    if at.step.is_none() { card().padding(6.0).child(row_el) } else { row_el }
}

/// Leaves the step form without keeping its changes; a step just added goes away again.
fn cancel_form(s: &mut State) {
    if let Some(w) = wd(s)
        && let Some(f) = w.form.take()
        && f.fresh
    {
        remove_at(&mut w.items, f.at);
        w.sync();
    }
    s.picker = None;
}

fn done_form(s: &mut State) {
    if let Err(e) = apply_form(s) {
        s.toast(e);
    }
}

/// A phone's step page: back (which drops the changes), the title and Done, then the form.
fn step_page(s: &State, f: &StepForm) -> El {
    let t = ui::theme();
    let bar = row()
        .key("step-bar")
        .gap(4.0)
        .center_y()
        .child(
            row()
                .key("f-cancel")
                .role("button")
                .label("Back without keeping changes")
                .help("Back without keeping changes")
                .focusable(true)
                .size(ui::TOUCH, ui::TOUCH)
                .center()
                .radius(ui::TOUCH / 2.0)
                .hover(t.hover)
                .press(t.press)
                .child(text("‹").font(ui::HERO).color(t.text))
                .on_press(cancel_form),
        )
        .child(text(if f.fresh { "New step" } else { "Edit step" }).font(ui::H2).color(t.text).grow(1.0).min_w(0.0))
        .child(button("f-done", "Done", Kind::Primary).h(40.0).on_press(done_form));
    col().key("step-page").gap(16.0).child(bar).child(step_form(s, f, "step-form".into()))
}

/// The step form, in the step's place (on a phone, its own page): Step type, Exercise, Target,
/// Weight, Note.
fn step_form(s: &State, f: &StepForm, key: String) -> El {
    let t = ui::theme();
    let rest = f.kind == StepKind::Rest;
    let ex = f.exercise.as_deref().and_then(|id| s.data.exercise(id));
    let equipped = ex.is_some_and(|e| e.equipment.is_some());
    let section = |title: &str| text(title.to_string()).font(ui::H2).color(t.text);
    let rule = || el().h(1.0).w_full().fill(t.card_border);
    // A label and its control: side by side, or on a phone the label over the control.
    let phone = ui::phone();
    let line = move |name: &str, control: El| {
        if phone {
            col().gap(6.0).child(label(name.to_string())).child(control)
        } else {
            row().gap(12.0).center_y().child(label(name.to_string()).w(110.0)).child(control)
        }
    };

    let mut kinds = row().gap(6.0).flex_wrap();
    for k in StepKind::ALL {
        kinds = kinds.child(tag(format!("fk-{}", k.label()), k.label().into(), f.kind == k).on_press(move |s: &mut State| {
            if let Some(f) = form(s) {
                f.kind = k;
                if k == StepKind::Rest && f.target == TargetKind::Reps {
                    f.target = TargetKind::Time;
                }
                if k != StepKind::Rest && f.target == TargetKind::Manual {
                    f.target = TargetKind::Reps;
                }
            }
        }));
    }
    // On a phone it is the page itself, in a plain card, with Done in the page's bar.
    let mut c = if phone {
        card().key(key).w_full().gap(12.0).child(line("STEP TYPE", kinds))
    } else {
        col()
            .key(key)
            .w_full()
            .gap(12.0)
            .padding(16.0)
            .radius(radius::LG)
            .fill(t.bg)
            .border(1.0, ui::accent())
            .child(section("Step"))
            .child(line("STEP TYPE", kinds))
    };

    if !rest {
        let name = ex.map_or("Pick an exercise".to_string(), |e| e.name.clone());
        let equip = ex.and_then(|e| e.equipment.as_deref()).map(|q| s.data.equipment_name(Some(q))).unwrap_or_else(|| "No equipment".into());
        let pick = button("f-exercise", format!("{name} ▾"), if f.exercise.is_none() { Kind::Primary } else { Kind::Plain }).on_press(|s: &mut State| {
            s.picker = if s.picker == Some(Pick::Exercise) { None } else { Some(Pick::Exercise) };
            s.pick_filter = TextEdit::new("");
        });
        c = c.child(rule()).child(section("Exercise")).child(line(
            "TYPE",
            row().gap(12.0).center_y().flex_wrap().child(if phone { pick.h(ui::TOUCH) } else { pick }).child(muted(if f.exercise.is_some() {
                equip
            } else {
                String::new()
            })),
        ));
        if s.picker == Some(Pick::Exercise) && !phone {
            c = c.child(exercise_picker(s));
        }
    }

    // Target
    let mut types = row().gap(6.0).flex_wrap();
    let choices: &[(TargetKind, &str)] =
        if rest { &[(TargetKind::Time, "Time"), (TargetKind::Manual, "Until I'm ready")] } else { &[(TargetKind::Reps, "Reps"), (TargetKind::Time, "Time")] };
    for &(k, name) in choices {
        types = types.child(tag(format!("ft-{name}"), name.into(), f.target == k).on_press(move |s: &mut State| {
            if let Some(f) = form(s) {
                f.target = k;
            }
        }));
    }
    let target = match f.target {
        TargetKind::Reps => row()
            .gap(8.0)
            .center_y()
            .flex_wrap()
            .child(small_field(&f.min, "f-min", "Min reps", "8", |s| form(s).map(|f| &mut f.min)))
            .child(muted("to"))
            .child(small_field(&f.max, "f-max", "Max reps", "optional", |s| form(s).map(|f| &mut f.max)))
            .child(muted("reps · leave max empty for an exact count").grow(1.0).min_w(if phone { 200.0 } else { 0.0 })),
        TargetKind::Time => {
            row().gap(8.0).center_y().flex_wrap().child(small_field(&f.time, "f-time", "Time", "0:30", |s| form(s).map(|f| &mut f.time))).child(muted(
                match parse_clock(&f.time.text) {
                    Some(n) if n > 0 => format!("mm:ss · {}", Target::Time { seconds: n }.text()),
                    _ => "mm:ss, such as 00:30 or 01:30".into(),
                },
            ))
        }
        TargetKind::Manual => row().child(muted("The rest lasts until you tap Next.")),
    };
    c = c.child(rule()).child(section("Target")).child(line("TARGET TYPE", types)).child(line("TARGET", target));

    // Weight, for exercises that use equipment.
    if !rest && equipped {
        let w_types = row()
            .gap(6.0)
            .flex_wrap()
            .child(tag("fw-none".into(), "Not set".into(), !f.weighted).on_press(|s: &mut State| {
                if let Some(f) = form(s) {
                    f.weighted = false;
                }
            }))
            .child(tag("fw-manual".into(), "Manual weight".into(), f.weighted).on_press(|s: &mut State| {
                if let Some(f) = form(s) {
                    f.weighted = true;
                }
            }));
        c = c.child(rule()).child(section("Weight")).child(line("TYPE", w_types));
        if f.weighted {
            c = c.child(line(
                "TARGET",
                row()
                    .gap(8.0)
                    .center_y()
                    .flex_wrap()
                    .child(small_field(&f.w_min, "f-wmin", "Weight", "8", |s| form(s).map(|f| &mut f.w_min)))
                    .child(muted("to"))
                    .child(small_field(&f.w_max, "f-wmax", "Max weight", "optional", |s| form(s).map(|f| &mut f.w_max)))
                    .child(muted("kg · leave max empty for one weight").grow(1.0).min_w(if phone { 200.0 } else { 0.0 })),
            ));
        }
    }

    c = c.child(rule()).child(field_el("Note (optional), such as \"alternate arms\"", &f.note, "f-note".into(), |s| form(s).map(|f| &mut f.note)));
    if phone {
        return c;
    }
    c.child(
        row()
            .gap(8.0)
            .child(spacer())
            .child(button("f-cancel", "Cancel", Kind::Plain).on_press(cancel_form))
            .child(button("f-done", "Done", Kind::Primary).on_press(done_form)),
    )
}

/// A short number or time box with a placeholder.
fn small_field(edit: &TextEdit, key: &str, name: &str, hint: &str, lens: impl for<'a> Fn(&'a mut State) -> Option<&'a mut TextEdit> + 'static) -> El {
    let t = ui::theme();
    el().w(96.0).h(if ui::phone() { ui::TOUCH } else { 32.0 }).px(10.0).radius(radius::MD).fill(t.card).border(1.0, t.card_border).center_y().child(
        text_input(edit, type_::BODY).key(key.to_string()).label(name.to_string()).placeholder(hint, t.text_secondary).color(t.text).w_full().on_edit_opt(lens),
    )
}

/// Writes the open form back into its step and closes it.
fn apply_form(s: &mut State) -> Result<(), String> {
    let equipped = {
        let Some(f) = s.editor.as_ref().and_then(|e| match e {
            Editor::Workout(w) => w.form.as_ref(),
            _ => None,
        }) else {
            return Ok(());
        };
        f.exercise.as_deref().and_then(|id| s.data.exercise(id)).is_some_and(|e| e.equipment.is_some())
    };
    let Some(w) = wd(s) else { return Ok(()) };
    let Some(f) = &w.form else { return Ok(()) };
    let st = f.read(equipped)?;
    let at = f.at;
    if let Some(slot) = step_at_mut(&mut w.items, at) {
        *slot = st;
    }
    w.form = None;
    s.picker = None;
    Ok(())
}

/// The list a picker's choices go in: a column of rows on a phone, tags that wrap elsewhere.
fn pick_list() -> El {
    if ui::phone() { col() } else { row().gap(6.0).flex_wrap() }
}

/// One choice in a picker: a full-width row on a phone, a tag elsewhere.
fn pick_item(key: String, name: String) -> El {
    if !ui::phone() {
        return tag(key, name, false);
    }
    let t = ui::theme();
    row()
        .key(key)
        .role("button")
        .label(name.clone())
        .focusable(true)
        .w_full()
        .h(ui::TOUCH)
        .px(16.0)
        .center_y()
        .hover(t.hover)
        .press(t.press)
        .child(text(name).font(type_::BODY).color(t.text).truncate())
}

fn exercise_picker(s: &State) -> El {
    let q = s.pick_filter.text.to_lowercase();
    let mut list = pick_list();
    for entry in s.data.library.iter().filter(|e| crate::screens::matches(&q, &[&e.exercise.name])) {
        let x = entry.exercise.clone();
        list = list.child(pick_item(format!("px-{}", x.id), x.name.clone()).on_press(move |s: &mut State| {
            if let Some(f) = form(s) {
                f.exercise = Some(x.id.clone());
            }
            s.picker = None;
            s.pick_filter = TextEdit::new("");
        }));
    }
    picker_frame(s, "Pick an exercise", list)
}

/// Shared routines to add, warm-ups and cool-downs first.
fn routine_picker(s: &State) -> El {
    let mut list = pick_list();
    for r in &s.data.routines {
        let id = r.id.clone();
        let kind = routine_kind(r).map(|k| format!(" · {}", k.label())).unwrap_or_default();
        list = list.child(pick_item(format!("pr-{}", r.id), format!("{}{kind}", r.name)).on_press(move |s: &mut State| {
            let routines = s.data.routines.clone();
            if let Some(w) = wd(s) {
                let item = Item::Routine { routine: id.clone() };
                let warm = routines.iter().find(|r| r.id == id).and_then(routine_kind) == Some(StepKind::Warmup);
                let cool = routines.iter().find(|r| r.id == id).and_then(routine_kind) == Some(StepKind::Cooldown);
                let at = if warm {
                    0
                } else if cool {
                    w.items.len()
                } else {
                    insert_point(&w.items, &routines)
                };
                w.form = None;
                w.items.insert(at, item);
                w.sync();
            }
            s.picker = None;
        }));
    }
    if s.data.routines.is_empty() {
        list = list.child(muted("No shared routines yet. Make one on the Routines screen."));
    }
    picker_frame(s, "Add a shared routine", list)
}

fn save_workout(s: &mut State) {
    if let Err(e) = apply_form(s) {
        s.toast(format!("Finish the open step first: {e}"));
        return;
    }
    let Some(w) = wd(s) else { return };
    let name = w.name.text.trim().to_string();
    let (id, routine, description, items) = (w.id.clone(), w.routine, w.description.text.trim().to_string(), w.items.clone());
    let (stage, difficulty) = (w.stage.clone(), w.difficulty);
    if routine {
        let id = id.unwrap_or_else(|| unique_id(&name, |i| s.data.routines.iter().any(|r| r.id == i)));
        let r = Routine { id, name, items };
        match s.data.store.save_routine(&r) {
            Ok(()) => {
                s.data.refresh();
                s.routine = Some(r.id.clone());
                close(s);
                s.toast(format!("Saved {}", r.name));
            }
            Err(e) => s.toast(e.to_string()),
        }
        return;
    }
    let id = id.unwrap_or_else(|| unique_id(&name, |i| s.data.workouts.iter().any(|w| w.id == i)));
    let workout = Workout { id, name, description, stage, difficulty, items };
    match s.data.store.save_workout(&workout) {
        Ok(()) => {
            s.data.refresh();
            s.workout = Some(workout.id.clone());
            close(s);
            s.toast(format!("Saved {}", workout.name));
        }
        Err(e) => s.toast(e.to_string()),
    }
}

/// The open picker as a bottom sheet over a phone's editor: a dimmed backdrop that closes it
/// when tapped, and the sheet, its list scrolling.
pub fn picker_sheet(s: &State) -> El {
    let t = ui::theme();
    // Long lists get a set height to scroll in; short choices take only the room they need.
    let (content, tall) = match s.picker {
        Some(Pick::Exercise) => (exercise_picker(s), true),
        Some(Pick::Routine) => (routine_picker(s), true),
        Some(Pick::Workout(wi, di)) => (workout_picker(s, wi, di), true),
        Some(Pick::Stage) => (stage_choices(s), false),
        Some(Pick::Difficulty) => (difficulty_choices(s), false),
        Some(Pick::Filters) => (crate::screens::filters_sheet(s), false),
        Some(Pick::Reschedule(n)) => (crate::screens::reschedule_choices(s, n), false),
        None => return el(),
    };
    let close = |s: &mut State| {
        s.picker = None;
        s.pick_filter = TextEdit::new("");
    };
    let mut sheet = col()
        .key("sheet")
        .role("dialog")
        .w_full()
        .fill(t.card)
        .radius(20.0)
        .pt(8.0)
        .pb(16.0 + ui::bottom_inset())
        .child(row().w_full().center().pb(4.0).child(el().w(36.0).h(4.0).radius(2.0).fill(t.text_secondary.alpha(0.5))));
    sheet = if tall { sheet.h_frac(0.7).child(content.min_h(0.0).grow(1.0)) } else { sheet.child(content) };
    col()
        .key("sheet-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(el().key("sheet-scrim").w_full().grow(1.0).min_h(80.0).fill(rune::Color::BLACK.alpha(0.55)).on_press(close))
        .child(sheet)
}

/// One row of a choice sheet: key, name, whether it is the one chosen, and what choosing it does.
pub type Choice = (String, String, bool, Box<dyn Fn(&mut State)>);

/// A short list of choices in a sheet: its title, then one row each, the chosen one ticked.
pub fn choice_sheet(title: &str, rows: Vec<Choice>) -> El {
    let t = ui::theme();
    let mut c = col().key("choices").w_full().child(text(title.to_string()).font(ui::H2).color(t.text).px(20.0).pb(6.0));
    for (key, name, on, f) in rows {
        c = c.child(
            row()
                .key(key)
                .role("radio")
                .label(name.clone())
                .checked(on)
                .focusable(true)
                .w_full()
                .h(52.0)
                .px(20.0)
                .center_y()
                .hover(t.hover)
                .press(t.press)
                .child(text(name).font(type_::BODY).color(t.text).grow(1.0).min_w(0.0).truncate())
                .child(if on { text("✓").font(ui::H2).color(ui::accent()) } else { el() })
                .on_press(move |s: &mut State| {
                    f(s);
                    s.picker = None;
                }),
        );
    }
    c
}

fn stage_choices(s: &State) -> El {
    let Some(Editor::Workout(w)) = &s.editor else { return el() };
    let mut rows: Vec<Choice> = vec![(
        "st-none".into(),
        "None".into(),
        w.stage.is_none(),
        Box::new(|s: &mut State| {
            if let Some(w) = wd(s) {
                w.stage = None;
            }
        }),
    )];
    for st in &s.data.stages {
        let id = st.id.clone();
        rows.push((
            format!("st-{}", st.id),
            st.name.clone(),
            w.stage.as_deref() == Some(&st.id),
            Box::new(move |s: &mut State| {
                if let Some(w) = wd(s) {
                    w.stage = Some(id.clone());
                }
            }),
        ));
    }
    choice_sheet("Stage", rows)
}

fn difficulty_choices(s: &State) -> El {
    let Some(Editor::Workout(w)) = &s.editor else { return el() };
    let mut rows: Vec<Choice> = vec![(
        "df-none".into(),
        "None".into(),
        w.difficulty.is_none(),
        Box::new(|s: &mut State| {
            if let Some(w) = wd(s) {
                w.difficulty = None;
            }
        }),
    )];
    for d in Difficulty::ALL {
        rows.push((
            format!("df-{}", d.label()),
            d.label().into(),
            w.difficulty == Some(d),
            Box::new(move |s: &mut State| {
                if let Some(w) = wd(s) {
                    w.difficulty = Some(d);
                }
            }),
        ));
    }
    choice_sheet("Difficulty", rows)
}

/// A dropdown, as a phone shows a choice: its label, and a field showing the value that opens
/// a sheet of choices.
fn dropdown(key: &str, title: &str, value: String, pick: Pick) -> El {
    let t = ui::theme();
    col().key(format!("dd-{key}")).gap(4.0).grow(1.0).w(0.0).min_w(0.0).child(label(title.to_string())).child(
        row()
            .key(key.to_string())
            .role("button")
            .label(format!("{title}: {value}"))
            .focusable(true)
            .h(ui::TOUCH)
            .px(12.0)
            .gap(6.0)
            .radius(radius::MD)
            .fill(t.bg)
            .border(1.0, t.card_border)
            .center_y()
            .hover(t.hover)
            .child(text(value).font(type_::BODY).color(t.text).grow(1.0).min_w(0.0).truncate())
            .child(text("▾").font(type_::BODY).color(t.text_secondary))
            .on_press(move |s: &mut State| s.picker = Some(pick)),
    )
}

fn picker_frame(s: &State, title: &str, list: El) -> El {
    let t = ui::theme();
    if ui::phone() {
        // Inside `picker_sheet`: a title and close, the filter, then the choices, scrolling.
        return col()
            .key("picker")
            .w_full()
            .gap(8.0)
            .child(row().gap(8.0).px(16.0).center_y().child(text(title.to_string()).font(ui::H2).color(t.text).grow(1.0).min_w(0.0).truncate()).child(
                button("pick-close", "Close", Kind::Quiet).h(40.0).on_press(|s: &mut State| {
                    s.picker = None;
                    s.pick_filter = TextEdit::new("");
                }),
            ))
            .child(
                el().mx(16.0).h(ui::TOUCH).px(12.0).radius(radius::MD).fill(t.bg).border(1.0, t.card_border).center_y().child(
                    text_input(&s.pick_filter, type_::BODY)
                        .key("pick-filter")
                        .label("Filter")
                        .placeholder("Filter", t.text_secondary)
                        .color(t.text)
                        .w_full()
                        .on_edit(|s: &mut State| &mut s.pick_filter),
                ),
            )
            .child(col().key("pick-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec::default()).child(list));
    }
    col()
        .key("picker")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(1.0, ui::accent())
        .child(row().gap(8.0).center_y().child(text(title.to_string()).font(type_::TITLE).color(t.text)).child(spacer()).child(
            button("pick-close", "Close", Kind::Quiet).on_press(|s: &mut State| {
                s.picker = None;
                s.pick_filter = TextEdit::new("");
            }),
        ))
        .child(el().h(30.0).px(10.0).radius(radius::MD).border(1.0, t.card_border).center_y().child(
            text_input(&s.pick_filter, type_::BODY).key("pick-filter").label("Filter").color(t.text).w_full().on_edit(|s: &mut State| &mut s.pick_filter),
        ))
        .child(list)
}

// ---- Plan ----

/// A row of day toggles for a pattern; `f` gets the plan and the day index.
fn day_row(key: &str, title: &str, on: &[&'static str], f: fn(&mut PlanDraft, &'static str)) -> El {
    let phone = ui::phone();
    let mut tags = row().gap(if phone { 4.0 } else { 6.0 }).center_y().flex_wrap();
    for d in DAYS {
        let mut t = tag(format!("{key}-{d}"), if phone { d[..2].to_string() } else { d.to_string() }, on.contains(&d)).label(d.to_string());
        if phone {
            t = t.w(42.0).px(0.0);
        }
        tags = tags.child(t.on_press(on_plan(move |p| {
            f(p, d);
            p.apply_pattern();
        })));
    }
    if phone {
        return col().key(key.to_string()).gap(6.0).child(label(title.to_string())).child(tags);
    }
    row().key(key.to_string()).gap(6.0).center_y().child(label(title.to_string()).w(170.0)).child(tags)
}

fn toggle_in(list: &mut Vec<&'static str>, d: &'static str) {
    if let Some(i) = list.iter().position(|x| *x == d) {
        list.remove(i);
    } else {
        list.push(d);
        list.sort_by_key(|x| DAYS.iter().position(|y| y == x));
    }
}

fn plan_view(s: &State, p: &PlanDraft) -> El {
    let delete: Option<Action> = p.id.clone().map(|id| {
        Box::new(move |s: &mut State| match s.data.store.delete_plan(&id) {
            Ok(()) => {
                s.data.refresh();
                close(s);
                s.plan_view = None;
                s.toast("Plan deleted. Its workouts and your history are kept.");
            }
            Err(e) => s.toast(e.to_string()),
        }) as Action
    });
    let alternating = p.alternate.is_some();
    let mut days = card()
        .key("days")
        .gap(10.0)
        .child(day_row("pattern", if alternating { "WEEK 1, 3, 5… DAYS" } else { "TRAINING DAYS" }, &p.pattern, |p, d| toggle_in(&mut p.pattern, d)))
        .child(
            row()
                .gap(10.0)
                .center_y()
                .flex_wrap()
                .child(el().w(if ui::phone() { 0.0 } else { 170.0 }))
                .child(tag("alt".into(), if alternating { "☑ Alternate weeks".into() } else { "☐ Alternate weeks".into() }, alternating).on_press(on_plan(
                    |p| {
                        p.alternate = match p.alternate {
                            Some(_) => None,
                            None => Some(p.pattern.clone()),
                        };
                        p.apply_pattern();
                    },
                )))
                .child(muted(if alternating { "Every second week trains on its own days." } else { "Train on different days every second week." })),
        );
    if let Some(alt) = &p.alternate {
        days = days.child(day_row("alternate", "WEEK 2, 4, 6… DAYS", alt, |p, d| {
            if let Some(a) = &mut p.alternate {
                toggle_in(a, d)
            }
        }));
    }
    days = days.child(muted("Weeks follow these days. Change a week's own days with the day letters under its focus."));
    let sessions: usize = p.weeks.iter().map(|w| w.days.iter().filter(|d| w.train.contains(&d.day.as_str())).count()).sum();
    let (bar, foot) = toolbar(s, if p.id.is_some() { "Edit plan" } else { "New plan" }, "this plan", save_plan, delete);
    col()
        .key("plan-editor")
        .gap(16.0)
        .child(bar)
        .child(
            card()
                .gap(12.0)
                .child(field_el("Name", &p.name, "p-name".into(), |s| pd(s).map(|p| &mut p.name)))
                .child(field_el("Description", &p.description, "p-desc".into(), |s| pd(s).map(|p| &mut p.description)))
                .child(field_el("Notes (such as when to step up a bell)", &p.notes, "p-notes".into(), |s| pd(s).map(|p| &mut p.notes))),
        )
        .child(days)
        .child(row().gap(12.0).center_y().flex_wrap().child(h2("Weeks")).child(muted(format!(
            "{} weeks · {sessions} sessions. {} a day to pick its workout.",
            p.weeks.len(),
            if ui::phone() { "Tap" } else { "Click" }
        ))))
        .child(plan_grid(s, p))
        .child(foot)
}

fn plan_grid(s: &State, p: &PlanDraft) -> El {
    let t = ui::theme();
    let cols = p.columns();
    let mut head = row().key("head").gap(8.0).px(12.0).h(32.0).center_y().child(label("WEEK").w(52.0)).child(label("FOCUS AND DAYS").w(220.0));
    for d in &cols {
        head = head.child(label(d.to_uppercase()).grow(1.0).min_w(0.0));
    }
    let phone = ui::phone();
    let mut grid = col().key("grid").radius(radius::LG).fill(t.card).border(1.0, t.card_border);
    if !phone {
        grid = grid.child(head);
    }
    let n = p.weeks.len();
    for (wi, w) in p.weeks.iter().enumerate() {
        let mut mini = row().gap(3.0).center_y();
        for d in DAYS {
            mini = mini.child(day_chip(format!("wd-{wi}-{d}"), d, w.train.contains(&d)).on_press(on_plan(move |p| {
                let wk = &mut p.weeks[wi];
                let mut days = wk.train.clone();
                toggle_in(&mut days, d);
                wk.custom = true;
                // One day on or off: everything else stays on its day.
                wk.days.retain(|x| days.contains(&x.day.as_str()));
                wk.train = days;
            })));
        }
        let focus_w = if phone { 0.0 } else { 220.0 };
        let focus_box =
            el().w(focus_w).h(if phone { ui::TOUCH } else { 32.0 }).px(8.0).radius(radius::MD).fill(t.bg).border(1.0, t.card_border).center_y().child(
                text_input(&w.focus, type_::BODY)
                    .key(format!("focus-{wi}"))
                    .label(format!("Week {} focus", wi + 1))
                    .placeholder("Focus", t.text_secondary)
                    .color(t.text)
                    .w_full()
                    .on_edit_opt(move |s| pd(s).and_then(|p| p.weeks.get_mut(wi)).map(|w| &mut w.focus)),
            );
        let number =
            text(if phone { format!("Week {}", wi + 1) } else { format!("{}", wi + 1) }).font(type_::TITLE).color(t.text).w(if phone { 64.0 } else { 52.0 });
        // A phone gives the focus its own line, with the week number; the day cells go under it.
        let mut top = el();
        let mut cells = if phone {
            top = row().gap(8.0).center_y().child(number).child(focus_box.grow(1.0).min_w(0.0));
            row().gap(6.0).center_y()
        } else {
            row().gap(8.0).center_y().child(number).child(focus_box)
        };
        for d in &cols {
            if !w.train.contains(d) {
                let off = el().grow(1.0).min_w(0.0).h(36.0).center_y().px(8.0).child(ui::cell_dim("Off"));
                cells = cells.child(if phone { off.w(0.0) } else { off });
                continue;
            }
            let di = DAYS.iter().position(|x| x == d).unwrap_or(0);
            let name =
                w.days.iter().find(|x| x.day == *d).map(|x| s.data.workouts.iter().find(|y| y.id == x.workout).map_or(x.workout.clone(), |y| y.name.clone()));
            let picking = s.picker == Some(Pick::Workout(wi, di));
            cells = cells.child(
                button(
                    format!("cell-{wi}-{di}"),
                    name.clone().unwrap_or_else(|| "Pick workout".into()),
                    if picking || name.is_none() { Kind::Primary } else { Kind::Plain },
                )
                .label(format!("Week {} {d}", wi + 1))
                .px(8.0)
                .h(if phone { ui::TOUCH } else { 36.0 })
                .grow(1.0)
                .min_w(0.0)
                .on_press(move |s: &mut State| {
                    let pk = Pick::Workout(wi, di);
                    s.picker = if s.picker == Some(pk) { None } else { Some(pk) };
                    s.pick_filter = TextEdit::new("");
                }),
            );
        }
        let mut actions = row()
            .gap(4.0)
            .center_y()
            .flex_wrap()
            .child(el().w(if phone { 0.0 } else { 52.0 }))
            .child(mini)
            .child(if w.custom {
                row().gap(4.0).center_y().child(label("Own days")).child(icon(format!("reset-{wi}"), "↺", "Back to the plan's days").on_press(on_plan(
                    move |p| {
                        p.weeks[wi].custom = false;
                        p.apply_pattern();
                    },
                )))
            } else {
                el()
            })
            .child(spacer())
            .child(icon(format!("dup-{wi}"), "⧉", "Repeat this week below").on_press(on_plan(move |p| {
                let copy = p.weeks[wi].copy();
                p.weeks.insert(wi + 1, copy);
                p.apply_pattern();
            })));
        if wi > 0 {
            actions = actions.child(icon(format!("up-{wi}"), "↑", "Move week up").on_press(on_plan(move |p| {
                swap(&mut p.weeks, wi, true);
                p.apply_pattern();
            })));
        }
        if wi + 1 < n {
            actions = actions.child(icon(format!("down-{wi}"), "↓", "Move week down").on_press(on_plan(move |p| {
                swap(&mut p.weeks, wi, false);
                p.apply_pattern();
            })));
        }
        actions = actions.child(icon(format!("del-{wi}"), "✕", "Remove week").on_press(on_plan(move |p| {
            p.weeks.remove(wi);
            p.apply_pattern();
        })));
        grid = grid
            .child(el().h(1.0).w_full().fill(t.card_border))
            .child(col().key(format!("wk-{wi}")).gap(6.0).px(12.0).py(8.0).child(top).child(cells).child(actions));
        if let Some(Pick::Workout(pw, di)) = s.picker
            && pw == wi
            && !phone
        {
            grid = grid.child(el().w_full().px(12.0).py(8.0).child(workout_picker(s, wi, di)));
        }
    }
    grid.child(el().h(1.0).w_full().fill(t.card_border)).child(row().px(12.0).py(8.0).gap(8.0).child(button("add-week", "+ Add week", Kind::Quiet).on_press(
        on_plan(|p| {
            let train = p.expected(p.weeks.len());
            p.weeks.push(WeekDraft { focus: TextEdit::new(""), train, custom: false, repeat: false, from: None, days: Vec::new() });
        }),
    )))
}

/// The workouts to pick from for a plan cell, filtered as you type.
fn workout_picker(s: &State, wi: usize, di: usize) -> El {
    let q = s.pick_filter.text.to_lowercase();
    let set = move |id: Option<String>| {
        move |s: &mut State| {
            if let Some(w) = pd(s).and_then(|p| p.weeks.get_mut(wi)) {
                let day = DAYS[di];
                w.days.retain(|d| d.day != day);
                if let Some(id) = &id {
                    w.days.push(Day { day: day.into(), workout: id.clone() });
                }
            }
            s.picker = None;
            s.pick_filter = TextEdit::new("");
        }
    };
    let mut list = col().gap(6.0).child(row().child(pick_item("pw-rest".into(), "Rest day".into()).on_press(set(None))));
    let mut r = pick_list().key("pw-list");
    let mut any = false;
    for w in s.data.workouts.iter().filter(|w| crate::screens::matches(&q, &[&w.name])) {
        any = true;
        r = r.child(pick_item(format!("pw-{}", w.id), w.name.clone()).on_press(set(Some(w.id.clone()))));
    }
    list = list.child(if any { r } else { muted("No workouts match.") });
    picker_frame(s, &format!("Week {} {}", wi + 1, DAYS[di]), list)
}

pub(crate) fn save_plan(s: &mut State) {
    let Some(p) = pd(s) else { return };
    let name = p.name.text.trim().to_string();
    if name.is_empty() {
        return s.toast("Give the plan a name");
    }
    let open: usize = p.weeks.iter().map(|w| w.train.iter().filter(|d| !w.days.iter().any(|x| x.day == **d)).count()).sum();
    let origins: Vec<Option<usize>> = p.weeks.iter().map(|w| w.from).collect();
    let weeks: Vec<PlanWeek> = p
        .weeks
        .iter()
        .map(|w| PlanWeek {
            focus: w.focus.text.trim().to_string(),
            repeat: w.repeat,
            days: w.days.iter().filter(|d| w.train.contains(&d.day.as_str()) && !d.workout.is_empty()).cloned().collect(),
        })
        .collect();
    let training_days = p.pattern.iter().map(|d| d.to_string()).collect();
    let alternate_days = p.alternate.as_ref().map(|a| a.iter().map(|d| d.to_string()).collect()).unwrap_or_default();
    let (id, description, notes) = (p.id.clone(), p.description.text.trim().to_string(), p.notes.text.trim().to_string());
    let id = id.unwrap_or_else(|| unique_id(&name, |i| s.data.plans.iter().any(|p| p.id == i)));
    let mut used: Vec<&str> = Vec::new();
    for d in weeks.iter().flat_map(|w| &w.days) {
        if !used.contains(&d.workout.as_str()) {
            used.push(&d.workout);
        }
    }
    let workouts: Vec<Workout> = s.data.workouts.iter().filter(|w| used.contains(&w.id.as_str())).cloned().collect();
    let routines = s.data.routines.iter().filter(|r| workouts.iter().any(|w| w.routines().any(|x| x == r.id))).cloned().collect();
    let stages = s.data.stages.iter().filter(|st| workouts.iter().any(|w| w.stage.as_deref() == Some(&st.id))).cloned().collect();
    let plan = Plan {
        format: PLAN_FORMAT.into(),
        id,
        name,
        description,
        notes,
        equipment: Vec::new(),
        exercises: Vec::new(),
        routines,
        stages,
        workouts,
        training_days,
        alternate_days,
        weeks,
    };
    if plan.sessions().is_empty() {
        return s.toast("Pick a workout for at least one day");
    }
    // An edit of a saved plan: finished and skipped sessions follow their weeks and days.
    let saved = match s.data.all_plans.iter().find(|x| x.id == plan.id) {
        Some(old) => {
            let map = dekiru_core::model::renumbering(old, &plan, |w| origins.iter().position(|o| *o == Some(w)));
            s.data.store.save_plan_remapped(&plan, |n| map.iter().find(|(o, _)| *o == n).and_then(|(_, to)| *to))
        }
        None => s.data.store.import_plan(&plan),
    };
    s.undo = None;
    match saved {
        Ok(()) => {
            s.data.refresh();
            close(s);
            s.plan_view = Some(plan.id.clone());
            s.toast(match open {
                0 => format!("Saved {} ({} sessions)", plan.name, plan.sessions().len()),
                n => format!("Saved {} ({} sessions). {n} training day(s) have no workout yet, so they were left out.", plan.name, plan.sessions().len()),
            });
        }
        Err(e) => s.toast(e.to_string()),
    }
}
