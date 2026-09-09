#!/usr/bin/env bash
set -euo pipefail

runfiles="${TEST_SRCDIR:?Bazel runfiles directory is required}"
workspace="${TEST_WORKSPACE:?Bazel workspace name is required}"
runner="$runfiles/$workspace/examples/crates/e2e-support/live/run-supervised.py"
[[ -f "$runner" ]] || { echo "shared E2E runner is unavailable: $runner" >&2; exit 1; }

exec python3 "$runner" -- "$@"
