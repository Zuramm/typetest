#!/bin/sh
# Builds the typetest-ffi static library and generates its Swift bindings into macos/Generated.
# Run by the Xcode "Build Rust" phase; also works standalone from any directory.
set -eu

export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
# Match the app's deployment target (Homebrew's prebuilt std targets the current macOS anyway).
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-26.0}"

repo="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$repo"

# A target directory of its own: C code in dependencies (Lua) is compiled for the deployment
# target above, and its build scripts don't notice when that changes, so objects from a plain
# `cargo build`/`cargo test` (built for the running macOS) would otherwise be linked in.
target=target/macos
export CARGO_TARGET_DIR="$target"

# Always optimized, also for the app's Debug configuration: unoptimized, the typing engine is
# several times slower per keystroke (see `cargo run --release -p typetest-ffi --example bench`).
profile=release
cargo build -p typetest-ffi --lib --release

cargo run -q -p typetest-ffi --bin uniffi-bindgen -- generate \
    --library "$target/$profile/libtypetest_ffi.dylib" \
    --language swift \
    --out-dir macos/Generated

# Xcode links the static library by name; keep a stable path for both profiles.
mkdir -p target/ffi
cp "$target/$profile/libtypetest_ffi.a" target/ffi/libtypetest_ffi.a
