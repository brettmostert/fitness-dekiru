# Development

## Prerequisites

- macOS 13+ on Apple silicon, with the Xcode command-line tools (`xcode-select --install`).
- [rustup](https://rustup.rs). `rust-toolchain.toml` pins Rust 1.99.1 with clippy and rustfmt.
  Use rustup's `cargo` (`~/.cargo/bin/cargo`); another cargo on your `PATH` may ignore the pin.
- For the command model only: Python 3.12 and [uv](https://docs.astral.sh/uv/).

The first build downloads sherpa-onnx's prebuilt static libraries (they include ONNX Runtime
1.28.2) into `target/`, so it needs a network connection. After that, builds work offline.

## Everyday commands

```sh
cargo run -p dekiru                                 # debug build, opens the window
cargo build --release -p dekiru                     # target/release/deku
tools/bundle-macos.sh                               # target/Dekiru.app, ad hoc signed
cargo fmt --all                                     # rustfmt.toml: 160 columns
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI runs the same checks (see below), so run fmt, clippy and the tests before pushing.

## Tests

`cargo test --workspace` runs everything that doesn't need downloaded models. Tests that need
the voice models look for them in `DEKIRU_MODELS`, and skip or are `#[ignore]`d without them:

```sh
export DEKIRU_MODELS="$HOME/Library/Application Support/app.dekiru/models"
cargo test --workspace                                         # also runs the fake-microphone round trips
cargo test -p dekiru -- --ignored understands_tired_phrasing   # the command model (needs kb-commands-v1)
cargo test -p dekiru -- --ignored every_exercise_is_said       # every library name is said, not spelled out
cargo test -p dekiru -- --ignored run_together_names           # Piper says names, Parakeet hears them back
DEKIRU_DOWNLOAD_TO=$(mktemp -d) cargo test -p dekiru -- --ignored downloads_and_installs   # real downloads
```

Some tests are worth knowing about:

- `dekiru-core` `whole_workouts_are_talked_through_briefly` plays whole workouts through and
  checks what the coach says between sets: word budgets, questions last, nothing cut off. Run it
  with `-- --nocapture` to print the full transcript.
- `dekiru` `catches_a_quick_answer_after_the_coach_speaks` feeds a one-word answer through a fake
  microphone right as the coach stops talking. It guards the mic timing (see
  [voice.md](voice.md#timing)).

## Snapshots

The app renders any of its scenes to a PNG without opening a window. Give each run its own
throwaway database: an open session in a reused database carries over into the next scene.

```sh
DEKIRU_DB=$(mktemp -d)/snap.db target/debug/deku --snap out.png --scene player-rest --size 390x844 --scale 1
```

`DEKIRU_TODAY=2026-12-28` sets the date the app takes as today, for the plan's dates (Today, missed
sessions, the plan grid). `DEKIRU_THEME=light` (or `dark`) overrides the theme, which otherwise
follows Settings (Match system by default). The scenes are listed in `app/src/lib.rs` (`today`, `plan`, `workouts`, `workouts-filter-sheet`, `edit-workout`, `edit-stage-sheet`,
`settings-voice`, `today-skipped`, `today-missed`, `today-reschedule`, `workout-planned-next`, `plan-reset-confirm`, `plan-repeat-week`, `plan-remove-week-confirm`, `player`, `player-classic`, `player-clock`, `player-view-menu`, `player-rest-video`, `player-rest-clock`, `player-work`, `player-rest`, `player-bell`, `player-circuit`,
`player-feedback`, `player-done`, …). Check changes at a phone size (390×844) as well as a desktop
size. The layout follows the window's width (`app/src/ui.rs`):

| Window width | Layout |
|---|---|
| under 700 | Phone: a bottom bar (Today, Plans, Workouts, Library, History; Settings from Today's gear), list rows instead of tables, a floating New button, filters on one sideways-scrolling line with a Filters sheet, full-screen editors where each step opens as its own page, dropdowns and pickers as bottom sheets, 48 px touch targets, no keyboard hints. |
| 700 to 900 | The sidebar shows only its icons, as a rail. |
| 900 and over | The full sidebar, with Settings at its foot. |

A snapshot takes the window width from `--size`. The window can be made as narrow as a phone
(360 px), to try the phone layout in the running app.

## Where things live

| What | Where |
|---|---|
| Database | `~/Library/Application Support/app.dekiru/dekiru.db` (Android: the app's private storage, see [android.md](android.md)) |
| Voice models | `…/app.dekiru/models/` (downloaded by the app, or copied in) |
| Voice log, recent clips (only with Keep recordings on) | `…/app.dekiru/voice.log`, `…/app.dekiru/voice-clips/` |
| Built-in content | `assets/` (inside the bundle: `Dekiru.app/Contents/Resources/assets`) |

The app used to be called Kettlebell (`com.kettlebell.coach`, `kettlebell.db`). When Dekiru first
starts, it moves that folder to the new name, if there's nothing there yet
(`app/src/data.rs`, `move_old_data`).

## Environment variables

| Variable | Effect |
|---|---|
| `DEKIRU_DB` | Use this database file instead of the one in the app's folder. Snapshots and tests set it. The microphone stays off when it's set, unless `DEKIRU_VOICE=1`. |
| `DEKIRU_VOICE=1` | Allow the microphone and speaker even with `DEKIRU_DB` set. |
| `DEKIRU_MODELS` | The voice models folder (default: `models/` beside the database). Tests that need models read it. |
| `DEKIRU_ASSETS` | Use another `assets/` folder. |
| `DEKIRU_DOWNLOAD_TO` | Where the ignored download test installs models. |
| `DEKIRU_SIDEBAR=collapsed`, `DEKIRU_CONTENT_W` | Snapshot layout helpers (the window width comes from `--size`). |

## The command model

The voice command model is built by the scripts in `tools/commands/`. The quickest way to
rebuild it:

```sh
tools/commands/train.sh                # from the committed training data
FRESH_DATA=1 tools/commands/train.sh   # regenerate the data too
```

See [command-model.md](command-model.md) for what each step does. One rule to remember: the
model was trained on screen descriptions written by `dekiru_core::coach::screen_line`. If you
change that function, retrain.

## Continuous integration

`.github/workflows/` runs on every push to `main` and on every pull request. There's no
deployment: releases are built locally with `tools/bundle-macos.sh`.

| Workflow | Checks |
|---|---|
| `ci.yml` | rustfmt; clippy with warnings as errors; the workspace tests on macOS; ruff on the Python tooling; shellcheck on the scripts. |
| `security.yml` | `cargo deny` (RustSec advisories, licences, banned and unknown sources, using `deny.toml`); gitleaks secret scan of the history; dependency review on pull requests. Also runs weekly, so new advisories show up. |
| `codeql.yml` | CodeQL code scanning for Rust, Python and the workflows themselves. |

Dependabot (`.github/dependabot.yml`) opens weekly updates for Cargo, the GitHub Actions and the
training environment's Python packages.
