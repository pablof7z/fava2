#!/bin/sh
set -eu

spike_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
workspace=$(CDPATH= cd -- "$spike_dir/../.." && pwd)
target_dir="$workspace/spikes/app-construction/target"

mkdir -p "$target_dir/tmp"
export CARGO_TARGET_DIR="$target_dir"
export TMPDIR="$target_dir/tmp"

exec cargo test --offline --manifest-path "$spike_dir/Cargo.toml" -- --test-threads=1
