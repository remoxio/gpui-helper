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

rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/examples/mail "$app/Contents/MacOS/$name"
cat > "$app/Contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleExecutable</key><string>$name</string>
<key>CFBundleIdentifier</key><string>app.remoxio.gpui-web-test</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
END
gpui-web/mac-chromium.sh "$app" target/release/examples/helper "$CEF_PATH"

app="$PWD/$app"
cd "$here"
exec "$app/Contents/MacOS/$name" "$@"
