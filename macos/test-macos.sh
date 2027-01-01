#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/dist/macos-test}"
mkdir -p "$OUT"
BIN="$(mktemp -d)"

# main.swift는 파일 이름으로 진입점을 정하므로 앱 쪽 main.swift만 빼고 함께 컴파일한다.
SOURCES=()
for f in "$ROOT"/macos/Sources/*.swift; do
  [ "$(basename "$f")" = main.swift ] || SOURCES+=("$f")
done
swiftc -target arm64-apple-macos13.0 "${SOURCES[@]}" "$ROOT/macos/Tests/main.swift" -o "$BIN/test"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
AGENT="${AGENT_BIN:-$TARGET_DIR/release/nody-pulse-agent}"
if [ ! -x "$AGENT" ]; then
  AGENT="$TARGET_DIR/debug/nody-pulse-agent"
fi
if [ ! -x "$AGENT" ] && command -v cargo >/dev/null 2>&1; then
  (cd "$ROOT" && cargo build -p nody-pulse-agent)
  AGENT="$TARGET_DIR/debug/nody-pulse-agent"
fi

if [ ! -x "$AGENT" ]; then
  echo "공유 기능을 시험할 nody-pulse-agent가 없습니다. cargo를 설치하거나 AGENT_BIN 또는 CARGO_TARGET_DIR을 지정하세요." >&2
  exit 1
fi

# 업데이트 전후로 쓸 앱 두 개와, 새 버전을 내려 주는 모의 릴리스 서버
OLD="$BIN/install/NodyPulse.app"
mkdir -p "$BIN/install" "$BIN/release"
SKIP_AGENT=1 APP_OUT="$BIN/release/NodyPulse.app" APP_VERSION=9.9.9 "$ROOT/macos/build-macos.sh" >/dev/null
ditto -c -k --keepParent "$BIN/release/NodyPulse.app" "$BIN/release/NodyPulse-macOS.zip"
ditto "$BIN/release/NodyPulse.app" "$OLD"
plutil -replace CFBundleShortVersionString -string 0.0.1 "$OLD/Contents/Info.plist"
codesign --force --sign - "$OLD" 2>/dev/null

python3 "$ROOT/scripts/mocks.py" "$BIN/release/NodyPulse-macOS.zip" &
MOCKS=$!
trap 'kill $MOCKS; pkill -f "$BIN/install/NodyPulse.app" || true; rm -rf "$BIN"' EXIT
sleep 1
"$BIN/test" "$OUT" "$OLD" "$AGENT"

# 테스트 프로그램이 끝나면 바뀐 앱이 스스로 다시 떠야 한다.
for _ in $(seq 1 50); do
  pgrep -f "$BIN/install/NodyPulse.app" >/dev/null && { echo "ok   새 버전으로 다시 실행"; exit 0; }
  sleep 0.2
done
echo "FAIL 새 버전으로 다시 실행"
exit 1
