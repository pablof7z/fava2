#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
log="$(mktemp "${TMPDIR:-/tmp}/fava2-fixture-lifetime.XXXXXX")"
pids="$(mktemp "${TMPDIR:-/tmp}/fava2-fixture-lifetime-pids.XXXXXX")"
cleanup() {
  rm -f "$log"
  rm -f "$pids"
}
trap cleanup EXIT INT TERM

set +e
timeout --kill-after=3s 45s "$here/run-supervised.py" \
  --relay-bin "${1:?ordinary relay executable required}" \
  --fault-required-fixture indexer \
  -- "$(command -v python3)" "$here/resistant-process-tree.py" parent 0 "$pids" >"$log" 2>&1
status=$?
set -e
if ((status == 0 || status == 124 || status == 137)); then
  cat "$log" >&2
  echo "fixture lifetime check did not fail promptly" >&2
  exit 1
fi
if ! grep -Fq "required fixture exited while the app was running: indexer relay" "$log"; then
  cat "$log" >&2
  echo "fixture lifetime check did not report the failed fixture" >&2
  exit 1
fi
grep -F "required fixture exited while the app was running: indexer relay" "$log"
printf 'fixture lifetime supervision: passed\n'
