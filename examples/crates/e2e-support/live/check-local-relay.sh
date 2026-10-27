#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"

if [[ "${1:-}" == "--probe" ]]; then
  url="${2:?local relay URL required}"
  private_key="$(nak key generate 2>/dev/null | head -n 1)"
  event="$(nak --sec "$private_key" event -c "fava2 isolated relay check $(date +%s%N)")"
  unset private_key
  event_id="$(printf '%s\n' "$event" | jq -er .id)"
  printf '%s\n' "$event" | nak event "$url" >/dev/null
  unset event
  received="$(nak req -i "$event_id" -l 1 "$url" | jq -er --arg id "$event_id" 'select(.id == $id) | .id' | head -n 1)"
  [[ "$received" == "$event_id" ]]
  printf '%s\n' "$event_id"
  exit
fi

log="$(mktemp "${TMPDIR:-/tmp}/fava2-relay-check.XXXXXX")"
launcher_pid=''
output_pid=''
cleanup() {
  if [[ -n "$launcher_pid" ]]; then
    kill "$launcher_pid" 2>/dev/null || true
    wait "$launcher_pid" 2>/dev/null || true
  fi
  if [[ -n "$output_pid" ]]; then
    kill "$output_pid" 2>/dev/null || true
    wait "$output_pid" 2>/dev/null || true
  fi
  rm -f "$log"
}
trap cleanup EXIT INT TERM

for command in cargo jq nak python3 timeout; do
  command -v "$command" >/dev/null || {
    echo "$command is required by this infrastructure check" >&2
    exit 127
  }
done

relay_binary="${FAVA_E2E_ORDINARY_RELAY_BIN:-}"
if [[ -z "$relay_binary" || ! -x "$relay_binary" ]]; then
  echo "FAVA_E2E_ORDINARY_RELAY_BIN must name a declared executable fixture input" >&2
  exit 2
fi
coproc OWNED_RELAY {
  exec env FAVA_E2E_RELAY_BIN="$relay_binary" FAVA_E2E_RELAY_PORT=0 \
    "$here/run-local-relay.sh" 2>&1
}
launcher_pid=$OWNED_RELAY_PID
exec {relay_output}<&"${OWNED_RELAY[0]}"
bound=false
while IFS= read -r line <&"$relay_output"; do
  printf '%s\n' "$line" >>"$log"
  if [[ "$line" == RELAY_BOUND=ws://127.0.0.1:* ]]; then
    url="${line#RELAY_BOUND=}"
    bound=true
    break
  fi
done
if [[ "$bound" != true ]]; then
  cat "$log" >&2
  echo "owned relay failed its total 10-second bind deadline" >&2
  exit 1
fi
cat <&"$relay_output" >>"$log" &
output_pid=$!

# This bounded protocol probe is infrastructure validation, not fava2 E2E proof.
# The eventual app performs its round trip only through public Fava2 APIs.
if event_id="$(timeout --kill-after=2s 20s "$0" --probe "$url")"; then
  :
else
  status=$?
  cat "$log" >&2
  echo "local relay publish/read probe failed or exceeded 20 seconds" >&2
  exit "$status"
fi
printf 'relay=%s signed_event=%s round_trip=accepted-and-read\n' "$url" "$event_id"
