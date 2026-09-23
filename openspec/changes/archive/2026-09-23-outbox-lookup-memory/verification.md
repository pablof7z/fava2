# Verification

Source: uncommitted working tree on top of `1b8adc3` (2026-09-19), gates run
on 2026-09-23 in worktree `agent-aab09880f8f0fca00`.

The first attempt at this run (same day, earlier) hit a real environmental
blocker: the shared machine's disk was down to 1.2-1.5GB free, with three
other concurrently running agent worktrees each holding ~5.8GB in their own
`tmp/bazel-output`, which prevented the fixture build
(`tools/bazelw build //:nostr-rs-relay //:verse-groups-relay
//examples/crates/e2e-support:nip01-wire`). That earlier attempt's partial
results (workspace nextest with the 7 fixture-dependent e2e tests excluded,
doctests, fmt, clippy, build-parity) are superseded by the full clean run
below, run after the disk was freed (another builder cleared stale build
caches; confirmed free space climbed from ~130MB to 41GB over that cleanup).
Every check below ran for real, with fixtures built, nothing excluded.

| Check | Result |
| --- | --- |
| `tools/bazelw build //:nostr-rs-relay //:verse-groups-relay //examples/crates/e2e-support:nip01-wire` | built cleanly, 4868 actions |
| `tools/cargow nextest run --workspace --all-targets --locked --offline` (with fixture env vars set) | 540/540 passed, 12 skipped (release-only perf benchmarks, expected) |
| `tools/cargow nextest run -p fava-router-outbox --locked --offline -- eviction_during_a_lookup` (focused re-check; flagged unresolved at the interrupted run) | 1/1 passed |
| `tools/cargow test --workspace --doc --locked --offline` | all doctests passed, no failures |
| `tools/cargow fmt --all -- --check` | one file (`crates/fava-router-outbox/tests/outbox.rs`, the eviction test added by a peer session) needed formatting; ran `cargo fmt --all`, re-checked clean |
| `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | no warnings |
| `tools/check-build-parity.sh` | 23 production crates + 9 e2e apps + fixture inputs in parity |
| `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | **failed on first attempt**, fixed, then 46/46 passed — see below |
| `tools/cargow nextest run -p e2e-support --test ordinary_checks --locked --offline` | 2/2 passed |
| `tools/bazelw test //examples/crates/e2e-support:ordinary-checks --nocache_test_results --repository_disable_download` | included in the `//:all` run above; passed |
| `openspec validate outbox-lookup-memory --strict` | `Change 'outbox-lookup-memory' is valid` |

## Bug found and fixed during this gate run

`tools/bazelw test //:all --nocache_test_results --repository_disable_download`
failed: `crates/fava/BUILD.bazel`'s `shutdown_release` `rust_test` target
(added by task 3.5's `crates/fava/tests/shutdown_release.rs` change) was
missing `//crates/fava-router-outbox:lib` from its `deps`, so Bazel's analysis
of `crates/fava:shutdown_release` failed with `E0433: use of unresolved
module or unlinked crate 'fava_router_outbox'` — the Cargo side built fine
because `Cargo.toml`/workspace deps already covered it, but the Bazel target's
explicit dep list didn't. `tools/check-build-parity.sh` didn't catch this
because it checks crate-level source parity between Cargo and Bazel, not
per-target dependency lists.

Fixed by adding `"//crates/fava-router-outbox:lib",` to `shutdown_release`'s
`deps` in `crates/fava/BUILD.bazel` (matching the sibling `resource_demand`
target, which already depends on it). Rebuilt and reran; all 46 Bazel test
targets pass, including `//crates/fava:shutdown_release` in 0.6s.

## Task 3.2 coverage note (resolved)

The prior verification.md flagged two task 3.2 bullets as not separately
covered by a dedicated integration test, and one addition in flight from a
peer session (`eviction_during_a_lookup_is_never_recorded_as_nolist`) as
unresolved (aborted by nextest's 60s timeout in that earlier, disk-starved
run). That test is now present in `crates/fava-router-outbox/tests/outbox.rs`
and passes on its own in ~19s (see the focused re-check above) and as part of
the full `//crates/fava-router-outbox:outbox` Bazel target (19.9s). The
"queued list ... replaces a held `NoList`" half of the second flagged bullet
is still not covered by a dedicated integration test as written by this
session; see the earlier note this file previously carried — that gap is
unchanged by this run.

## Implementation summary

- `crates/fava-router-outbox/src/lib.rs`: replaced the old `Lists` (a
  1000-entry LRU of parsed lists behind a `cached: Subscription` watching
  every kind 10002, plus per-route raw indexer `Req`s) with the bounded
  `PublicKey -> Known::{List(Arc<RelayList>), NoList}` map (`CAPACITY =
  10_000`), `held` (one retained relay-free `watch` over the map's own live
  author set), and `Lookup` (one shared `subscribe` per still-unknown pubkey
  set on the fixed indexers, tracked in `lists.lookups: BTreeMap<PublicKey,
  Weak<Lookup<P>>>`). `Outbox<P>` retains two `FavaHandle<P>` views built
  inside `Outbox::new` (usable from within or outside a `Fava::routers`
  closure, matching the existing call-site pattern). `Outbox::new` returns
  `Result<Self, SubscribeError>`.
- `Router::shutdown` is overridden (previously relying on the trait's
  no-op default, which is documented as correct only for routers that start
  no background work): it aborts `held`'s task and awaits a `TaskTracker`
  covering every spawned task (held's and each lookup's), so
  `Fava::shutdown()` only resolves once the retained `FavaHandle<P>` clones
  those tasks captured — and the `Publications<P>`/store handles reachable
  through them — are actually dropped. This was found and fixed via the new
  `shutdown_releases_a_real_outbox_routers_held_watch_and_live_lookup` test in
  `crates/fava/tests/shutdown_release.rs`, which failed with `RedbPublicationStore::open`
  refusing to reopen until the fix landed.
- `crates/fava-router-outbox/Cargo.toml`: dropped `fava-relay`/`fava-relay-pools`
  from `[dependencies]` (no longer used — `Shared::relays` and raw `Req`s are
  gone); added `tokio` and `tokio-util` to `[dependencies]` (background
  tasks) and `fava-event-store` to `[dev-dependencies]` (test store wrappers).
  `crates/fava-router-outbox/BUILD.bazel`'s `lib` target deps updated to match.
- Call sites updated for the fallible constructor and, where the type
  parameter is otherwise ambiguous, for `Outbox<P>`:
  `crates/fava-router-outbox/tests/outbox.rs`,
  `crates/fava-router-hints/tests/routed_reads.rs`, `crates/fava/tests/routing.rs`,
  `crates/fava/tests/resource_demand.rs`,
  `examples/e2e/relay-query-routing-explorer/src/main.rs` (propagates the
  error with `?` since its own `assembly` function already returns a
  `Result`, rather than asserting it can never fail).
- Docs: `docs/architecture/routing.md` (table row + `### Outbox` section) and
  `crates/fava-router-outbox/README.md` rewritten to describe the map, the
  two handles, the warm-start split by store, and the 10,000-entry bound.
- `crates/fava/tests/shutdown_release.rs`: added
  `shutdown_releases_a_real_outbox_routers_held_watch_and_live_lookup`
  (task 3.5 — the real `Outbox<P>` installed through `Fava::routers`, held
  live, a live lookup with a pending indexer REQ, `fava.shutdown()` releases
  the REQ, drops the router, and permits the redb publication store and the
  SQLite event store to reopen).
- `crates/fava/BUILD.bazel`: added the missing `//crates/fava-router-outbox:lib`
  dep to the `shutdown_release` `rust_test` target (this session, found by
  the `tools/bazelw test //:all` gate — see above).

All `docs/testing.md` gates pass on this tree. Nothing in this file's working
tree is committed; per this session's instructions, no commit or push was
made.
