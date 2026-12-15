#!/bin/sh
# Zapret app: remove the macOS engine it installed (run as root via the password prompt).
#   uninstall.sh <engine data dir>
set -u
DATA="${1:-/Library/Application Support/zapret-mac}"
PLIST="/Library/LaunchDaemons/io.zapretmac.zapretd.plist"
BIN="$DATA/bin/zapretd"
if [ -x "$BIN" ]; then
  "$BIN" uninstall-daemon --plist "$PLIST" || true
  # Only delete the folder when it is the one the app created (it has our bin/).
  rm -rf "$DATA"
  echo "Removed the zapret engine"
else
  echo "The zapret engine wasn't installed by Zapret; left it in place"
fi
