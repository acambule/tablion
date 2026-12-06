#!/bin/sh
# Builds and starts the prototype. The build output goes to the home folder because the
# project lies on a slow FUSE file system.
cd "$(dirname "$0")" || exit 1
export CARGO_TARGET_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/tablion-phase0/target"
exec cargo run --release
