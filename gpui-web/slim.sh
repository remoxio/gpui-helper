#!/bin/sh
# Copies only what an app needs of CEF on Linux or Windows: gpui-web/slim.sh <cef dir> <new dir>
# Left out: debug data, Chromium's other languages (its own texts only) and the software 3D drivers.
set -eu
from=$1
to=$2
mkdir "$to" "$to/locales"
cp "$from/locales/en-US.pak" "$to/locales/"
for file in resources.pak chrome_100_percent.pak chrome_200_percent.pak icudtl.dat v8_context_snapshot.bin CREDITS.html; do
    cp "$from/$file" "$to/"
done
if [ -f "$from/libcef.so" ]; then
    strip --strip-unneeded -o "$to/libcef.so" "$from/libcef.so"
else
    cp "$from/libcef.dll" "$from/chrome_elf.dll" "$from/d3dcompiler_47.dll" "$to/"
fi
