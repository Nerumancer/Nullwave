#!/bin/sh
# Package a built Linux Nullwave binary as .deb, .rpm and .AppImage.
#
# Usage: ./linux-package.sh [path/to/nullwave]
#   (default binary: target/release/nullwave; run from the repo root)
#
# It writes into dist/:
#   nullwave_<version>_<arch>.deb
#   nullwave-<version>-1.<arch>.rpm
#   nullwave-<version>-<arch>.AppImage
#
# Needs: dpkg-deb (dpkg-dev), rpmbuild (rpm package), install, and either
# APPIMAGETOOL pointing at appimagetool or curl to download it.
# The packages need the GTK 4.12 or newer runtime on the target machine:
#   deb: Depends: libgtk-4-1, libc6 (>= 2.39)
#   rpm: Requires: gtk4, glibc >= 2.39

set -eu

BIN="${1:-target/release/nullwave}"
APP_ID="io.github.nerumancer.Nullwave"
ROOT=$(CDPATH='' cd "$(dirname "$0")" && pwd)
cd "$ROOT"

die() { printf 'linux-package.sh: %s\n' "$*" >&2; exit 1; }

[ -f Cargo.toml ] || die "run this script from a Nullwave source checkout (Cargo.toml not found)"
[ -f "$BIN" ] || die "binary not found: $BIN (build it first with: cargo build --release --locked)"
[ -x "$BIN" ] || die "not executable: $BIN"
[ -f "packaging/$APP_ID.desktop" ] || die "missing packaging/$APP_ID.desktop"
[ -f "packaging/$APP_ID.metainfo.xml" ] || die "missing packaging/$APP_ID.metainfo.xml"
[ -f assets/icon.svg ] || die "missing assets/icon.svg"
for size in 48 64 128 256 512; do
    [ -f "assets/icon-$size.png" ] || die "missing assets/icon-$size.png"
done

VERSION=$(awk -F'"' '/^\[package\]/ { p = 1; next } /^\[/ { p = 0 } p && /^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)
[ -n "$VERSION" ] || die "cannot read the version from Cargo.toml"

ARCH=$(uname -m 2>/dev/null || true)
case "$ARCH" in
    x86_64 | amd64)
        DEB_ARCH=amd64
        RPM_ARCH=x86_64
        APPIMAGE_ARCH=x86_64
        ;;
    aarch64 | arm64)
        DEB_ARCH=arm64
        RPM_ARCH=aarch64
        APPIMAGE_ARCH=aarch64
        ;;
    *)
        die "unsupported CPU type: ${ARCH:-unknown} (supported: x86_64, aarch64)"
        ;;
esac

for tool in dpkg-deb rpmbuild install; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is missing (on Debian/Ubuntu: sudo apt install dpkg-dev rpm)"
done

WORK=$(mktemp -d "${TMPDIR:-/tmp}/nullwave-pkg.XXXXXX")
cleanup() { rm -rf "$WORK"; }
trap cleanup 0
trap 'exit 1' HUP INT TERM

mkdir -p dist

# Staging tree shared by all three packages (installed under /usr).
STAGE="$WORK/root"
mkdir -p "$STAGE/usr/bin" "$STAGE/usr/share/applications" "$STAGE/usr/share/metainfo" \
    "$STAGE/usr/share/doc/nullwave" "$STAGE/usr/share/icons/hicolor/scalable/apps"
install -m 0755 "$BIN" "$STAGE/usr/bin/nullwave"
install -m 0644 "packaging/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
install -m 0644 "packaging/$APP_ID.metainfo.xml" "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
install -m 0644 LICENSE "$STAGE/usr/share/doc/nullwave/LICENSE"
install -m 0644 assets/icon.svg "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
for size in 48 64 128 256 512; do
    install -Dm0644 "assets/icon-$size.png" \
        "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
done

# --- .deb -------------------------------------------------------------------
DEB_DIR="$WORK/deb"
mkdir -p "$DEB_DIR/DEBIAN"
cp -a "$STAGE/." "$DEB_DIR/"
cat > "$DEB_DIR/DEBIAN/control" <<EOF
Package: nullwave
Version: $VERSION
Architecture: $DEB_ARCH
Maintainer: Nerumancer <Nerumancer@users.noreply.github.com>
Installed-Size: $(du -sk "$STAGE" | awk '{print $1}')
Depends: libgtk-4-1, libc6 (>= 2.39)
Section: net
Priority: optional
Homepage: https://github.com/Nerumancer/Nullwave
Description: Bluetooth Low Energy messenger
 Nullwave links two devices directly over Bluetooth Low Energy and opens a
 native GTK 4 chat window. It needs no server, no account and no internet
 connection. Each chat is encrypted end to end.
EOF
DEB_OUT="dist/nullwave_${VERSION}_${DEB_ARCH}.deb"
dpkg-deb --root-owner-group --build "$DEB_DIR" "$DEB_OUT" >/dev/null
printf 'Built %s\n' "$DEB_OUT"

# --- .rpm -------------------------------------------------------------------
RPM_TOP="$WORK/rpm"
mkdir -p "$RPM_TOP/BUILD" "$RPM_TOP/RPMS" "$RPM_TOP/SOURCES" "$RPM_TOP/SPECS" "$RPM_TOP/SRPMS"
SPEC="$RPM_TOP/SPECS/nullwave.spec"
cat > "$SPEC" <<EOF
Name: nullwave
Version: $VERSION
Release: 1
Summary: Bluetooth Low Energy messenger
License: GPL-3.0-only
URL: https://github.com/Nerumancer/Nullwave
BuildArch: $RPM_ARCH
Requires: gtk4
Requires: glibc >= 2.39

%description
Nullwave links two devices directly over Bluetooth Low Energy and opens a
native GTK 4 chat window. It needs no server, no account and no internet
connection. Each chat is encrypted end to end.

%install
install -d %{buildroot}
cp -a "\$NULLWAVE_STAGE/." %{buildroot}/

%files
/usr/bin/nullwave
/usr/share/applications/$APP_ID.desktop
/usr/share/metainfo/$APP_ID.metainfo.xml
/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg
/usr/share/icons/hicolor/48x48/apps/$APP_ID.png
/usr/share/icons/hicolor/64x64/apps/$APP_ID.png
/usr/share/icons/hicolor/128x128/apps/$APP_ID.png
/usr/share/icons/hicolor/256x256/apps/$APP_ID.png
/usr/share/icons/hicolor/512x512/apps/$APP_ID.png
/usr/share/doc/nullwave/LICENSE

%changelog
* $(LC_ALL=C date -u '+%a %b %d %Y') Nerumancer <Nerumancer@users.noreply.github.com> - $VERSION-1
- Release $VERSION
EOF
NULLWAVE_STAGE="$STAGE" rpmbuild -bb \
    --define "_topdir $RPM_TOP" \
    --define "debug_package %{nil}" \
    --define "__os_install_post %{nil}" \
    "$SPEC" >/dev/null
RPM_BUILT="$RPM_TOP/RPMS/$RPM_ARCH/nullwave-$VERSION-1.$RPM_ARCH.rpm"
[ -f "$RPM_BUILT" ] || die "rpmbuild did not make $RPM_BUILT"
RPM_OUT="dist/nullwave-${VERSION}-1.${RPM_ARCH}.rpm"
cp "$RPM_BUILT" "$RPM_OUT"
printf 'Built %s\n' "$RPM_OUT"

# --- .AppImage --------------------------------------------------------------
APPDIR="$WORK/$APP_ID.AppDir"
mkdir -p "$APPDIR"
cp -a "$STAGE/." "$APPDIR/"
cp "packaging/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
cp assets/icon-256.png "$APPDIR/$APP_ID.png"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/nullwave" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

APPIMAGETOOL_BIN="${APPIMAGETOOL:-}"
if [ -z "$APPIMAGETOOL_BIN" ]; then
    APPIMAGETOOL_BIN="$WORK/appimagetool"
    command -v curl >/dev/null 2>&1 || die "curl is missing to download appimagetool (or set APPIMAGETOOL to an appimagetool binary)"
    printf 'Downloading appimagetool for %s...\n' "$APPIMAGE_ARCH"
    curl -fsSL -o "$APPIMAGETOOL_BIN" \
        "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${APPIMAGE_ARCH}.AppImage" \
        || die "could not download appimagetool"
    chmod 0755 "$APPIMAGETOOL_BIN"
fi
[ -x "$APPIMAGETOOL_BIN" ] || die "appimagetool is not executable: $APPIMAGETOOL_BIN"

APPIMAGE_OUT="dist/nullwave-${VERSION}-${APPIMAGE_ARCH}.AppImage"
ARCH="$APPIMAGE_ARCH" APPIMAGE_EXTRACT_AND_RUN=1 \
    "$APPIMAGETOOL_BIN" --no-appstream "$APPDIR" "$APPIMAGE_OUT" >/dev/null \
    || die "appimagetool failed"
[ -f "$APPIMAGE_OUT" ] || die "appimagetool did not make $APPIMAGE_OUT"
chmod 0755 "$APPIMAGE_OUT"
printf 'Built %s\n' "$APPIMAGE_OUT"
