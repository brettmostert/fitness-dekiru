#!/usr/bin/env bash
# Builds Dekiru for Android and runs it on the emulator or phone adb sees.
#   tools/android.sh            build, install and launch
#   tools/android.sh build      only build the APK (target/android/dekiru-android/)
#   tools/android.sh logs       follow the app's log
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

case "${1:-run}" in
  run) rune android run ;;
  build) rune android build ;;
  logs) adb logcat -s Rune ;;
  *) echo "usage: $0 [run|build|logs]" >&2; exit 2 ;;
esac
