#!/bin/sh
# Build the Nullwave Flatpak bundle: dist/nullwave-<version>-<arch>.flatpak
#
# Usage: ./flatpak/build-flatpak.sh [path/to/nullwave]
#   (default binary: target/release/nullwave; run from the repo root)
#
# Needs flatpak and flatpak-builder, and the GNOME runtime and SDK:
#   flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
#   flatpak install --user -y flathub org.gnome.Platform//49 org.gnome.Sdk//49
# Set FLATPAK_RUNTIME_VERSION to use another runtime version than 49.
#
# The app uses the prebuilt binary (GTK 4 comes from the org.gnome.Platform
# runtime) and the files from packaging/ and assets/; the script stages them
# next to the manifest in a temporary folder.

set -eu

BIN="${1:-target/release/nullwave}"
APP_ID="io.github.nerumancer.Nullwave"
ROOT=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

die() { printf 'build-flatpak.sh: %s\n' "$*" >&2; exit 1; }

[ -f Cargo.toml ] || die "run this script from a Nullwave source checkout (Cargo.toml not found)"
[ -f "$BIN" ] || die "binary not found: $BIN (build it first with: cargo build --release --locked)"
[ -f "flatpak/$APP_ID.yaml" ] || die "missing flatpak/$APP_ID.yaml"
[ -f "packaging/$APP_ID.desktop" ] || die "missing packaging/$APP_ID.desktop"
[ -f "packaging/$APP_ID.metainfo.xml" ] || die "missing packaging/$APP_ID.metainfo.xml"
for tool in flatpak flatpak-builder; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is missing (on Debian/Ubuntu: sudo apt install flatpak flatpak-builder)"
done

VERSION=$(awk -F'"' '/^\[package\]/ { p = 1; next } /^\[/ { p = 0 } p && /^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)
[ -n "$VERSION" ] || die "cannot read the version from Cargo.toml"

ARCH=$(uname -m 2>/dev/null || true)
case "$ARCH" in
    x86_64 | amd64) FLATPAK_ARCH=x86_64 ;;
    aarch64 | arm64) FLATPAK_ARCH=aarch64 ;;
    *) die "unsupported CPU type: ${ARCH:-unknown} (supported: x86_64, aarch64)" ;;
esac

RUNTIME_VERSION="${FLATPAK_RUNTIME_VERSION:-49}"

WORK=$(mktemp -d "${TMPDIR:-/tmp}/nullwave-flatpak.XXXXXX")
cleanup() { rm -rf "$WORK"; }
trap cleanup 0
trap 'exit 1' HUP INT TERM

# Stage the manifest and everything it lists as a source in one folder.
STAGE="$WORK/app"
mkdir -p "$STAGE"
sed "s/^runtime-version: .*/runtime-version: '$RUNTIME_VERSION'/" \
    "flatpak/$APP_ID.yaml" > "$STAGE/$APP_ID.yaml"
cp "$BIN" "$STAGE/nullwave"
cp "packaging/$APP_ID.desktop" "$STAGE/$APP_ID.desktop"
cp "packaging/$APP_ID.metainfo.xml" "$STAGE/$APP_ID.metainfo.xml"
cp assets/icon.svg "$STAGE/icon.svg"
for size in 48 64 128 256 512; do
    cp "assets/icon-$size.png" "$STAGE/icon-$size.png"
done

flatpak-builder --user --force-clean --repo="$WORK/repo" "$WORK/build" "$STAGE/$APP_ID.yaml"

mkdir -p dist
OUT="dist/nullwave-${VERSION}-${FLATPAK_ARCH}.flatpak"
flatpak build-bundle "$WORK/repo" "$OUT" "$APP_ID" \
    --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo
[ -f "$OUT" ] || die "flatpak build-bundle did not make $OUT"
printf 'Built %s\n' "$OUT"
