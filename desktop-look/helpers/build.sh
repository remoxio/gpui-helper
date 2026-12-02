#!/bin/sh
# Builds a helper into the folder given, beside the app's programs, where
# desktop-look looks for it: qt (needs Qt 6's development files), gtk (GTK 3's)
# or adw (libadwaita's). CC, CXX and PKG_CONFIG name another compiler's, to
# build for another processor.
set -eu
WHICH=${1:-}
OUT=${2:-target/debug}
HERE=$(dirname "$0")
PKG=${PKG_CONFIG:-pkg-config}
mkdir -p "$OUT"
case $WHICH in
    qt) ${CXX:-c++} -O2 -std=c++17 -fPIC "$HERE/desktop-look-qt.cpp" -o "$OUT/desktop-look-qt" $($PKG --cflags --libs Qt6Widgets) ;;
    gtk) ${CC:-cc} -O2 -std=c11 "$HERE/desktop-look-gtk.c" -o "$OUT/desktop-look-gtk" $($PKG --cflags --libs gtk+-3.0) ;;
    adw) ${CC:-cc} -O2 -std=c11 "$HERE/desktop-look-adw.c" -o "$OUT/desktop-look-adw" $($PKG --cflags --libs libadwaita-1) ;;
    *) echo "usage: build.sh qt|gtk|adw [folder]" >&2; exit 2 ;;
esac
echo "$OUT/desktop-look-$WHICH"
