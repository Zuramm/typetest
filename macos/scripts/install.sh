#!/bin/sh
# Builds the macOS app in its Release configuration and copies it into /Applications, or into
# the directory given: install.sh [<dir>]. Replaces an installed Typetest.app.
set -eu

dest="${1:-/Applications}"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
xcodebuild -quiet \
    -project "$repo/macos/Typetest.xcodeproj" \
    -scheme Typetest \
    -configuration Release \
    -destination "platform=macOS,arch=arm64" \
    -derivedDataPath "$repo/target/xcode" \
    build

app="$repo/target/xcode/Build/Products/Release/Typetest.app"
mkdir -p "$dest"
rm -rf "$dest/Typetest.app"
ditto "$app" "$dest/Typetest.app"
echo "Installed $dest/Typetest.app"
