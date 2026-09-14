#!/bin/sh
set -eu

workspace=${BUILD_WORKSPACE_DIRECTORY:-$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)}

for package in \
  crates/fava \
  crates/fava-accounts \
  crates/fava-event-store-memory \
  crates/fava-event-store-redb \
  crates/fava-events \
  crates/fava-follows \
  crates/fava-live \
  crates/fava-publications \
  crates/fava-publications-redb \
  crates/fava-relay \
  crates/fava-relay-pools \
  crates/fava-router-app \
  crates/fava-router-fallback \
  crates/fava-router-hints \
  crates/fava-router-outbox \
  crates/fava-routing \
  crates/fava-signer-local \
  crates/fava-simple-groups \
  crates/fava-subscriptions \
  crates/fava-transport-websocket \
  examples/crates/event-samples \
  examples/e2e/events-lifecycle \
  examples/e2e/live-identities \
  examples/e2e/publication-progress \
  examples/e2e/publish-as-account \
  examples/e2e/reactive-feed \
  examples/e2e/relay-auth \
  examples/e2e/relay-query-routing-explorer \
  examples/e2e/replaceable-update \
  examples/e2e/simple-groups
do
  test -f "$workspace/$package/Cargo.toml"
  test -f "$workspace/$package/BUILD.bazel"
  test -f "$workspace/$package/src/lib.rs" || test -f "$workspace/$package/src/main.rs" || test -f "$workspace/$package/main.rs"
  grep -q 'srcs = ' "$workspace/$package/BUILD.bazel"
  grep -q 'compile_data = \["Cargo.toml"\]' "$workspace/$package/BUILD.bazel"
done

test -f "$workspace/examples/crates/e2e-support/Cargo.toml"
test -f "$workspace/examples/crates/e2e-support/BUILD.bazel"
test -f "$workspace/examples/crates/e2e-support/src/bin/nip01_wire.rs"
test -f "$workspace/examples/crates/event-samples/src/bin/sign_events.rs"
test -f "$workspace/examples/crates/event-samples/src/bin/fetch_events.rs"
test -f "$workspace/crates/fava-e2e-relay-fixture/Cargo.toml"
test -f "$workspace/crates/fava-e2e-relay-fixture/src/lib.rs"
test -f "$workspace/nostr-rs-relay-post-bind.patch"
test -f "$workspace/verse-groups-relay-fixture.patch"
test -f "$workspace/verse-groups-relay.BUILD.bazel"
test -f "$workspace/verse-groups-relay.Cargo.Bazel.lock"
grep -q 'name = "verse-groups-relay"' "$workspace/BUILD.bazel"
grep -q 'verse_groups_relay_191' "$workspace/MODULE.bazel"
grep -q '"//examples/e2e/publication-progress:test"' "$workspace/BUILD.bazel"

if grep -R -n -E 'path = "/|/Users/' \
  "$workspace/Cargo.toml" \
  "$workspace"/crates/*/Cargo.toml \
  "$workspace"/examples/crates/e2e-support/Cargo.toml \
  "$workspace"/examples/crates/event-samples/Cargo.toml \
  "$workspace"/examples/e2e/events-lifecycle/Cargo.toml \
  "$workspace"/examples/e2e/live-identities/Cargo.toml \
  "$workspace"/examples/e2e/publication-progress/Cargo.toml \
  "$workspace"/examples/e2e/publish-as-account/Cargo.toml \
  "$workspace"/examples/e2e/reactive-feed/Cargo.toml \
  "$workspace"/examples/e2e/relay-auth/Cargo.toml \
  "$workspace"/examples/e2e/relay-query-routing-explorer/Cargo.toml \
  "$workspace"/examples/e2e/replaceable-update/Cargo.toml \
  "$workspace"/examples/e2e/simple-groups/Cargo.toml
then
  echo "absolute Cargo dependency found" >&2
  exit 1
fi

test ! -e "$workspace/src/main.rs"
echo "Cargo/Bazel source parity: 20 production crates + event samples + 9 e2e apps + fixture inputs"
