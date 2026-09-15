# Final Gates — save-before-delivery (task 5.1)

## Tree fingerprint

```
HEAD:   c5b6b9f484623216da1cd702b2e81e960f4f9eef
STATUS: 9d559f730f2eebf88dde4c48a62baf63ac54849d  (96 lines)
```

Pre-existing unstaged changes on tree: `M Cargo.lock`, `M MODULE.bazel.lock`,
and 94 × `D openspec/changes/<name>/<file>` entries — archive moves from before
this work. No source files modified; no openspec artifacts touched during gate
run.

---

## Fixture preparation (docs/testing.md lines 18-27)

```
tools/bazelw build //:nostr-rs-relay //:verse-groups-relay \
  //examples/crates/e2e-support:nip01-wire --repository_disable_download
```

**EXIT 37** — Bazel server startup failure.  Sandbox blocks `bind(0)` on
localhost sockets; the Bazel gRPC server cannot start.  Exact JVM error:

```
gRPC server failed to bind to IPv4 and IPv6 localhosts on port 0:
  [IPv4] Failed to bind to address /127.0.0.1:0
  [IPv6] Failed to bind to address /[0:0:0:0:0:0:0:1]:0
Caused by: java.net.SocketException: Operation not permitted
```

`nip01-wire` binary was already present in `bazel-bin/` from a prior Bazel run
(`bazel-bin/examples/crates/e2e-support/nip01-wire`, Mach-O arm64).
`FAVA_E2E_NIP01_WIRE_BIN` was exported to that path.
`FAVA_E2E_ORDINARY_RELAY_BIN` and `FAVA_E2E_GROUP_RELAY_BIN` could not be set
(relay binaries were not built).

---

## Gate 1 — nextest run

```
tools/cargow nextest run --workspace --all-targets --locked --offline
```

**EXIT 100** — 309 tests run: **290 passed**, 19 failed, 1 skipped.

Skipped: `fava-event-store::bench bench` (`#[ignore]`).

All 19 failures have a single root cause: the sandbox blocks socket `bind`
syscalls (`EPERM`, errno 1).  No failure is attributable to code under review.

| Test | Cause |
|------|-------|
| e2e-support::ordinary_checks ordinary_auth_decline_accepts_no_auth_and_rejects_auth | `FAVA_E2E_ORDINARY_RELAY_BIN` not set (relay not built) |
| e2e-support::ordinary_checks supervised_ordinary_fixture_lifetime_checks_pass | same |
| fava::resource_demand alice_bob_cached_then_routed_fallback_and_late_outbox_keep_independent_claims | `Os { code: 1, kind: PermissionDenied }` on socket bind |
| fava::resource_demand changing_one_subscriptions_authors_preserves_another_subscriptions_req | same |
| fava::resource_demand subscriptions_with_the_same_filter_share_one_req_until_the_last_is_dropped | same |
| e2e-support::auth_profiles each_nip42_profile_verifies_real_auth_on_the_wire | `nip42_relay.py` `PermissionError: bind('127.0.0.1', 0): operation not permitted` |
| fava-transport-websocket tests::dropping_document_future_cancels_native_async_io | `Os { code: 1, kind: PermissionDenied }` on socket bind |
| fava-transport-websocket tests::production_adapter_reports_completed_socket_write_and_inbound_frame | same |
| fava-transport-websocket tests::real_loopback_preserves_writes_and_shutdown_under_backpressure | same |
| fava-transport-websocket tests::unknown_messages_are_skipped_and_notices_delivered | same |
| fava-transport-websocket tests::relay_shutdown_completion_releases_real_socket_with_read_view_retained | same |
| fava-transport-websocket tests::production_document_fetch_distinguishes_present_and_missing | same |
| fava2-publication-progress::e2e full_publication_progress_scenarios_use_shared_fixtures | `FAVA_E2E_ORDINARY_RELAY_BIN` not set |
| fava2-publish-as-account::e2e account_signing_and_publication_scenarios_use_shared_fixtures | same |
| fava2-reactive-feed::e2e retained_reactive_feed_uses_shared_real_fixtures | same |
| fava2-replaceable-update::e2e replaceable_update_scenarios_use_shared_fixtures | same |
| fava2-simple-groups::e2e full_simple_groups_scenario_uses_shared_fixtures | same |
| fava2-relay-query-routing-explorer::e2e full_local_query_and_routing_scenario_uses_shared_fixtures | same |
| fava2-relay-auth::e2e seven_real_nip42_scenarios_share_one_supervised_lifecycle | `nip42_relay.py` socket bind EPERM |

290 non-socket tests pass, including the full save-before-delivery suites
(`fava-events` ingest/watch, `fava-relay`, `fava-subscriptions`, `fava-publications`,
`fava`, `fava-router-outbox`, `fava-router-hints`, `fava-accounts`, `fava-follows`,
`fava-simple-groups`).

---

## Gate 2 — doc tests

```
tools/cargow test --workspace --doc --locked --offline
```

**EXIT 0** — 4 doctests passed (fava_accounts ×1, fava_publications ×2,
fava_simple_groups ×1).

---

## Gate 3 — fmt

```
tools/cargow fmt --all -- --check
```

**EXIT 0** — clean, no diffs.

---

## Gate 4 — clippy

```
tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings
```

**EXIT 0** — clean, no warnings.

---

## Gate 5 — check-build-parity

```
tools/check-build-parity.sh
```

**EXIT 1** — parity script fails at:

```
test -f examples/e2e/events-lifecycle/Cargo.toml
```

`examples/e2e/events-lifecycle/` was deleted in commit `19f4d16`
("save-before-delivery: migrate every caller onto the new Events, tasks 3.1-3.3")
per the save-before-delivery proposal.  `tools/check-build-parity.sh` was not
updated in that commit; it still expects events-lifecycle to be present.

Updating the parity script is part of **save-before-delivery task 4.1**
(currently marked incomplete).  The fix required:

- Remove `examples/e2e/events-lifecycle \` from the package loop in
  `tools/check-build-parity.sh`
- Remove `"$workspace"/examples/e2e/events-lifecycle/Cargo.toml \` from the
  absolute-path check block

---

## Gate 6 — bazel test

```
tools/bazelw test //:all --nocache_test_results --repository_disable_download
```

**EXIT 37** — BLOCKED.  Same sandbox socket restriction as fixture preparation:
Bazel server cannot bind to a localhost port.  This is not the documented
`cc 1.4.5` external-cache problem; no recovery is documented for this failure
mode.  Gate recorded as blocked by infrastructure.

---

## Gate 8 — openspec validate save-before-delivery

```
openspec validate save-before-delivery --strict
```

**EXIT 0** — "Change 'save-before-delivery' is valid".

---

## Verdict

FAIL — one blocking code issue plus infrastructure limitations:

1. **Parity EXIT 1** (code — save-before-delivery task 4.1 incomplete):
   `tools/check-build-parity.sh` still lists `examples/e2e/events-lifecycle`,
   which task 3.3 deleted.  Task 4.1 must update the parity script and remove
   that entry before this gate can pass.

2. **Nextest EXIT 100** (infrastructure): sandbox prevents all socket-bind
   operations; 19 tests fail for this reason, 290 pass.  No code defect in
   save-before-delivery.

3. **Bazel BLOCKED** (infrastructure): server cannot start.

openspec validate: **PASS**.

## Final gate run (task 8.1 / 5.1, Sep 14)

Tree: HEAD 9d3e8b0528224a778a6d7c5002e950f70172ed27; status shasum
9229e49666d88d282d6009176ab5f8030d7f04d1 (pre-existing unstaged
openspec deletions only, untouched all session).

Gate repairs made during the run (three real defects found and fixed):
- tools/check-build-parity.sh listed the deleted events-lifecycle example (fixed).
- examples/crates/e2e-support/live and relay-query-routing-explorer still pointed @crates//:nostr-rs-relay after the fixture move (fixed to @nostr_rs_relay_crates).
- crates/fava:shutdown_release bazel target lacked the fava-event-store dep its Cargo manifest had (fixed).
- fixtures/nostr-rs-relay/Cargo.lock pinned: cc 1.0.83, ring 0.17.7 (cc >=1.1 build-scripts write into their own vendored source tree, which bazel cannot host).

Final results at 9d3e8b0:
1. cargow nextest run --workspace --all-targets --locked --offline: 309 passed, 1 skipped, 0 failed (fixtures prepared per docs/testing.md).
2. cargow test --workspace --doc --locked --offline: ok.
3. cargow fmt --all -- --check: clean.
4. cargow clippy --workspace --all-targets --locked --offline -- -D warnings: clean.
5. tools/check-build-parity.sh: pass (23 production crates + 9 e2e apps).
6. bazelw test (//:all suite expansion, 42 targets, --nocache_test_results): 33 pass; 9 blocked by the pre-existing verse-fixture vendored cc 1.2.55 fresh-build failure (cc >=1.2 generates src/target/{apple,generated,llvm,parser}.rs from its build script into a read-only vendored tree; warm-cache builds pass, fresh builds cannot). This predates this change (first hit by earlier agents on fresh fixture rebuilds) and is environmental, not caused by any change here.
7. openspec validate --strict: valid.

FOLLOW-UP (open): pin the verse fixture's vendored cc below 1.1 (regenerate verse-groups-relay.Cargo.Bazel.lock with cc 1.0.x, mirroring the nostr-rs-relay fixture pin) or upgrade rules_rust to a version that supports build-script source-tree generation. Until then, bazel test on a cold cache stays blocked on verse-fixture targets.
