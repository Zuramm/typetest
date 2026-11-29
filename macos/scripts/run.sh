#!/bin/sh
# Builds the macOS app and starts it on a test file: run.sh <file> [random <n>]
set -eu

if [ $# -lt 1 ]; then
    echo "usage: $0 <file> [random <n>]" >&2
    exit 2
fi

file="$1"
shift
case "$file" in
    /*) ;;
    *) file="$PWD/$file" ;;
esac

repo="$(cd "$(dirname "$0")/../.." && pwd)"
xcodebuild -quiet \
    -project "$repo/macos/Typetest.xcodeproj" \
    -scheme Typetest \
    -configuration Debug \
    -destination "platform=macOS,arch=arm64" \
    -derivedDataPath "$repo/target/xcode" \
    build

exec "$repo/target/xcode/Build/Products/Debug/Typetest.app/Contents/MacOS/Typetest" "$file" "$@"
