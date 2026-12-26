# Architecture

Three crates, plus tooling:

```
app/                  dekiru: window, screens, editors, player view, voice coach   (binary: deku)
 ├─ crates/dekiru-core    domain model, sessions, event-replay player, coach lines, command grammar
 └─ crates/dekiru-store   SQLite, JSON history and backups
tools/commands/roundtrip  speaks and transcribes the command model's training phrases (tooling only)
```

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

## The app (`app/src`)

| File | Role |
|---|---|
| `main.rs` | App state, the window, the sidebar, keyboard handling, snapshot scenes. |
| `data.rs` | Where files live (database, assets), the store, cached lists for the screens, moving data from the old app name. |
| `screens.rs`, `editors.rs` | The screens reached from the sidebar, and the editors for exercises, routines, workouts and plans. |
| `active.rs` | A workout being played: session, event log, media, beeps, timers, auto-start. |
| `player_view.rs` | The player, one column as on a phone: the set view and the rest view. |
| `talk.rs` | Connects the voice coach to the player: what was heard becomes an event, with confirmation for risky commands. |
| `voice.rs` | The speech worker thread: TTS, the microphone, voice activity detection, ASR, model downloads. |
| `phonemes.rs` | Text to phonemes for Piper voices, from a pronunciation dictionary. |
| `decide.rs` | Runs the command model. |
| `files.rs` | JSON import and export through the system file dialogs. |
| `ui.rs`, `icons.rs` | Shared colours, buttons and icons. |

The UI is [Rune](https://github.com/anomalyco/rune), pinned to one commit in the workspace
`Cargo.toml` because Rune is pre-release. Move that pin deliberately and run the snapshots
afterwards.
