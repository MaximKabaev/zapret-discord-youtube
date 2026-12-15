#!/bin/sh
# Build Zapret.app and the .dmg on a Mac (Apple Silicon).
# Needs: Xcode Command Line Tools (xcode-select --install), Rust (rustup.rs), Node.js LTS.
set -eu
APP="$(cd "$(dirname "$0")/.." && pwd)"
cd "$APP"
command -v cargo >/dev/null || { echo "Rust is missing: https://rustup.rs"; exit 1; }
command -v npm >/dev/null || { echo "Node.js is missing: https://nodejs.org"; exit 1; }
./scripts/fetch-mac-engine.sh
npm ci --no-audit --no-fund
npx tauri build
VER="$(node -p "require('./package.json').version")"
mkdir -p "$APP/release"
cp src-tauri/target/release/bundle/dmg/*.dmg "$APP/release/Zapret-App-$VER-macos-arm64.dmg"
echo "==> $APP/release/Zapret-App-$VER-macos-arm64.dmg"
