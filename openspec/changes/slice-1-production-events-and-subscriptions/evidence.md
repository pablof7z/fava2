# Slice 1 implementation evidence

Recorded on 2026-09-05 in `/Users/pablofernandez/Work/fava2`.

## Source and preservation baseline

- Source HEAD before and after implementation: `a9600db5a3a2f4a76f38f09cde3e91aa497334b8a`.
- The canonical `fava2/architecture` pad was reread; the accepted
  OpenSpec design records the targeted pad-to-mirror comparison. No architecture
  document was changed by this implementation.
- Before implementation the worktree already contained user-owned modifications
  to `.gitignore`, `SPEC.md`, `docs/architecture/*`, and the existing
  `examples/e2e/*` scenarios, plus untracked `.agents/`, `.claude/`,
  `examples/e2e/replaceable-update/`, `experiments/`, and `notes/` work. None is
  claimed as implementation evidence. The existing `.DS_Store` ignore edit was
  preserved; this change added only `/target/` to that same file.
- The user identified
  `experiments/semantic-demand-vs-wire-state/BUILD.bazel` as an accidental
  earlier-session addition outside the prior and approved Bazel graph. That
  Bazel package exposure was removed as requested; the experiment's source,
  Cargo project, tests, and other files were preserved.
- Change-owned root edits are `Cargo.toml`, `Cargo.lock`, `.bazelignore`,
  `BUILD.bazel`, `MODULE.bazel`, `MODULE.bazel.lock`, the removal of placeholder
  `src/main.rs`, and the new `crates/`, `examples/e2e/events-lifecycle/`, and
  `tools/` paths.

## Toolchain and build identity

```text
cargo 1.90.0 (840b83a10 2025-07-30)
rustc 1.90.0 (1159e78c4 2025-09-14)
bazel 9.2.0
Cargo binary sha256: 0e84cab6a25dde19e04619676f028bfbe282fddd89b70c44bbcb5b99c94cb209
Bazel binary sha256: 987e12005e93450ef77e501d9929fc5cab81a0a876b2f916f5d5594e7ce8a036
```

The committed dependency inputs pin `nostr = 0.45.3`, `tokio = 1.53.1`, and
Rust `1.90.0`. Cargo metadata reports four production packages (`fava`,
`fava-events`, `fava-event-store-memory`, and `fava-subscriptions`) plus the
non-production `fava2-events-lifecycle` package. There is no absolute local
dependency or import from another Fava codebase.

## Executed gates

| Command | Result |
|---|---|
| `tools/cargow metadata --no-deps --format-version 1` | PASS; exactly four production members plus the lifecycle target |
| `tools/cargow fmt --all -- --check` | PASS |
| `tools/cargow clippy --workspace --all-targets -- -D warnings` | PASS |
| `tools/cargow test -p fava-events` | PASS; 2 unit tests, including the ordered-expiry falsifier, plus 1 compile-fail API test |
| `tools/cargow test -p fava-event-store-memory --test conformance` | PASS; 10 tests |
| `tools/cargow test -p fava-subscriptions --test retained` | PASS; 5 tests |
| `tools/cargow test --workspace --all-targets` | PASS; 21 tests |
| `tools/cargow test --workspace --doc` | PASS; 2 compile-fail API tests |
| `tools/check-build-parity.sh` | PASS; same five source roots in Cargo and Bazel |
| `tools/bazelw query //...` | PASS; 15 labels load with repo-local output, temp, repository-content, and disk-cache paths; no semantic-demand target is present |
| `tools/bazelw test //crates/fava-events:tests //crates/fava-event-store-memory:conformance //crates/fava-subscriptions:retained //examples/e2e/events-lifecycle:test` | PASS; all 4 shared targets execute |
| `tools/bazelw test //:all` | PASS; all 7 Slice 1 targets |
| `tools/bazelw test //...` | PASS; all 8 tests in the approved/prior whole-worktree graph |
| `tools/bazelw build --config=fmt-check //crates/... //examples/e2e/events-lifecycle:all` | PASS; 12 targets |
| `tools/bazelw build --config=clippy //crates/... //examples/e2e/events-lifecycle:all` | PASS; 12 targets with warnings denied |
| `tools/cargow run -p fava2-events-lifecycle` | PASS |
| `tools/bazelw run //examples/e2e/events-lifecycle` | PASS with the same ids and revision sequence |
| `openspec validate slice-1-production-events-and-subscriptions --strict` | PASS after the final source audit and Slice 1 gate rerun |

### Full repository Bazel result

After removing only the session-added accidental semantic-demand Bazel
package exposure, `tools/bazelw test //...` reached execution and passed all
eight tests: the seven Slice 1 tests and the pre-existing
`experiments/reactive-grammar:scenario`. The semantic-demand experiment remains
available through its own Cargo project but is absent from `bazel query //...`,
matching the prior and approved Bazel graph. A green whole-worktree Bazel gate
is now claimed.

## User-shaped lifecycle output

Both Cargo and Bazel emitted this deterministic output from the same production
scenario source:

```text
initial events_revision=0 subscription_revision=0 ids={}
acceptance events_revision=1 subscription_revision=0 ids={}
occurrence events_revision=2 subscription_revision=1 ids={"3bd10a793d46a8456660a5c9ff56e8a7aa2f294399c95aa6b1cde63474a5b60b"}
replacement events_revision=3 subscription_revision=2 ids={"8c54a2133c10695a850b1a45f295f94108b5943186772b1fdf7d425f9166f34d"}
deletion events_revision=4 subscription_revision=3 ids={}
expiry-ready events_revision=5 subscription_revision=4 ids={"fdaa8afe0f5cce53ac2c7c6794a316729d4262b1465ac848d1ea636faaa3c48d"}
expiry events_revision=7 subscription_revision=5 ids={}
```

The handle is opened once with `OnlyFrom([wss://relay.example])`. Local
acceptance is initially excluded, the factual occurrence admits the event, a
newer NIP-01 winner replaces it, same-author deletion retracts it, and a second
author's event retracts at its controlled-clock deadline without later event
traffic. The executable also asserts no Event revision for duplicate arrival or
invalid signature and no Subscription revision for the wrong-source event.

## Internal proof and exclusions

The shared conformance and retained suites additionally falsify partial memory
transactions, empty decisions, store refusal, change-history truncation without
event eviction, indexed/full-scan disagreement, malformed and multiple expiry
rows, earlier wait replacement, stale wait completion, fresh same-deadline
waiting when nothing is due, synchronous-opening misses, normalized-node
sharing/drop, source-mode collapse, irrelevant wakes, and snapshot rebuild.
The irrelevant-change regression deliberately routes a same-author,
different-kind Events commit through an unaffected Subscription's coarse
candidate set. It waits for a second affected handle to prove coordinator
consumption, then asserts the unaffected handle's entire public level
(`revision`, `events_revision`, and events) is unchanged and its waiter does
not wake.

The expiry falsifier inspects the owner-private stored index after inserting an
earlier deadline and two equal deadlines. It proves the exact
`(expiration, id)` order, `earliest_expiration()` selection from the first key,
removal of only the due prefix, deterministic id ordering at an equal
timestamp, and complete equal-deadline consumption. Production state keeps no
second parsed deadline on each event: future usable deadlines enter one
`BTreeSet<(Timestamp, EventId)>`, earliest selection reads `first()`, and the
due transaction walks only `take_while(expiration <= now)` before removing
those keys. Canonical raw expiration tags remain retained on the event.

Production source contains one absolute one-shot system-clock sleep and
signal-wait loops; it contains no interval sweep, retry sleep, traffic-triggered
expiry fallback, network work, or polling. Subscriptions consumes only Events
levels and change descriptions; it has no concrete EventStore dependency in its
production manifest and calls neither `EventStore::read` nor `transact`.

This evidence does **not** prove a real relay, restart retention, a durable
EventStore, Accounts, Publications, Routing, transport, authentication, typed
protocol projection, NIP-29, external integration, or the complete MVP.
