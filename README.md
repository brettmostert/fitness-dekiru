# Dekiru

Dekiru (できる, "can do") is a kettlebell coach that runs entirely on your own device. It holds
your plans, workouts and exercise library, and plays a workout set by set with a voice coach that
talks you through it and listens for commands such as "done, twelve reps" or "I need more rest".

- **Native, no web view.** Rust with [Rune](https://github.com/anomalyco/rune), a native GPU UI.
  macOS first; Android next. A narrow window shows the phone layout (a bottom bar with Today,
  Plans, Workouts, Library and History), so the Mac app looks like the Android one.
- **Local only.** Data lives in SQLite on the device. Speech is made and understood on the device
  (Piper, Supertonic or Kokoro to speak, Parakeet to listen, a small fine-tuned decision model to
  work out what was meant). Nothing is sent to a server.
- **Your data stays portable.** Plans, the library, history and full backups import and export
  as JSON.

The app is called Dekiru. Its executable is `deku`.

## Quick start (macOS)

You need macOS 13 or later on Apple silicon, the Xcode command-line tools and
[rustup](https://rustup.rs). `rust-toolchain.toml` pins the Rust version, and rustup installs it
on the first build.

```sh
cargo run -p dekiru                 # build and open the app
cargo test --workspace              # the tests (model-dependent ones skip themselves)
tools/bundle-macos.sh               # build target/Dekiru.app (release)
open target/Dekiru.app
```

The first build downloads sherpa-onnx's prebuilt static libraries, so it needs a network
connection. The voice models aren't in the repo. The app downloads them the first time you press
**Set up voice**, into `~/Library/Application Support/app.dekiru/models`. The command model has
no download yet: build it with `tools/commands/train.sh` and copy it there (see
[docs/command-model.md](docs/command-model.md)).

## Repository layout

| Path | What it is |
|---|---|
| `app/` | The `dekiru` crate: the window, screens, editors, the session player and the voice coach (binary `deku`). |
| `crates/dekiru-core/` | The domain model, sessions, the event-replay player, what the coach says, and the spoken-command grammar. No I/O. |
| `crates/dekiru-store/` | SQLite storage, and JSON history and backups. |
| `android/` | The Android build: hands the app to Rune's Android host (see [docs/android.md](docs/android.md)). |
| `assets/` | The built-in plan, exercise library, demo videos and cue sounds (bundled into the app). |
| `tools/bundle-macos.sh` | Builds `Dekiru.app`. |
| `tools/android.sh` | Builds Dekiru for Android and runs it on an emulator or phone. |
| `tools/commands/` | Everything that builds the voice command model: data generation, training, export, evaluation. |
| `tools/convert_plan.py` | One-off converter that made the built-in plan from its original Markdown. |
| `docs/` | How it all works and how to rebuild it. |

## Documentation

- [Development](docs/development.md): building, testing, snapshots, bundling, CI, environment variables.
- [Architecture](docs/architecture.md): the crates, the data model and file formats, the event-replay player.
- [Voice coach](docs/voice.md): speech in and out, the models and where they come from, timing, what the coach says.
- [Command model](docs/command-model.md): how voice commands are understood, and how to rebuild the model step by step.
- [Android](docs/android.md): setting up, building and running on an emulator or phone, and what's different there.
- [Third-party software and models](THIRD_PARTY.md).

## Status

Phase 1 (plans, workouts, library, player, history) and phase 2 (the voice coach) are working on
macOS. Android runs everything but the voice coach, on the emulator. Next up: voice on Android,
progressive targets, and exercise videos (phase 3). There's no
continuous delivery: CI runs the checks, and builds are made locally.

## License

MIT, see [LICENSE](LICENSE). Models the app downloads have their own licences, listed in
[THIRD_PARTY.md](THIRD_PARTY.md).
