#!/bin/sh
# Installs the terminal client (`typetest-cli`) into Cargo's bin directory (~/.cargo/bin by
# default; set CARGO_INSTALL_ROOT to change it). Works from any directory; extra arguments
# are passed on to `cargo install`, e.g. install-cli.sh --debug
set -eu

repo="$(cd "$(dirname "$0")/.." && pwd)"
cargo install --locked --path "$repo/cli" "$@"
