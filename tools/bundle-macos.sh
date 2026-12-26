#!/bin/sh
# Builds a release Dekiru.app in target/ with the plan, library, videos and sounds inside.
# The executable is `deku`; the bundle id (and data folder) is app.dekiru.
set -eu
cd "$(dirname "$0")/.."
if [ -z "${CARGO:-}" ]; then
  # rustup's cargo, which honours rust-toolchain.toml, ahead of any other cargo on PATH.
  if [ -x "$HOME/.cargo/bin/cargo" ]; then CARGO="$HOME/.cargo/bin/cargo"; else CARGO=cargo; fi
fi
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
"$CARGO" build --release -p dekiru
APP=target/Dekiru.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/deku "$APP/Contents/MacOS/deku"
cp -R assets "$APP/Contents/Resources/assets"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Dekiru</string>
  <key>CFBundleDisplayName</key><string>Dekiru</string>
  <key>CFBundleIdentifier</key><string>app.dekiru</string>
  <key>CFBundleExecutable</key><string>deku</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>The voice coach listens for commands such as "done, twelve reps". Speech is understood on this Mac and never leaves it.</string>
</dict></plist>
PLIST
# Ad hoc signature: enough to run locally and keep the microphone permission between builds.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
echo "Built $APP"
