#!/bin/sh
set -eu

workspace=${BUILD_WORKSPACE_DIRECTORY:-$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)}

for package in \
  crates/fava \
  crates/fava-accounts \
  crates/fava-event-model \
  crates/fava-event-store \
  crates/fava-event-store-sqlite \
  examples/crates/event-samples \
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
  crates/fava-scope \
  crates/fava-signer-local \
  crates/fava-simple-groups \
  crates/fava-subscriptions \
  crates/fava-transport-websocket \
  examples/crates/e2e-repl \
  examples/e2e/account \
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
  grep -q 'compile_data = ' "$workspace/$package/BUILD.bazel"
  grep -q '"Cargo.toml"' "$workspace/$package/BUILD.bazel"
done

test -f "$workspace/examples/crates/e2e-support/Cargo.toml"
test -f "$workspace/examples/crates/e2e-support/BUILD.bazel"
test -f "$workspace/examples/crates/e2e-support/src/bin/nip01_wire.rs"
test -f "$workspace/fixtures/nostr-rs-relay/Cargo.toml"
test -f "$workspace/fixtures/nostr-rs-relay/Cargo.lock"
test -f "$workspace/fixtures/nostr-rs-relay/BUILD.bazel"
test -f "$workspace/fixtures/nostr-rs-relay/src/lib.rs"
test -f "$workspace/nostr-rs-relay-post-bind.patch"
test -f "$workspace/verse-groups-relay-fixture.patch"
test -f "$workspace/verse-groups-relay.BUILD.bazel"
test -f "$workspace/verse-groups-relay.Cargo.Bazel.lock"
grep -q 'name = "verse-groups-relay"' "$workspace/BUILD.bazel"
grep -q 'verse_groups_relay_191' "$workspace/MODULE.bazel"
grep -q '"//examples/e2e/publication-progress:test"' "$workspace/BUILD.bazel"

if grep -R -n -E 'path = "/|/Users/' \
  "$workspace/Cargo.toml" \
  "$workspace/fixtures/nostr-rs-relay/Cargo.toml" \
  "$workspace"/crates/*/Cargo.toml \
  "$workspace"/examples/crates/e2e-repl/Cargo.toml \
  "$workspace"/examples/crates/e2e-support/Cargo.toml \
  "$workspace"/examples/e2e/account/Cargo.toml \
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
echo "Cargo/Bazel source parity: 23 production crates + 9 e2e apps + fixture inputs"
