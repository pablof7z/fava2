#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
export FAVA_E2E_PROFILE=ordinary
exec python3 "$here/../../crates/e2e-support/live/run-supervised.py" -- \
  cargo run --quiet --manifest-path "$here/Cargo.toml" -- "$@"
