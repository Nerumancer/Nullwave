#!/bin/sh
# Package Nullwave for Windows from an MSYS2 shell.
#
# Supports three architectures:
#   x86_64  MSYS2 UCRT64 shell,     target x86_64-pc-windows-gnu   (default)
#   i686    MSYS2 MINGW32 shell,    target i686-pc-windows-gnu
#   arm64   MSYS2 CLANGARM64 shell, target aarch64-pc-windows-gnullvm
#
# Usage: ./windows-app.sh [x86_64|i686|arm64] [path/to/nullwave.exe]
# Run it in the MSYS2 shell for the arch, after
# `cargo build --release --locked --target <target>`, or let
# .github/workflows/build.yml run it.
# It writes dist/nullwave-windows-<arch>/ with:
#   bin/nullwave.exe   the app, with every DLL it needs next to it
#   lib/               GdkPixbuf loaders (for PNG and JPEG pictures)
#   share/             GLib schemas and icon themes
#   README.txt         how to start it and what it needs
#
# Needs the MSYS2 GTK 4 and pkgconf packages for that environment:
#   UCRT64:     mingw-w64-ucrt-x86_64-gtk4, mingw-w64-ucrt-x86_64-pkgconf
#   MINGW32:    mingw-w64-i686-gtk4, mingw-w64-i686-pkgconf
#   CLANGARM64: mingw-w64-clang-aarch64-gtk4, mingw-w64-clang-aarch64-pkgconf

set -eu

ARCH="x86_64"
case "${1:-}" in
    x86_64 | amd64) ARCH="x86_64"; shift ;;
    i686 | x86) ARCH="i686"; shift ;;
    arm64 | aarch64) ARCH="arm64"; shift ;;
esac

case "$ARCH" in
    x86_64)
        TARGET_TRIPLE="x86_64-pc-windows-gnu"
        DEFAULT_PREFIX="/ucrt64"
        ARCH_LABEL="x86_64"
        ;;
    i686)
        TARGET_TRIPLE="i686-pc-windows-gnu"
        DEFAULT_PREFIX="/mingw32"
        ARCH_LABEL="x86 (i686)"
        ;;
    arm64)
        TARGET_TRIPLE="aarch64-pc-windows-gnullvm"
        DEFAULT_PREFIX="/clangarm64"
        ARCH_LABEL="arm64 (aarch64)"
        ;;
esac

APP="dist/nullwave-windows-$ARCH"
ZIP_NAME="nullwave-windows-$ARCH.zip"
# The GitHub Actions Windows jobs build for the target above; a native build
# in the matching MSYS2 shell writes target/release/nullwave.exe.
# Call with an explicit path to override: ./windows-app.sh x86_64 path/to/nullwave.exe
BIN="${1:-}"
if [ -z "$BIN" ]; then
    for candidate in "target/$TARGET_TRIPLE/release/nullwave.exe" target/release/nullwave.exe; do
        if [ -f "$candidate" ]; then
            BIN="$candidate"
            break
        fi
    done
fi

say() { printf '%s\n' "$*"; }
die() { printf 'windows-app.sh: %s\n' "$*" >&2; exit 1; }

[ -f Cargo.toml ] || die "run this script from a Nullwave source checkout (Cargo.toml not found)"
if [ -z "$BIN" ] || [ ! -f "$BIN" ]; then
    die "nullwave.exe is missing; run: cargo build --release --locked (or --target $TARGET_TRIPLE)"
fi

VERSION=$(awk -F'"' '/^\[package\]/ { p = 1; next } /^\[/ { p = 0 } p && /^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)
[ -n "$VERSION" ] || die "cannot read the version from Cargo.toml"

PREFIX="${MINGW_PREFIX:-$DEFAULT_PREFIX}"
[ -d "$PREFIX/bin" ] || die "this script must run in an MSYS2 shell for $ARCH (no $PREFIX/bin)"
command -v ldd >/dev/null 2>&1 || die "ldd is missing; run this script in an MSYS2 shell"

say "Collecting the DLLs $BIN needs for $ARCH..."
rm -rf "$APP"
mkdir -p "$APP/bin" "$APP/lib" "$APP/share"

cp "$BIN" "$APP/bin/nullwave.exe"

# Print the MSYS2 DLL paths that ldd lists for one file.
collect() {
    ldd "$1" 2>/dev/null | awk -v p="$PREFIX" '
        index($0, "=> " p "/") { print $3 }
        $0 ~ "^[ \t]*" p "/" { print $1 }
    ' || true
}

# Every DLL from $PREFIX/bin that the app or a pixbuf loader uses, copied next
# to the .exe. Windows looks for DLLs in the folder of the .exe first.
{
    collect "$APP/bin/nullwave.exe"
    for loader in "$PREFIX"/lib/gdk-pixbuf-2.0/2.10.0/loaders/*.dll; do
        if [ -f "$loader" ]; then
            collect "$loader"
        fi
    done
} | sort -u | while IFS= read -r dll; do
    if [ -f "$dll" ]; then
        cp "$dll" "$APP/bin/"
    fi
done

# GdkPixbuf loaders: PNG and JPEG pictures in the chat need them.
PIXBUF_DIR="$PREFIX/lib/gdk-pixbuf-2.0/2.10.0"
if [ -d "$PIXBUF_DIR/loaders" ]; then
    mkdir -p "$APP/lib/gdk-pixbuf-2.0/2.10.0/loaders"
    cp "$PIXBUF_DIR"/loaders/*.dll "$APP/lib/gdk-pixbuf-2.0/2.10.0/loaders/" 2>/dev/null || true
    if [ -f "$PIXBUF_DIR/loaders.cache" ]; then
        cp "$PIXBUF_DIR/loaders.cache" "$APP/lib/gdk-pixbuf-2.0/2.10.0/"
    fi
fi

# GLib schemas: GTK 4 reads its settings from here.
SCHEMA_DIR="$PREFIX/share/glib-2.0/schemas"
if [ -d "$SCHEMA_DIR" ]; then
    mkdir -p "$APP/share/glib-2.0/schemas"
    for file in "$SCHEMA_DIR"/*.xml "$SCHEMA_DIR"/gschemas.compiled; do
        if [ -f "$file" ]; then
            cp "$file" "$APP/share/glib-2.0/schemas/"
        fi
    done
fi

# Icon themes: the file picker and GTK widgets use them.
for theme in Adwaita hicolor; do
    if [ -d "$PREFIX/share/icons/$theme" ]; then
        mkdir -p "$APP/share/icons/$theme"
        cp -r "$PREFIX/share/icons/$theme/." "$APP/share/icons/$theme/"
    fi
done

cat > "$APP/README.txt" <<EOF
Nullwave for Windows ($ARCH_LABEL), version $VERSION

Start: double-click bin\\nullwave.exe (or make a shortcut to it). A console
window opens with it; leave that window open while Nullwave runs.

Keep bin, lib and share together in this folder. Nullwave loads the GTK 4
runtime from them; nothing is installed on the system.

Bluetooth: turn Bluetooth on in Settings > Bluetooth & devices. Nullwave uses
Bluetooth Low Energy. You need Windows 10 (version 1809 or newer) or
Windows 11 with a Bluetooth LE adapter.

Updates: the in-app [ SETTINGS ] > [ UPDATE ] works on Linux only. To update
on Windows, download the newest $ZIP_NAME from
https://github.com/Nerumancer/Nullwave/releases and replace this folder.

This build was made by GitHub Actions. It has not been tested on a real
Windows machine yet. See README.md in the repository for details.
EOF

say ""
say "Built $APP ($ARCH_LABEL, Nullwave $VERSION)"
say "Files in bin: $(find "$APP/bin" -maxdepth 1 -type f | wc -l | tr -d ' ')"
say "Folder size: $(du -sh "$APP" | awk '{print $1}')"
say ""
say "Zip it with:  powershell -NoProfile -Command \"Compress-Archive -Path $APP -DestinationPath $ZIP_NAME\""
