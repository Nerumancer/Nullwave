#!/bin/sh
# Install GTK 4 for the Intel macOS build into /usr/local/nw-gtk.
#
# Homebrew no longer ships Intel bottles of gtk4 for macOS, so this wrapper
# runs macos-gtk4-intel.py, which pours pinned Homebrew Intel bottles into an
# isolated prefix without changing Homebrew's own Cellar or opt links.
set -eu

PREFIX=/usr/local/nw-gtk

if [ ! -d "$PREFIX" ]; then
    sudo mkdir -p "$PREFIX"
fi
if [ ! -w "$PREFIX" ]; then
    sudo chown "$(id -u):$(id -g)" "$PREFIX"
fi

here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
exec python3 "$here/macos-gtk4-intel.py" "$@"
