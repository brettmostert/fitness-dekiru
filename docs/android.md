# Android

Dekiru runs on Android as the same app: the `dekiru` library (`app/`) is the whole app, and the
`dekiru-android` crate (`android/`) only hands it to Rune's Android host. There's no Gradle
project; Rune's CLI builds, signs and installs the APK.

**Status:** the screens, plans, editors, the player and the voice coach (speaking and listening)
work on the emulator.

## Setup (once)

1. **Android Studio**, with the SDK. From its SDK Manager (or `sdkmanager`), install:
   - the Android 16 platform (`platforms;android-36`) and build tools (`build-tools;36.1.0`).
     Rune's Kotlin uses Android 14 classes, so an older platform doesn't compile;
   - an NDK (`ndk;30.0.16248370` is what's been used);
   - an emulator image. On Apple silicon it's arm64, which is the ABI the build makes.
2. **Rust targets**, in the rustup toolchain the repo pins:
   `rustup target add aarch64-linux-android x86_64-linux-android`.
3. **Rune's CLI**, at the Rune revision in the workspace `Cargo.toml`:
   ```sh
   cargo install --locked --git https://github.com/anomalyco/rune --rev <rev> rune-cli
   ```

Homebrew's Rust has no Android targets. Rustup's `cargo` (in `~/.cargo/bin`) must come first on
`PATH` when building; `tools/android.sh` makes sure of it. Kotlin and the JDK come from inside
Android Studio, so neither needs installing separately.

## Build and run

Start an emulator (Android Studio's Device Manager, or `emulator -avd <name>`), or plug in a phone
with USB debugging on, then:

```sh
tools/android.sh          # build, install and launch
tools/android.sh build    # just the APK: target/android/dekiru-android/dekiru-android-arm64-v8a.apk
tools/android.sh logs     # the app's log (adb logcat -s Rune)
tools/android.sh run --no-default-features   # without the voice coach
```

The first build compiles everything for arm64 and takes a few minutes; later ones are quick.
`android/Cargo.toml` holds the build settings (`[package.metadata.rune.android]`: ABI, compile
SDK, the Kotlin sources) and `android/AndroidManifest.xml` the app's identity (`app.dekiru`).

A debug build (the default) is debuggable, so its files can be read without root:
`adb shell run-as app.dekiru tail files/data/app.dekiru/voice.log` (the voice coach's log), or
`ls files/data/app.dekiru` for the database and models.

Drive it from the command line with `adb shell input tap X Y`, `adb shell input keyevent 4`
(Back) and `adb exec-out screencap -p > screen.png`; `adb shell cmd uimode night yes` switches the
emulator to dark mode.

## What's different on a phone

- **Data** lives in the app's private storage (Rune's `AppDirs` gives `filesDir`), and isn't
  backed up by Android (`allowBackup="false"`): use Settings → Export full backup.
- **Assets** (`assets/`: the library, the built-in plan, videos, sounds) are built into the
  library (`app/build.rs` lists them for Android builds only) and unpacked beside the database on
  first launch and after an update (`data::assets_dir`).
- **System bars.** The app draws edge to edge. Content keeps below the status bar; the bottom bar
  reaches under the gesture bar; a workout's action bar, editors and sheets keep above it; while
  the keyboard is up, the bottom bar steps aside and content keeps above the keyboard
  (`ui::safe`, `ui::keyboard`).
- **Back** closes one thing at a time, innermost first: the view menu or End confirmation, a
  sheet, an armed confirm button, a step form, an editor (it asks once: a second Back closes
  without saving), a detail page, then the screen goes to Today, and on Today Android puts the app
  away. In a workout, Back never ends or hides it. (`back` in `app/src/lib.rs`; the root
  element's `on_back_gesture` takes it on Android, and Escape does the same on the desktop.)
- **The screen stays on** through a workout. Rune's keep-awake does nothing on Android yet, so
  `android/kotlin/app/dekiru/DekiruActivity.kt` (Rune's activity, extended) asks the app once a
  second (`DekiruNative.wantsAwake`, exported from `android/src/lib.rs`) and sets
  `FLAG_KEEP_SCREEN_ON`.
- **A workout survives the app being killed:** its events are stored as they happen, and it
  resumes on the next launch, as on the desktop.

## Voice

The voice coach is the same as on the desktop (speech made with Supertonic, Piper or Kokoro,
heard with Silero and Parakeet, all on the phone), with three differences:

- **Audio** goes through AAudio (`app/src/android_audio.rs`), as Rune's echo-cancelled voice unit
  has no Android backend yet: one stream for the speaker, and one for the microphone that is open
  only while listening is on. The coach never listens while it talks, so no echo cancellation is
  needed. voice.log notes the microphone's level once after it opens, so a muted one shows.
- **The microphone permission** (`RECORD_AUDIO`) is asked for when listening is first turned on,
  not at launch. `DekiruActivity` asks Android and tells the app (`WANTS_MIC`, `MIC` in
  `app/src/lib.rs`); refused, the coach still speaks, the mic button says "Mic not allowed", and
  pressing it asks again (or, refused for good, Android's settings for Dekiru allow it).
- **Packaging.** sherpa-onnx's Android libraries are two shared libraries
  (`libsherpa-onnx-c-api.so`, `libonnxruntime.so`, downloaded by its build), and Rune's packager
  puts only the app's own library in the APK, so `tools/android.sh` adds them afterwards
  (whatever the app's library needs that Android doesn't provide), checks nothing is missing, and
  re-aligns and re-signs the APK. That's also why it builds with `--skip-so-check`.

The models (about 610 MB for the default voice, once) download in the app as on the desktop. The
command model (`kb-commands-v1`) has no download yet anywhere, so on a phone voice commands go
through the grammar alone.

**Memory.** With the models loaded the app takes about 1.2 GB. A phone has room; an emulator
with 2–4 GB of RAM swaps and gets slower the longer it runs, so give the virtual device 6 GB or
more (Device Manager, Edit, Advanced: RAM).
