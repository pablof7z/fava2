#!/bin/sh
set -eu

spike_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
workspace=$(CDPATH= cd -- "$spike_dir/../.." && pwd)
cargo_home="$workspace/tmp/owner-transition-parent-cargo-home"
target_dir="$spike_dir/target"
source=${1:-production}

case "$source" in
    candidate|production) ;;
    *)
        echo "usage: $0 [candidate|production]" >&2
        exit 2
        ;;
esac

mkdir -p "$target_dir/tmp"
export CARGO_HOME="$cargo_home"
export CARGO_TARGET_DIR="$target_dir"
export TMPDIR="$target_dir/tmp"

exec cargo test --locked --offline \
    --manifest-path "$spike_dir/$source/Cargo.toml" \
    -- --test-threads=1
