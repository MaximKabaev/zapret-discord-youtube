#!/bin/sh
# Zapret app: install or repair the macOS engine (zapretd from naladwepo/zapret-for-mac).
# Run as root by the app via the standard macOS password prompt:
#   setup.sh <engine resources dir> <app state dir> <engine data dir>
# Safe to run again: it only (re)installs our own files and fixes permissions.
set -eu
RES="$1"
STATE="$2"
DATA="${3:-/Library/Application Support/zapret-mac}"
DEFAULT_DATA="/Library/Application Support/zapret-mac"
PLIST="/Library/LaunchDaemons/io.zapretmac.zapretd.plist"
BIN="$DEFAULT_DATA/bin"

fresh=0
if [ ! -f "$PLIST" ] || { [ "$DATA" = "$DEFAULT_DATA" ] && [ ! -x "$BIN/zapretd" ]; }; then
  fresh=1
  DATA="$DEFAULT_DATA"
fi

install -d -m 0755 "$DATA" "$DATA/strategies" "$DATA/fakes" "$DATA/state"
install -d -m 0775 -g admin "$DATA/lists"

if [ "$DATA" = "$DEFAULT_DATA" ]; then
  # Our own install: always refresh binaries, strategies and fakes from the app bundle.
  install -d -m 0755 "$BIN"
  for f in zapretd zaprctl; do
    cp -X "$RES/$f" "$BIN/$f.new"
    chmod 0755 "$BIN/$f.new"
    xattr -c "$BIN/$f.new" 2>/dev/null || true
    mv -f "$BIN/$f.new" "$BIN/$f"
  done
  cp -X "$RES"/strategies/*.toml "$DATA/strategies/"
  cp -X "$RES"/fakes/*.bin "$DATA/fakes/"
  for f in "$RES"/lists/*.txt; do
    n="$(basename "$f")"
    [ -f "$DATA/lists/$n" ] || cp -X "$f" "$DATA/lists/$n"
  done
fi

# The app (an administrator account) manages the lists and one strategy file; nothing else.
chgrp admin "$DATA/lists"
chmod 0775 "$DATA/lists"
for f in list-general-user.txt list-exclude-user.txt ipset-exclude-user.txt ipset-all.txt list-exclude-app.txt; do
  [ -f "$STATE/lists/$f" ] && cp -X "$STATE/lists/$f" "$DATA/lists/$f"
  [ -f "$DATA/lists/$f" ] || : > "$DATA/lists/$f"
  chgrp admin "$DATA/lists/$f"
  chmod 0664 "$DATA/lists/$f"
done
APP_TOML="$DATA/strategies/zapret-app.toml"
if [ -s "$STATE/utils/zapret-app.toml" ]; then
  cp -X "$STATE/utils/zapret-app.toml" "$APP_TOML"
fi
[ -f "$APP_TOML" ] || : > "$APP_TOML"
chown root:admin "$APP_TOML"
chmod 0664 "$APP_TOML"

if [ "$fresh" = 1 ]; then
  # Start straight away with the app's strategy.
  if [ -s "$APP_TOML" ]; then
    printf 'zapret-app\n' > "$DATA/state/active-strategy"
    chmod 0600 "$DATA/state/active-strategy"
  fi
  "$BIN/zapretd" install-daemon --plist "$PLIST" --data "$DATA" --transport divert --allow-vpn
  echo "Installed the zapret engine in $DATA"
else
  LABEL="io.zapretmac.zapretd"
  if ! launchctl print "system/$LABEL" >/dev/null 2>&1; then
    launchctl bootstrap system "$PLIST" || true
  elif [ "$DATA" = "$DEFAULT_DATA" ]; then
    # Pick up the refreshed binary.
    launchctl kickstart -k "system/$LABEL" || true
  fi
  echo "Repaired access to the zapret engine in $DATA"
fi
