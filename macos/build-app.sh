#!/bin/bash
# Build decumuloFire.app for Apple Silicon (arm64). Run this ON THE MAC from the project folder:
#   ./macos/build-app.sh
# Requirements (one-time, no GitHub needed):
#   xcode-select --install                                   # Apple command line tools (clang + linker)
#   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust toolchain
set -euo pipefail
cd "$(dirname "$0")/.."
if [ ! -f Cargo.toml ]; then
    echo "Cargo.toml non trovato in $(pwd)." >&2
    echo "Lancia lo script dalla cartella 'decumulofire' scompattata:  cd .../decumulofire && ./macos/build-app.sh" >&2
    exit 1
fi

TARGET=aarch64-apple-darwin
APP=dist/decumuloFire.app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

if ! xcode-select -p >/dev/null 2>&1; then
    echo "Mancano gli strumenti Apple: esegui  xcode-select --install  e riprova." >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
    [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
    echo "Rust non trovato: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
    exit 1
fi

echo "==> Compilo decumulofire $VERSION per $TARGET"
rustup target add "$TARGET" >/dev/null 2>&1 || true
cargo build --release --target "$TARGET"

echo "==> Creo $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/$TARGET/release/decumulofire" "$APP/Contents/MacOS/decumulofire"
sed "s/__VERSION__/$VERSION/g" macos/Info.plist > "$APP/Contents/Info.plist"
cp LICENSE "$APP/Contents/Resources/LICENSE"

echo "==> Icona"
ICONSET="$(mktemp -d)/decumuloFire.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
    sips -z $s $s macos/icon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
    sips -z $((s * 2)) $((s * 2)) macos/icon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/decumuloFire.icns"

echo "==> Firma ad-hoc (uso locale)"
codesign --force --deep --sign - "$APP"

# First run: bring over the existing portfolio (if this folder has one).
# Skipped by release.sh (DECUMULOFIRE_RELEASE=1): a release build must not touch local data.
DATA="$HOME/Library/Application Support/decumuloFire"
if [ -z "${DECUMULOFIRE_RELEASE:-}" ]; then
OLD_DATA="$HOME/Library/Application Support/FireSim"
if [ ! -e "$DATA" ] && [ -d "$OLD_DATA" ]; then
    mv "$OLD_DATA" "$DATA"
    echo "==> dati spostati da $OLD_DATA a $DATA"
fi
if [ -f portfolio.ini ] && [ ! -f "$DATA/portfolio.ini" ]; then
    mkdir -p "$DATA"
    cp portfolio.ini "$DATA/portfolio.ini"
    echo "==> portfolio.ini copiato in $DATA"
fi
fi

ditto -c -k --keepParent "$APP" "dist/decumuloFire-${VERSION}-macos-arm64.zip"
echo
echo "Fatto: $APP"
echo "  Avvia:  open $APP     (oppure trascinala in /Applicazioni)"
echo "  Dati:   $DATA/portfolio.ini"
