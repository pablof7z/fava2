#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
: "${FAVA_E2E_NIP01_WIRE_BIN:?set FAVA_E2E_NIP01_WIRE_BIN to the built shared verifier}"
export FAVA_E2E_PROFILE="${FAVA_E2E_PROFILE:-auth-matrix}"
exec python3 "$here/../../crates/e2e-support/live/run-supervised.py" -- \
  cargo run --quiet --manifest-path "$here/Cargo.toml"
