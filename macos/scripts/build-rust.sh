#!/bin/sh
# Builds the typetest-ffi static library and generates its Swift bindings into macos/Generated.
# Run by the Xcode "Build Rust" phase; also works standalone from any directory.
set -eu

export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
# Match the app's deployment target (Homebrew's prebuilt std targets the current macOS anyway).
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-26.0}"

repo="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$repo"

if [ "${CONFIGURATION:-Debug}" = "Release" ]; then
    profile=release
    cargo build -p typetest-ffi --lib --release
else
    profile=debug
    cargo build -p typetest-ffi --lib
fi

cargo run -q -p typetest-ffi --bin uniffi-bindgen -- generate \
    --library "target/$profile/libtypetest_ffi.dylib" \
    --language swift \
    --out-dir macos/Generated

# Xcode links the static library by name; keep a stable path for both profiles.
mkdir -p target/ffi
cp "target/$profile/libtypetest_ffi.a" target/ffi/libtypetest_ffi.a
