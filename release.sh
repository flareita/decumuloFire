#!/bin/bash
# Release di decumuloFire: compila e impacchetta macOS (Apple Silicon), Windows (x64) e Linux (x64).
# Windows e Linux si compilano da qualsiasi sistema con zig; macOS solo su un Mac.
#
#   ./release.sh            # tutto quello che si può fare su questo sistema
#   ./release.sh mac        # solo macOS (solo su Mac)
#   ./release.sh win        # solo Windows
#   ./release.sh linux      # solo Linux
#
# Requisiti (una volta sola):
#   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust
#   cargo install cargo-zigbuild e zig (brew install zig, oppure da ziglang.org)
#   xcode-select --install                                         # solo su Mac, per il pacchetto macOS
#   python3 con Pillow                                             # solo fuori dal Mac, per l'icona Windows
#
# Risultato in dist/:
#   decumuloFire-<versione>-macos-arm64.zip
#   decumuloFire-<versione>-windows-x64.zip
#   decumuloFire-<versione>-linux-x64.tar.gz
#   SHA256SUMS-<versione>.txt
set -euo pipefail
cd "$(dirname "$0")"

WHAT="${1:-all}"
case "$WHAT" in all | mac | win | linux) ;; *) echo "Uso: $0 [all|mac|win|linux]" >&2; exit 1 ;; esac
ON_MAC=$([ "$(uname -s)" = Darwin ] && echo 1 || echo 0)
if [ "$WHAT" = mac ] && [ "$ON_MAC" = 0 ]; then
    echo "Il pacchetto macOS si crea solo su un Mac." >&2
    exit 1
fi
want() { [ "$WHAT" = all ] || [ "$WHAT" = "$1" ]; }

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
WIN_TARGET=x86_64-pc-windows-gnu
LINUX_TARGET=x86_64-unknown-linux-gnu
DIST=dist
mkdir -p "$DIST"

[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
[ -d "$HOME/.cargo/bin" ] && PATH="$PATH:$HOME/.cargo/bin"
need() { command -v "$1" >/dev/null 2>&1 || { echo "Manca '$1': $2" >&2; exit 1; }; }
need cargo "installa Rust da https://rustup.rs"

# Ridimensiona macos/icon.png: sips sul Mac, Pillow altrove.
resize_icon() { # <lato> <file di uscita>
    if command -v sips >/dev/null 2>&1; then
        sips -z "$1" "$1" macos/icon.png --out "$2" >/dev/null
    else
        python3 -c 'import sys
from PIL import Image
Image.open("macos/icon.png").convert("RGBA").resize((int(sys.argv[1]),) * 2, Image.LANCZOS).save(sys.argv[2])' "$1" "$2"
    fi
}
# Zip di una cartella (con il nome della cartella dentro l'archivio).
zip_dir() { # <cartella> <zip>
    local out
    out="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
    rm -f "$out"
    if command -v zip >/dev/null 2>&1; then
        (cd "$(dirname "$1")" && zip -qr -X "$out" "$(basename "$1")")
    else
        (cd "$(dirname "$1")" && python3 -m zipfile -c "$out" "$(basename "$1")")
    fi
}
sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

echo "==> decumuloFire $VERSION — test"
cargo test --release --quiet

ARTIFACTS=()
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# ------------------------------------------------------------------ macOS
if want mac && [ "$ON_MAC" = 1 ]; then
    echo
    echo "==> macOS (arm64)"
    DECUMULOFIRE_RELEASE=1 ./macos/build-app.sh
    ARTIFACTS+=("$DIST/decumuloFire-${VERSION}-macos-arm64.zip")
fi

# ------------------------------------------------------------------ Windows
if want win; then
    echo
    echo "==> Windows (x64) — cross-compilazione con zig"
    need zig "brew install zig, oppure da https://ziglang.org"
    need cargo-zigbuild "cargo install cargo-zigbuild"
    rustup target add "$WIN_TARGET" >/dev/null 2>&1 || true

    echo "    icona e informazioni di versione"
    PNGS=()
    for s in 16 24 32 48 64 128 256; do
        resize_icon $s "$WORK/icon_$s.png"
        PNGS+=("$WORK/icon_$s.png")
    done
    python3 windows/make_ico.py "$WORK/decumuloFire.ico" "${PNGS[@]}"

    IFS=. read -r V1 V2 V3 <<<"$VERSION"
    cat >"$WORK/app.rc" <<RC
1 ICON "decumuloFire.ico"
1 VERSIONINFO
FILEVERSION ${V1:-0},${V2:-0},${V3:-0},0
PRODUCTVERSION ${V1:-0},${V2:-0},${V3:-0},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041004B0"
    BEGIN
      VALUE "CompanyName", "decumuloFire"
      VALUE "FileDescription", "decumuloFire - portafoglio e decumulo FIRE"
      VALUE "FileVersion", "$VERSION"
      VALUE "ProductName", "decumuloFire"
      VALUE "ProductVersion", "$VERSION"
      VALUE "OriginalFilename", "decumuloFire.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0410, 0x04B0
  END
END
RC
    (cd "$WORK" && zig rc /fo app.res app.rc >/dev/null)

    echo "    compilo per $WIN_TARGET"
    DECUMULOFIRE_WIN_RES="$WORK/app.res" cargo zigbuild --release --target "$WIN_TARGET"

    PKG="$WORK/decumuloFire-${VERSION}-windows-x64"
    mkdir -p "$PKG/esempi"
    cp "target/$WIN_TARGET/release/decumulofire.exe" "$PKG/decumuloFire.exe"
    cp windows/LEGGIMI.txt "$PKG/LEGGIMI.txt"
    cp README.md "$PKG/README.md"
    cp LICENSE "$PKG/LICENSE.txt"
    cp esempi/portafoglio_esempio.csv "$PKG/esempi/"
    # Fine riga Windows per i file di testo aperti con il Blocco note.
    for f in "$PKG/LEGGIMI.txt" "$PKG/LICENSE.txt" "$PKG/esempi/portafoglio_esempio.csv"; do
        perl -pi -e 's/\r?\n/\r\n/' "$f"
    done

    ZIP="$DIST/decumuloFire-${VERSION}-windows-x64.zip"
    zip_dir "$PKG" "$ZIP"
    ARTIFACTS+=("$ZIP")
fi

# ------------------------------------------------------------------ Linux
if want linux; then
    echo
    echo "==> Linux (x64, Wayland) — compilazione con zig per glibc 2.31 e successive"
    need zig "brew install zig, oppure da https://ziglang.org"
    need cargo-zigbuild "cargo install cargo-zigbuild"
    rustup target add "$LINUX_TARGET" >/dev/null 2>&1 || true
    cargo zigbuild --release --target "$LINUX_TARGET.2.31"

    PKG="$WORK/decumuloFire-${VERSION}-linux-x64"
    mkdir -p "$PKG/esempi"
    cp "target/$LINUX_TARGET/release/decumulofire" "$PKG/decumulofire"
    cp README.md LICENSE "$PKG/"
    cp macos/icon.png "$PKG/decumuloFire.png"
    cp esempi/portafoglio_esempio.csv "$PKG/esempi/"
    TGZ="$DIST/decumuloFire-${VERSION}-linux-x64.tar.gz"
    tar -C "$WORK" --owner=0 --group=0 -czf "$TGZ" "$(basename "$PKG")"
    ARTIFACTS+=("$TGZ")
fi

if [ ${#ARTIFACTS[@]} -eq 0 ]; then
    echo "Nessun pacchetto creato." >&2
    exit 1
fi
# Nessun dato personale nei pacchetti.
for a in "${ARTIFACTS[@]}"; do
    case "$a" in
        *.zip) list=$(python3 -m zipfile -l "$a") ;;
        *) list=$(tar -tzf "$a") ;;
    esac
    if grep -q "portfolio.ini" <<<"$list"; then
        echo "ERRORE: $a contiene portfolio.ini" >&2
        exit 1
    fi
done

# ------------------------------------------------------------------ checksum
echo
(cd "$DIST" && sha256 $(for a in "${ARTIFACTS[@]}"; do basename "$a"; done)) >"$DIST/SHA256SUMS-$VERSION.txt"
echo "==> Release $VERSION pronta:"
for a in "${ARTIFACTS[@]}"; do
    printf "    %-52s %s\n" "$a" "$(du -h "$a" | cut -f1)"
done
echo "    $DIST/SHA256SUMS-$VERSION.txt"
