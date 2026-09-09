#!/usr/bin/env bash
set -euo pipefail

# Compatibility entrypoint for focused fixture checks. The root build owns the
# pinned post-bind binary; test execution must never fetch or compile it.
relay_binary="${FAVA_E2E_ORDINARY_RELAY_BIN:-}"
if [[ -z "$relay_binary" || ! -x "$relay_binary" ]]; then
  echo "FAVA_E2E_ORDINARY_RELAY_BIN must name a declared executable fixture input" >&2
  exit 2
fi
printf '%s\n' "$relay_binary"
