#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
: "${FAVA_E2E_ORDINARY_RELAY_BIN:?FAVA_E2E_ORDINARY_RELAY_BIN must name //:nostr-rs-relay}"
export FAVA_E2E_PROFILE=publication-progress
exec python3 "$here/../../crates/e2e-support/live/run-supervised.py" -- \
  cargo run --quiet --manifest-path "$here/Cargo.toml" -- "$@"
