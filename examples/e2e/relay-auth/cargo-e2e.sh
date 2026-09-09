#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
: "${FAVA_E2E_NIP01_WIRE_BIN:?set FAVA_E2E_NIP01_WIRE_BIN to the prepared shared verifier}"
[[ -x "$FAVA_E2E_NIP01_WIRE_BIN" ]] || {
  echo "FAVA_E2E_NIP01_WIRE_BIN is not executable: $FAVA_E2E_NIP01_WIRE_BIN" >&2
  exit 1
}
exec cargo test --locked --manifest-path "$here/Cargo.toml" --test e2e -- --nocapture
