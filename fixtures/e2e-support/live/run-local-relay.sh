#!/usr/bin/env bash
set -euo pipefail

port="${FAVA_E2E_RELAY_PORT:-0}"
case "$port" in
  ''|*[!0-9]*) echo "FAVA_E2E_RELAY_PORT must be a decimal port" >&2; exit 2 ;;
esac
if ((port > 65535)); then
  echo "FAVA_E2E_RELAY_PORT must be between 0 and 65535" >&2
  exit 2
fi

here="$(cd "$(dirname "$0")" && pwd)"
relay_binary="${FAVA_E2E_RELAY_BIN:-}"
if [[ -z "$relay_binary" ]]; then
  echo "FAVA_E2E_RELAY_BIN must name a declared fixture executable" >&2
  exit 2
fi
if [[ ! -x "$relay_binary" ]]; then
  echo "FAVA_E2E_RELAY_BIN is not executable: $relay_binary" >&2
  exit 127
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/fava2-relay.XXXXXX")"
mkdir "$work/db"
relay_pid=''
cleanup() {
  if [[ -n "$relay_pid" ]]; then
    kill "$relay_pid" 2>/dev/null || true
    wait "$relay_pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT INT TERM

echo "RELAY_DATA=$work (deleted at shutdown)"
mkfifo "$work/ready"
exec {ready_fd}<>"$work/ready"
FAVA_E2E_READY_FIFO="$work/ready" \
  "$relay_binary" --listen "127.0.0.1:${port}" --dir "$work/db" "$@" &
relay_pid=$!

if ! IFS= read -r -t 10 readiness <&"$ready_fd"; then
  echo "owned relay did not bind within the total 10-second startup deadline" >&2
  exit 1
fi
case "$readiness" in
  BOUND:127.0.0.1:*)
    bound="${readiness#BOUND:}"
    bound_port="${bound##*:}"
    if [[ "$bound_port" == 0 || "$bound_port" == *[!0-9]* ]]; then
      echo "owned relay reported an invalid bound endpoint: $bound" >&2
      exit 1
    fi
    echo "RELAY_BOUND=ws://$bound"
    ;;
  ERROR:*)
    echo "owned relay failed to bind: ${readiness#ERROR:}" >&2
    exit 98
    ;;
  *)
    echo "invalid owned-relay readiness signal: $readiness" >&2
    exit 1
    ;;
esac

set +e
wait "$relay_pid"
status=$?
set -e
exit "$status"
