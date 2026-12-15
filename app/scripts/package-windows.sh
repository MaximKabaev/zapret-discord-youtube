#!/bin/sh
# Make the portable Windows zip from a built zapret.exe:
#   app/scripts/package-windows.sh /path/to/zapret.exe
# Output: app/release/Zapret-App-<version>-windows.zip (everything in one folder, like upstream releases).
set -eu
EXE="$1"
APP="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$APP/.." && pwd)"
VER="$(node -p "require('$APP/package.json').version" 2>/dev/null || python3 -c "import json;print(json.load(open('$APP/package.json'))['version'])")"
P="Zapret-App-$VER"
OUT="$APP/release"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$OUT"
# git archive applies .gitattributes (CRLF for .bat/.txt/.lua), exactly like a Windows checkout.
git -C "$REPO" archive --format=tar --prefix="$P/" HEAD -- bin lists lua utils .service service.bat 'general*.bat' LICENSE.txt | tar -x -C "$TMP"
cp "$EXE" "$TMP/$P/zapret.exe"
rm -f "$OUT/$P-windows.zip"
if command -v zip >/dev/null; then (cd "$TMP" && zip -qr -9 "$OUT/$P-windows.zip" "$P"); else (cd "$TMP" && python3 -m zipfile -c "$OUT/$P-windows.zip" "$P"); fi
(cd "$OUT" && sha256sum "$P-windows.zip" 2>/dev/null || shasum -a 256 "$P-windows.zip")
