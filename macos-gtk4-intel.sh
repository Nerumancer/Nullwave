#!/bin/sh
# Install GTK 4 for the Intel macOS build from Homebrew's Intel bottles.
#
# Homebrew no longer builds gtk4 bottles for Intel macOS, so "brew install
# gtk4" tries to build a large toolchain from source. The pinned formula files
# in packaging/homebrew-intel/Formula point at Homebrew's macOS 12 Monterey
# Intel bottles (gtk4 4.14.5), so Homebrew only downloads and unpacks them.
# This script makes a local Homebrew tap from those files and installs gtk4.
#
# Needs macOS on an Intel Mac and Homebrew (brew). The macOS (Intel) job in
# .github/workflows/build.yml runs this script.

set -eu

die() {
    printf 'macos-gtk4-intel.sh: %s\n' "$*" >&2
    exit 1
}

[ "$(uname -s 2>/dev/null || true)" = "Darwin" ] || die "run this script on macOS"
[ "$(uname -m 2>/dev/null || true)" = "x86_64" ] || die "run this script on an Intel Mac"
command -v brew >/dev/null 2>&1 || die "Homebrew (brew) is needed"

SCRIPT_DIR=$(CDPATH='' cd "$(dirname "$0")" && pwd)
SRC="$SCRIPT_DIR/packaging/homebrew-intel/Formula"
[ -d "$SRC" ] || die "missing $SRC"

TAP_USER=nullwave
TAP_REPO=macos-gtk
TAP_NAME="$TAP_USER/$TAP_REPO"
TAP_DIR="$(brew --repository)/Library/Taps/$TAP_USER/homebrew-$TAP_REPO"

say() { printf '%s\n' "$*"; }

say "Making the local Homebrew tap $TAP_NAME..."
rm -rf "$TAP_DIR"
mkdir -p "$TAP_DIR/Formula"
cp "$SRC"/*.rb "$TAP_DIR/Formula/"
git -C "$TAP_DIR" init -q
git -C "$TAP_DIR" add Formula
git -C "$TAP_DIR" -c user.name=Nullwave -c user.email=nullwave@users.noreply.github.com \
    commit -qm "Pinned GTK 4 bottles for Intel macOS"
git -C "$TAP_DIR" remote add origin "https://github.com/$TAP_USER/homebrew-$TAP_REPO.git"

export HOMEBREW_NO_AUTO_UPDATE=1
export HOMEBREW_NO_ANALYTICS=1
export HOMEBREW_NO_INSTALL_CLEANUP=1
export HOMEBREW_NO_VERIFY_ATTESTATIONS=1
export HOMEBREW_NO_ENV_HINTS=1

say "Trusting the local tap..."
brew trust --tap "$TAP_NAME"

# Homebrew will not install a tap formula with the same name as a formula
# already installed from homebrew/core. This build machine is disposable, so
# remove the installed core copies that collide with the pinned bottles; the
# bottles below put the libraries back at the same opt paths.
INSTALLED=$(brew list --formula --versions 2>/dev/null | awk '{print $1}' || true)
for formula in "$TAP_DIR"/Formula/*.rb; do
    name=$(basename "$formula" .rb)
    for installed in $INSTALLED; do
        case "$installed" in
            "$name" | "$name"@*)
                say "Removing homebrew/core $installed (replaced by the pinned $name)..."
                brew uninstall --ignore-dependencies --formula "$installed" >/dev/null
                ;;
        esac
    done
done

say "Installing GTK 4 from the pinned Intel bottles..."
brew install --force-bottle "$TAP_NAME/gtk4"

GTK_VERSION=$(PKG_CONFIG_PATH="$(brew --prefix)/opt/gtk4/lib/pkgconfig:${PKG_CONFIG_PATH:-}" \
    pkg-config --modversion gtk4 2>/dev/null || true)
say "GTK 4 ${GTK_VERSION:-unknown} is installed in $(brew --prefix)/opt/gtk4."
