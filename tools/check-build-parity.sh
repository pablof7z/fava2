#!/bin/sh
set -eu

workspace=${BUILD_WORKSPACE_DIRECTORY:-$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)}

for package in \
  crates/fava \
  crates/fava-event-store-memory \
  crates/fava-events \
  crates/fava-relays \
  crates/fava-subscriptions \
  crates/fava-transport-websocket \
  examples/e2e/events-lifecycle
do
  test -f "$workspace/$package/Cargo.toml"
  test -f "$workspace/$package/BUILD.bazel"
  test -f "$workspace/$package/src/lib.rs" || test -f "$workspace/$package/src/main.rs"
  grep -q 'srcs = .*src/' "$workspace/$package/BUILD.bazel"
  grep -q 'compile_data = \["Cargo.toml"\]' "$workspace/$package/BUILD.bazel"
done

if grep -R -n -E 'path = "/|/Users/' \
  "$workspace/Cargo.toml" \
  "$workspace"/crates/*/Cargo.toml \
  "$workspace/examples/e2e/events-lifecycle/Cargo.toml"
then
  echo "absolute Cargo dependency found" >&2
  exit 1
fi

test ! -e "$workspace/src/main.rs"
echo "Cargo/Bazel source parity: 6 production crates + events-lifecycle"
