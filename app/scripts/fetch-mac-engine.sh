#!/bin/sh
# Download the pinned macOS engine (naladwepo/zapret-for-mac, MIT) into app/mac-engine/.
# The app bundles it as the "zapret-mac" resource; nothing here is executed at build time.
set -eu
VERSION="v0.2.0"
SHA256="af77f149aff2c8d6e1319af1cbe7fbf6b975474ea641f610ccbb3dc011811090"
URL="https://github.com/naladwepo/zapret-for-mac/releases/download/${VERSION}/zapret-for-mac_${VERSION}_darwin_arm64.tar.gz"

HERE="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$HERE/mac-engine"
if [ -f "$OUT/VERSION" ] && [ "$(cat "$OUT/VERSION")" = "$VERSION" ]; then
  cp "$HERE/macos/setup.sh" "$HERE/macos/uninstall.sh" "$OUT/"
  echo "mac engine $VERSION already present"; exit 0
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -fsSL "$URL" -o "$TMP/engine.tgz"
if command -v sha256sum >/dev/null 2>&1; then GOT="$(sha256sum "$TMP/engine.tgz" | cut -d' ' -f1)"; else GOT="$(shasum -a 256 "$TMP/engine.tgz" | cut -d' ' -f1)"; fi
if [ "$GOT" != "$SHA256" ]; then echo "checksum mismatch: $GOT" >&2; exit 1; fi
mkdir -p "$TMP/x"
tar -xzf "$TMP/engine.tgz" -C "$TMP/x"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$TMP/x/zapretd" "$TMP/x/zaprctl" "$OUT/"
cp -R "$TMP/x/strategies" "$TMP/x/lists" "$TMP/x/fakes" "$OUT/"
cp "$TMP/x/LICENSE" "$OUT/LICENSE.zapret-for-mac"
# The strategy tester's sites (shared with Windows).
mkdir -p "$OUT/utils"
cp "$HERE/../utils/targets.txt" "$OUT/utils/targets.txt"
cp "$HERE/macos/setup.sh" "$HERE/macos/uninstall.sh" "$OUT/"
echo "$VERSION" > "$OUT/VERSION"
echo "mac engine $VERSION -> $OUT"
