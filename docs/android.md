# Android

Dekiru runs on Android as the same app: the `dekiru` library (`app/`) is the whole app, and the
`dekiru-android` crate (`android/`) only hands it to Rune's Android host. There's no Gradle
project; Rune's CLI builds, signs and installs the APK.

**Status:** the screens, plans, editors and the player work on the emulator. The voice coach is
off on Android for now (see [Voice](#voice)).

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
```

The first build compiles everything for arm64 and takes a few minutes; later ones are quick.
`android/Cargo.toml` holds the build settings (`[package.metadata.rune.android]`: ABI, compile
SDK, the Kotlin sources) and `android/AndroidManifest.xml` the app's identity (`app.dekiru`).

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

The voice coach is behind the `voice` feature of the `dekiru` crate (on by default, off for
Android). Without it the app builds without sherpa-onnx, ort, tokenizers or the model download;
the player has no mic button and Settings says voice isn't in this version.

sherpa-onnx does publish Android libraries, but as separate shared libraries
(`libsherpa-onnx-c-api.so`, `libonnxruntime.so`), and Rune's packager puts only the app's own
library in the APK. Turning voice on needs, in order:

1. a step after `rune android build` that adds those libraries to the APK, then re-aligns and
   re-signs it;
2. the `RECORD_AUDIO` permission, asked for when voice is first turned on;
3. checking that Rune's voice unit (echo cancellation, microphone and speaker) works on Android;
4. the model download on a phone: about 610 MB, so a Wi-Fi warning, a free-space check and
   downloads that resume.
