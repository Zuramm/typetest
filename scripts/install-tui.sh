#!/bin/sh
# Installs the fullscreen client (`typetest-tui`) into Cargo's bin directory (~/.cargo/bin by
# default; set CARGO_INSTALL_ROOT to change it). Works from any directory; extra arguments
# are passed on to `cargo install`, e.g. install-tui.sh --debug
set -eu

repo="$(cd "$(dirname "$0")/.." && pwd)"
cargo install --locked --path "$repo/tui" "$@"
