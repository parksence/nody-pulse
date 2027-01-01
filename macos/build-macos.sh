#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="${APP_OUT:-$ROOT/dist/NodyPulse.app}"
# 업데이트 테스트는 다른 버전 번호로 빌드한다.
VERSION="${APP_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

ICONS="$(mktemp -d)/AppIcon.iconset"
mkdir "$ICONS"
swift "$ROOT/macos/make-icon.swift" "$ICONS"
iconutil -c icns "$ICONS" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$ICONS")"

swiftc -O -whole-module-optimization -target arm64-apple-macos13.0 \
  "$ROOT"/macos/Sources/*.swift -o "$APP/Contents/MacOS/NodyPulse"

# 이 Mac 공유 기능에 쓰는 에이전트도 앱 안에 함께 넣는다.
if [ "${SKIP_AGENT:-0}" != "1" ]; then
  TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
  AGENT="${AGENT_BIN:-$TARGET_DIR/release/nody-pulse-agent}"
  if [ ! -x "$AGENT" ] && command -v cargo >/dev/null 2>&1; then
    (cd "$ROOT" && cargo build --release -p nody-pulse-agent)
  fi
  if [ -x "$AGENT" ]; then
    cp "$AGENT" "$APP/Contents/MacOS/nody-pulse-agent"
    chmod +x "$APP/Contents/MacOS/nody-pulse-agent"
  fi
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>NodyPulse</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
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
if [ -x "$APP/Contents/MacOS/nody-pulse-agent" ]; then
  codesign --force --sign - "$APP/Contents/MacOS/nody-pulse-agent"
fi
codesign --force --sign - "$APP"
echo "Built $APP ($VERSION)"
