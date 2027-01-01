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

python3 "$ROOT/scripts/mocks.py" &
MOCKS=$!
trap 'kill $MOCKS; rm -rf "$BIN"' EXIT
sleep 1
"$BIN/test" "$OUT"
