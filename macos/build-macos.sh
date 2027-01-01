#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/dist/NodyPulse.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"

swiftc -O -whole-module-optimization -target arm64-apple-macos13.0 \
  "$ROOT"/macos/Sources/*.swift -o "$APP/Contents/MacOS/NodyPulse"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>NodyPulse</string>
  <key>CFBundleIdentifier</key><string>com.nodytech.pulse</string>
  <key>CFBundleName</key><string>Nody Pulse</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <!-- 사용자가 적은 로컬·사설망 주소는 대부분 http라서 허용한다. -->
  <key>NSAppTransportSecurity</key>
  <dict><key>NSAllowsArbitraryLoads</key><true/></dict>
</dict>
</plist>
PLIST

# 배포용 인증서 없이 이 컴퓨터에서 실행할 수 있게만 서명한다.
codesign --force --sign - "$APP"
echo "Built $APP ($VERSION)"
