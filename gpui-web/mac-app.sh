#!/bin/sh
# Builds the example as a macOS app with Chromium in it, and runs it: gpui-web/mac-app.sh [mail.html | --check]
# Needs Rust, Xcode's command line tools, CMake and Ninja (brew install cmake ninja).
set -eu
here=$(pwd)
cd "$(dirname "$0")/.."
export CEF_PATH="${CEF_PATH:-$PWD/target/cef}"
mkdir -p "$CEF_PATH"
cargo build --release -p gpui-web --example mail --example helper

name="Gpui Web Test"
app="target/$name.app"
framework=$(find "$CEF_PATH" -type d -name "Chromium Embedded Framework.framework" -path "*$(uname -m | sed 's/arm64/aarch64/')*" | sort | tail -1)
[ -n "$framework" ] || { echo "CEF's framework is not in $CEF_PATH" >&2; exit 1; }

plist() { # name, identifier, extra keys
    cat <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$1</string>
<key>CFBundleExecutable</key><string>$1</string>
<key>CFBundleIdentifier</key><string>$2</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>$3
</dict></plist>
END
}

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks"
cp target/release/examples/mail "$app/Contents/MacOS/$name"
plist "$name" app.remoxio.gpui-web-test "" > "$app/Contents/Info.plist"
cp -R "$framework" "$app/Contents/Frameworks/"
# Not needed: Chromium's other languages (its own texts only) and the software 3D driver.
copy="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
find "$copy/" -name "*.lproj" ! -name "en.lproj" -prune -exec rm -r {} +
find "$copy/" -name "*vk_swiftshader*" -exec rm {} +
for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
    helper="$name Helper$kind"
    contents="$app/Contents/Frameworks/$helper.app/Contents"
    mkdir -p "$contents/MacOS"
    cp target/release/examples/helper "$contents/MacOS/$helper"
    plist "$helper" app.remoxio.gpui-web-test.helper "<key>LSUIElement</key><true/>" > "$contents/Info.plist"
    codesign --force --sign - "$app/Contents/Frameworks/$helper.app"
done
codesign --force --deep --sign - "$app/Contents/Frameworks/Chromium Embedded Framework.framework"
codesign --force --sign - "$app"

app="$PWD/$app"
cd "$here"
exec "$app/Contents/MacOS/$name" "$@"
