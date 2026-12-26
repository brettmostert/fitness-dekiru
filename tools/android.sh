#!/usr/bin/env bash
# Builds Dekiru for Android and runs it on the emulator or phone adb sees.
#   tools/android.sh            build, install and launch
#   tools/android.sh build      only build the APK (target/android/dekiru-android/)
#   tools/android.sh logs       follow the app's log
# Extra arguments go to `rune android build` (e.g. --release, or --no-default-features for an APK
# without the voice coach).
# Needs Android Studio (its Kotlin and JDK), the SDK with platform 36 and an NDK, and the rune CLI
# at the app's Rune revision (docs/android.md).
set -euo pipefail
cd "$(dirname "$0")/../android"

STUDIO="${ANDROID_STUDIO:-/Applications/Android Studio.app}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1)"
  export ANDROID_NDK_HOME
fi
export JAVA_HOME="${JAVA_HOME:-$STUDIO/Contents/jbr/Contents/Home}"
# rustup's cargo first: it has the Android targets (a Homebrew Rust has none).
export PATH="$HOME/.cargo/bin:$STUDIO/Contents/plugins/Kotlin/kotlinc/bin:$ANDROID_HOME/platform-tools:$PATH"

ROOT="$(cd .. && pwd)"
OUT="$ROOT/target/android/dekiru-android"
APK="$OUT/dekiru-android-arm64-v8a.apk"
ABI=arm64-v8a
TRIPLE=aarch64-linux-android
TOOLS="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"
READELF="$(ls "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-readelf | head -1)"
# What Android itself provides to apps (the NDK's stable libraries).
SYSTEM_LIBS=" libc.so libm.so libdl.so liblog.so libandroid.so libaaudio.so libz.so libGLESv2.so libGLESv3.so libEGL.so libvulkan.so libjnigraphics.so libmediandk.so libnativewindow.so libOpenSLES.so libsync.so libbinder_ndk.so libcamera2ndk.so "

needed() { "$READELF" -d "$1" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'; }

# Rune's packager puts only the app's own library in the APK, and its check stops at libraries it
# can't see. The voice coach's sherpa-onnx comes as two more shared libraries
# (libsherpa-onnx-c-api.so, libonnxruntime.so): add whatever the app's library needs, check that
# everything is then there, and re-align and re-sign the APK as Rune would have.
add_libs() {
  local profile="$1" app_so stage libs=() lib missing=0
  app_so="$ROOT/target/$TRIPLE/$profile/libdekiru_android.so"
  stage="$OUT/extra-libs"
  rm -rf "$stage" && mkdir -p "$stage/lib/$ABI"
  for lib in $(needed "$app_so"); do
    case "$SYSTEM_LIBS" in *" $lib "*) continue ;; esac
    if [ ! -f "$ROOT/target/$TRIPLE/$profile/$lib" ]; then
      echo "error: libdekiru_android.so needs $lib, which isn't in target/$TRIPLE/$profile" >&2; exit 1
    fi
    cp "$ROOT/target/$TRIPLE/$profile/$lib" "$stage/lib/$ABI/"
    libs+=("lib/$ABI/$lib")
  done
  [ ${#libs[@]} -eq 0 ] && return 0
  for so in "$stage/lib/$ABI"/*.so; do
    for lib in $(needed "$so"); do
      case "$SYSTEM_LIBS" in *" $lib "*) continue ;; esac
      [ -f "$stage/lib/$ABI/$lib" ] || { echo "error: $(basename "$so") needs $lib, which isn't packaged" >&2; missing=1; }
    done
  done
  [ $missing -eq 0 ] || exit 1
  # Stored, not compressed, so Android maps them straight from the APK.
  cp "$APK" "$OUT/unsigned.apk"
  (cd "$stage" && zip -q -0 "$OUT/unsigned.apk" "${libs[@]}")
  "$TOOLS/zipalign" -P 16 -f 4 "$OUT/unsigned.apk" "$APK"
  rm "$OUT/unsigned.apk"
  APKSIGNER_PASS=android "$TOOLS/apksigner" -J-enable-native-access=ALL-UNNAMED sign --ks "$ROOT/target/android/debug.keystore" \
    --ks-key-alias androiddebugkey --ks-pass env:APKSIGNER_PASS --key-pass env:APKSIGNER_PASS "$APK"
  echo "Added ${libs[*]} to $APK"
}

build() {
  local profile=debug arg manifest=AndroidManifest.xml
  for arg in "$@"; do [ "$arg" = --release ] && profile=release; done
  # A debug build is debuggable, so `adb shell run-as app.dekiru` reaches its files (voice.log,
  # the database, the models) on a phone or emulator image without root.
  if [ "$profile" = debug ]; then
    mkdir -p "$OUT"
    manifest="$OUT/AndroidManifest.debug.xml"
    sed 's|<application|<application android:debuggable="true"|' AndroidManifest.xml > "$manifest"
  fi
  rune android build --skip-so-check --android-manifest "$manifest" "$@"
  add_libs "$profile"
}

cmd="${1:-run}"
[ $# -gt 0 ] && shift
case "$cmd" in
  run)
    build "$@"
    adb install -r "$APK"
    adb shell am start -S -n app.dekiru/app.dekiru.DekiruActivity
    ;;
  build) build "$@" ;;
  logs) adb logcat -s Rune ;;
  *) echo "usage: $0 [run|build|logs] [rune android build options]" >&2; exit 2 ;;
esac
