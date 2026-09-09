# replaceable update

this runnable app executes two real scenarios against one disposable loopback relay.

first, it subscribes with `follow_list(Query::fixed(author))`, selects its base through the accepted `EventRecord` association, calls `follow` once, and publishes the returned complete builder. the builder has no explicit timestamp, so ordinary publication materialization chooses a fresh timestamp. the scenario verifies that the update wins while preserving content, an unreadable `p` row, duplicate unknown tags, tag order, and an existing readable `p` row with its hint.

second, a fresh author is used. the app selects another accepted base, calls `unfollow` once, and fixes that controlled update at `base + 1`. a separately published replacement at `base + 2` wins before the already-built update is published. the app verifies that the losing publication retains one exact event id and the base-derived content and tags; it does not absorb the competitor's content or tags. output reports both timestamps, both event ids, and the actual winner.

all authors and followed keys are generated per run. every publication uses public `Fava::to(...).publish(...)`; winner selection uses public `Fava::subscribe(...)`, and the losing accepted event is verified through public `Fava::events().current().record(...)`. relay work uses the production WebSocket transport through a fallback route. waits are bounded and driven by retained change observations.

run it through the one shared supervised launcher with the root-declared fixture executable:

```console
FAVA_E2E_ORDINARY_RELAY_BIN=/path/to/nostr-rs-relay \
  examples/e2e/replaceable-update/run.sh
```

its Cargo integration test uses the same launcher and `CARGO_BIN_EXE_fava2-replaceable-update`. Bazel target `//examples/e2e/replaceable-update:e2e` declares `//:nostr-rs-relay`, resolves its external executable from runfiles, and passes that path as `FAVA_E2E_ORDINARY_RELAY_BIN`; it resolves the launcher and app through runfiles too. both request the shared `ordinary` profile, and neither wrapper implements fixture behavior. the uncached successful Bazel run is retained in [`RUN-BAZEL-E2E.log`](RUN-BAZEL-E2E.log).

the shared profile injects `FAVA_E2E_RELAY_URL`, keeps that endpoint available for the app lifetime, and supports NIP-01 subscriptions, EOSE, kind-3 replacement, EVENT publication, and OK acceptance. injected indexer, fallback, failure, and authentication inputs are unused.
