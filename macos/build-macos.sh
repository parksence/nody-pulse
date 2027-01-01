#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="$ROOT_DIR/dist/NodyPulse.app"
MACOS_DIR="$OUT_DIR/Contents/MacOS"

rm -rf "$OUT_DIR"
mkdir -p "$MACOS_DIR"

swiftc -O -whole-module-optimization \
  -framework AppKit \
  -framework SwiftUI \
  "$ROOT_DIR/macos/NodyPulse.swift" \
  -o "$MACOS_DIR/NodyPulse"

cat > "$OUT_DIR/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>NodyPulse</string>
  <key>CFBundleIdentifier</key>
  <string>com.nodytech.pulse</string>
  <key>CFBundleName</key>
  <string>Nody Pulse</string>
  <key>CFBundleShortVersionString</key>
  <string>0.1.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST

echo "Built native macOS app at: $OUT_DIR"
ls -lh "$MACOS_DIR/NodyPulse"
