#!/bin/sh
# Builds the macOS app and starts it: on its profile picker without arguments, or on a test
# file: run.sh [<file> [random <n>]]
set -eu

if [ $# -ge 1 ]; then
    file="$1"
    shift
    case "$file" in
        /*) ;;
        *) file="$PWD/$file" ;;
    esac
    set -- "$file" "$@"
fi

repo="$(cd "$(dirname "$0")/../.." && pwd)"
xcodebuild -quiet \
    -project "$repo/macos/Typetest.xcodeproj" \
    -scheme Typetest \
    -configuration Debug \
    -destination "platform=macOS,arch=arm64" \
    -derivedDataPath "$repo/target/xcode" \
    build

# Through LaunchServices so the app comes to the front like a normal launch; a binary started
# directly from a terminal stays behind it. -W waits until the app quits, -n starts a new one.
exec open -W -n "$repo/target/xcode/Build/Products/Debug/Typetest.app" --args "$@"
