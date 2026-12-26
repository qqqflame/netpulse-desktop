#!/bin/bash
# Собирает NetPulse.app и упаковывает его в dist/NetPulse-macos.zip.
#   ./scripts/bundle-macos.sh              — под процессор этого Mac
#   ./scripts/bundle-macos.sh --universal  — Apple Silicon + Intel в одном файле
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=dist/NetPulse.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp assets/icon/NetPulse.icns LICENSE THIRD_PARTY.txt "$APP/Contents/Resources/"

if [[ "${1:-}" == "--universal" ]]; then
  cargo build --locked --release --target aarch64-apple-darwin
  cargo build --locked --release --target x86_64-apple-darwin
  lipo -create -output "$APP/Contents/MacOS/netpulse" \
    target/aarch64-apple-darwin/release/netpulse \
    target/x86_64-apple-darwin/release/netpulse
else
  cargo build --locked --release
  cp target/release/netpulse "$APP/Contents/MacOS/netpulse"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>NetPulse</string>
  <key>CFBundleDisplayName</key><string>NetPulse</string>
  <key>CFBundleIdentifier</key><string>app.netpulse.desktop</string>
  <key>CFBundleExecutable</key><string>netpulse</string>
  <key>CFBundleIconFile</key><string>NetPulse.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION%%-*}</string>
  <key>CFBundleVersion</key><string>${VERSION%%-*}</string>
  <key>NetPulseVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- Программа живёт в строке меню и не занимает место в Dock. -->
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST

# Подпись «для себя»: без неё macOS на Apple Silicon не запустит программу.
codesign --force --deep --sign - "$APP"
codesign --verify --strict --deep "$APP"
ditto -c -k --keepParent "$APP" dist/NetPulse-macos.zip
echo "Готово: $APP и dist/NetPulse-macos.zip"