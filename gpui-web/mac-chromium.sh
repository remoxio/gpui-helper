#!/bin/sh
# Puts a trimmed Chromium into a macOS app and signs it: mac-chromium.sh <app> <helper program> <cef folder>
# The app has its Info.plist and program already; the helper is one as examples/helper.rs.
# IDENTITY: who signs; unset, for this computer only.
set -eu
app=$1
helper=$2
cef=$3
identity=${IDENTITY:--}
value() { plutil -extract "$1" raw -o - "$app/Contents/Info.plist"; }
name=$(value CFBundleExecutable)
identifier=$(value CFBundleIdentifier)
framework=$(find "$cef/" -type d -name "Chromium Embedded Framework.framework" -path "*$(uname -m | sed 's/arm64/aarch64/')*" | sort | tail -1)
[ -n "$framework" ] || { echo "CEF's framework is not in $cef" >&2; exit 1; }

mkdir -p "$app/Contents/Frameworks"
cp -R "$framework" "$app/Contents/Frameworks/"
# Not needed: Chromium's other languages (its own texts only) and the software 3D driver.
copy="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
find "$copy/" -name "*.lproj" ! -name "en.lproj" -prune -exec rm -r {} +
find "$copy/" -name "*vk_swiftshader*" -exec rm {} +
for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
    program="$name Helper$kind"
    contents="$app/Contents/Frameworks/$program.app/Contents"
    mkdir -p "$contents/MacOS"
    cp "$helper" "$contents/MacOS/$program"
    cat > "$contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$program</string>
<key>CFBundleExecutable</key><string>$program</string>
<key>CFBundleIdentifier</key><string>$identifier.helper</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>LSUIElement</key><true/>
</dict></plist>
END
    codesign --force --sign "$identity" "$app/Contents/Frameworks/$program.app"
done
codesign --force --deep --sign "$identity" "$copy"
codesign --force --sign "$identity" "$app"
