#!/usr/bin/env bash
# Build dist/FloatNotes.app (release build, app icon, Info.plist, ad-hoc signature).
#
#   scripts/bundle.sh            # build dist/FloatNotes.app
#   scripts/bundle.sh --install  # ...and copy it to /Applications
#   scripts/bundle.sh --dmg      # ...and make dist/FloatNotes-<version>.dmg
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"
APP="$ROOT/dist/FloatNotes.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

# rustup installed through Homebrew doesn't always put cargo on PATH.
if ! command -v cargo >/dev/null 2>&1; then
  for d in "$HOME/.cargo/bin" "$HOME"/.rustup/toolchains/stable-*/bin; do
    [ -x "$d/cargo" ] && export PATH="$d:$PATH" && break
  done
fi

echo "==> cargo build --release"
cargo build --release

echo "==> assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/floatnotes "$APP/Contents/MacOS/floatnotes"
/usr/bin/strip -x "$APP/Contents/MacOS/floatnotes"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>FloatNotes</string>
  <key>CFBundleDisplayName</key><string>FloatNotes</string>
  <key>CFBundleIdentifier</key><string>app.floatnotes</string>
  <key>CFBundleExecutable</key><string>floatnotes</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST

echo "==> app icon"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
swift scripts/make-icon.swift "$WORK/icon.png" >/dev/null
ICONSET="$WORK/AppIcon.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$WORK/icon.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$WORK/icon.png" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

echo "==> ad-hoc code signature"
codesign --force --sign - --timestamp=none "$APP" >/dev/null

echo "Built $APP"

if [ "${1:-}" = "--dmg" ]; then
  DMG="$ROOT/dist/FloatNotes-${VERSION}.dmg"
  echo "==> $DMG"
  STAGE="$WORK/dmg"
  mkdir -p "$STAGE"
  cp -R "$APP" "$STAGE/"
  ln -s /Applications "$STAGE/Applications"
  rm -f "$DMG"
  hdiutil create -quiet -volname "FloatNotes ${VERSION}" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
  echo "Built $DMG"
fi

if [ "${1:-}" = "--install" ]; then
  echo "==> installing to /Applications"
  # Stop a running copy first so the new binary is picked up.
  "$APP/Contents/MacOS/floatnotes" --quit || true
  sleep 1
  rm -rf /Applications/FloatNotes.app
  cp -R "$APP" /Applications/
  echo "Installed /Applications/FloatNotes.app — open it with: open -a FloatNotes"
fi
