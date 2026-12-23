#!/bin/sh
# Install GTK 4 for the Intel macOS build into /usr/local/nw-gtk.
#
# Homebrew no longer ships Intel bottles of gtk4 for macOS, so this wrapper
# runs macos-gtk4-intel.py, which pours pinned Homebrew Intel bottles into an
# isolated prefix without changing Homebrew's own Cellar or opt links.
set -eu

here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
exec python3 "$here/macos-gtk4-intel.py" "$@"
