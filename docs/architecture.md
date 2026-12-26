# Architecture

Three crates, plus tooling:

```
app/                  dekiru: the app (library), window, screens, player, voice coach  (binary: deku)
 ├─ crates/dekiru-core    domain model, sessions, event-replay player, coach lines, command grammar
 └─ crates/dekiru-store   SQLite, JSON history and backups
android/              dekiru-android: hands the dekiru library to Rune's Android host (cdylib)
tools/commands/roundtrip  speaks and transcribes the command model's training phrases (tooling only)
```

The app is the `dekiru` library: `deku` (`app/src/main.rs`) runs it on the desktop, and
`dekiru-android` on Android ([android.md](android.md)). Its `voice` feature (on by default) is
the voice coach and everything it needs.

`dekiru-core` has no I/O and no UI, so most behaviour can be tested in plain unit tests: which
step comes next, what the coach says, how a phrase is parsed. `app` is everything that touches
the screen, the disk, audio and models.

## The domain (`dekiru-core/src/model.rs`)

- **Equipment.** What an exercise is done with. Kettlebell exercises get bell weights.
- **Exercise.** A library entry: name, equipment, muscles, cue, whether it's done per side, media.
- **Workout.** A list of items. An item is a *step* (warm-up, exercise, rest or cool-down, with a
  target of reps or time, a weight or weight range, and a note), a *set* (steps repeated N times;
  more than one exercise makes it a circuit), or a *routine* reference.
- **Routine.** Steps saved once and shared, such as the standard warm-up.
- **Plan.** Weeks of workouts on training days, with optional alternating-week days, and stages.

These types are also the JSON file formats: `kbplan/5` (a plan with its workouts and routines),
`kblibrary/2` (equipment and exercises), and from the store `kbhistory/2` and `kbbackup/4`.
`assets/plans/` and `assets/library/` hold the built-in ones. The `kb` prefix is the original
name, kept so existing files keep importing.

## A session (`session.rs`)

`session::build` flattens a workout, with its routines filled in, into the steps the player walks
through. Each step has its exercise, set *k* of *n*, whether it belongs to a circuit, the rest
after it (seconds, or held until you're ready), a time target if it's timed, and `auto`: whether
it starts by itself when the rest before it ends.

`auto` starts out as the workout has it (`auto_base`: timed intervals in a row run on). The
player's **Auto-start** checkbox overrides it through `Session::auto_start`, and the app saves
the choice in the `player.auto_start` pref.

## The player is an event log (`player.rs`)

Every tap or voice command is an `Event`: `StartSet`, `EndSet`, `LogReps`, `SwitchSide`,
`AddRest`, `SkipSet`, `Pause`, `Resume`, `Undo` or `Finish`. Each one is appended to the store as
it happens. What's on screen is `replay(session, events)`, which gives the phase (`Ready`,
`Work`, `Rest`, `Feedback`, `Done`), the step, the clocks and the logged sets. This means:

- **Undo** drops the last event and replays.
- **Crash recovery and reopening** replay whatever was saved. An open run resumes when the app
  starts.
- **Timers** don't change state by themselves. `due(session, state, now)` says which event a
  timer raises (a timed set ending, a side switch halfway through a hold done on each side, an
  auto-start after a rest), and the app appends it like any other event.

## What the coach says (`coach.rs`)

`coach::lines(session, before, after, …)` compares the state before and after each event and
returns the lines to speak. `coach::timer` gives the countdown marks ("10 seconds",
"Halfway", "Rest's up"). Each thing is said once, when it's needed, and only if it changed, and a
question always comes last. `coach::screen_line` describes the screen for the command model. See
[voice.md](voice.md).

## Storage (`dekiru-store`)

SQLite (bundled rusqlite) is the source of truth. `schema.rs` is an ordered list of migrations,
applied by `PRAGMA user_version`. The tables hold the library (`exercises`, `equipment`),
`workouts`, `routines`, `plans` with `plan_sessions` and `stages`, runs with their raw `events`,
one row per logged set in `sets` (so stats are plain SQL), and `prefs` for settings. JSON is only
how data enters and leaves: import, export, backup.

A plan's progress is not stored: it is the planned sessions (`runs.plan_session`, the session's
ordinal) with a finished run.

Sessions have dates. `plan_starts` keeps the Monday the active plan's week 1 starts (days since
1970-01-01); a session's date is that plus its week and weekday (`PlanSession::date`). "Today"
is the local date (`data::today()`, from `localtime_r`; `DEKIRU_TODAY=2026-12-28` overrides it).
The Today screen shows the session dated today, any missed (dated before today, neither done nor
skipped), and the next after today (`rules::on_day`, `missed`, `upcoming`). A plan without a
start gets one the first time it is followed (`data::default_start`): the week it has got to is
this week, or next week if that session's day has already gone, so nothing starts out missed.
Making a plan active again does the same when nothing in it is done yet. The plan's page moves
the start a week either way. History dates, "this week" and the streak use the same local day,
and the app redraws at local midnight.

These change progress without touching history:

- **Skip** records the session in `plan_skips`: the plan moves on, and it is not done. **Skip
  all** does it for every missed session at once.
- **Pick up from today** moves the plan's start so the first session not done or skipped is next
  (`data::default_start` again): after a break, nothing is missed and nothing is skipped. It is
  the only action that moves every date, and only when chosen.
- **Reschedule** moves one session to a free date in the next two weeks (`Plan::reschedule`);
  nothing else moves.
  Sessions between its old and new day are renumbered, and `save_plan_remapped` moves runs and
  skips to their new numbers in the same transaction.
- **Start over** records a time in `plan_resets` (only runs started from then count), clears the
  plan's skips, and starts week 1 again from this week (or next).
- **Repeat week** inserts a copy of a week (marked `repeat` in the plan JSON) right after it.
  `save_plan_shifted` (a case of `save_plan_remapped`) moves later runs and skips with them,
  so finished sessions stay with their weeks. Removing an added week moves them back; runs on
  its own sessions keep their row and name but leave the plan's progress. Only added weeks can
  be removed from the plan's page.
- **Editing a plan**, or importing a new version of one already here, renumbers its sessions;
  `model::renumbering` pairs each old session with its new one by week (the editor knows where
  each week came from) and day, and `save_plan_remapped` moves runs and skips to match.

Skips, moves, Skip all and Pick up from today can be undone from Today's Undo bar
(`screens::Undo`). Backups (`kbbackup/4`) carry each plan's start, skips and last start over in
`planProgress`, so a restored plan is where it was.

## The app (`app/src`)

| File | Role |
|---|---|
| `lib.rs` | App state, the window, navigation (the phone's bottom bar, the sidebar or rail on a wider window), Back, keyboard handling, snapshot scenes. `main.rs` only runs it. |
| `data.rs` | Where files live (database, assets; on Android, assets unpacked from the library), the store, cached lists for the screens, moving data from the old app name. |
| `screens.rs`, `editors.rs` | The screens reached from the navigation, and the editors for exercises, routines, workouts and plans. On a phone, tables become list rows, editors fill the screen and pickers open as bottom sheets. |
| `active.rs` | A workout being played: session, event log, media, beeps, timers, auto-start. |
| `player_view.rs` | The player, one column as on a phone: the set view and the rest view, with the buttons that move the session on in a bar pinned to the bottom. A set has three views (`Look`: Video, Classic, No video), picked from the icon in the player's header or with V, and kept as the `player.view` preference. |
| `talk.rs` | Connects the voice coach to the player: what was heard becomes an event, with confirmation for risky commands. |
| `voice.rs` | The speech worker thread: TTS, the microphone, voice activity detection, ASR, model downloads. Audio goes through a `Duplex`: Rune's voice unit on the desktop, `android_audio.rs` (AAudio) on Android. |
| `phonemes.rs` | Text to phonemes for Piper voices, from a pronunciation dictionary. |
| `decide.rs` | Runs the command model. |
| `files.rs` | JSON import and export through the system file dialogs. |
| `ui.rs`, `icons.rs` | Shared colours, buttons and icons, the theme (`ui::dark()`), the layout widths (`ui::phone()`, `ui::compact()`) and the system bars' insets (`ui::safe()`, `ui::keyboard()`). |

The UI is [Rune](https://github.com/anomalyco/rune), pinned to one commit in the workspace
`Cargo.toml` because Rune is pre-release. Move that pin deliberately and run the snapshots
afterwards.
