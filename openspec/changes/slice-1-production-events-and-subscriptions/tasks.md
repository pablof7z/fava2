## 1. Preserve the Baseline and Establish Executable Builds

- [x] 1.1 Re-read `fava2/architecture` and its `docs/architecture` mirror, record the current HEAD and dirty paths in the Slice 1 evidence record, and verify no pre-existing modified or untracked path is claimed as completed implementation.
- [x] 1.2 Add the root Cargo workspace and the `fava`, `fava-events`, `fava-event-store-memory`, and `fava-subscriptions` crate skeletons; verify `cargo metadata --no-deps --format-version 1` reports exactly those new production members plus the Slice 1 scenario target.
- [x] 1.3 Select and pin the minimal Nostr verification and async/runtime dependencies in Cargo and Bazel without importing another Fava codebase; verify the committed lock/module state resolves with no absolute local dependency and both graphs select the required versions.
- [x] 1.4 Add matching Bazel library and smoke-test targets over the same crate roots used by Cargo; verify Cargo and Bazel each compile and run the same shared smoke assertion rather than parallel implementations.
- [x] 1.5 Add a documented repository build wrapper or invocation that places Bazel output and disk cache under the already ignored `tmp/` path; verify `bazel query //...` reaches analysis in the managed workspace without using the unwritable home output base.
- [x] 1.6 Remove or repurpose the `hello, world` placeholder so it cannot be mistaken for Fava2 production behavior; verify the root build graph contains no placeholder-only `fava2` binary.
- [x] 1.7 Add formatting, clippy, and Cargo/Bazel source-parity checks; verify `cargo fmt --all -- --check`, workspace clippy with warnings denied, and the build-parity check all pass before domain implementation begins.

## 2. Implement the Required EventStore and Memory Store

- [x] 2.1 Define owner-level revision, event-record, occurrence, lifecycle, coordinate, coherent-read, change-description, `SnapshotRequired`, decision, and mutation values in `fava-events`; verify API tests can describe a complete transaction without a database-specific or protocol-package-specific type.
- [x] 2.2 Define `EventStore` with only coherent `read` and atomic Events-decided `transact` doors, including an associated backend error; verify compile-time/API tests reject store-free Events construction and expose no CRUD, notification, or app query shortcut.
- [x] 2.3 Implement `MemoryEventStore` over one synchronized state containing canonical facts, lifecycle state, indexes, revision, and bounded changes; verify concurrent read/transaction tests never observe a partially applied mutation or duplicate prior revision.
- [x] 2.4 Implement empty-decision and failed-decision atomicity rules; verify an empty mutation advances no revision and a controlled non-commit exposes none of the proposed canonical, lifecycle, index, revision, or change facts.
- [x] 2.5 Implement bounded retained change descriptions with a `SnapshotRequired` floor independent from event retention; verify truncating early descriptions leaves every canonical event, occurrence, deletion, supersession, expiry, and query result intact.
- [x] 2.6 Implement `MemoryEventStore` with `Infallible` operational reads/transactions and no capacity or eviction API; verify the conformance suite proves a fresh initial state, process-lifetime retention, and absence of I/O, capacity-refusal, and protocol-validation error variants.
- [x] 2.7 Run the backend-independent EventStore conformance suite through both Cargo and Bazel; verify both commands execute the same atomicity, coherence, freshness, empty-transition, retention, and snapshot-fallback cases.

## 3. Implement Production Events Acceptance and Lifecycle

- [x] 3.1 Implement one serialized Events owner with a complete immutable current level and wake-only change signal; verify a committed level is readable before wake, while refused, failed, idempotent, and empty transitions produce neither a revision nor a wake.
- [x] 3.2 Implement the sole signed-event acceptance transition with canonical id and Schnorr verification; verify valid events are accepted raw, bad ids and signatures commit nothing, and malformed or unknown protocol fields remain preserved.
- [x] 3.3 Implement known-id idempotency and byte-conflict refusal; verify identical repeat bytes reuse the record without another verification or revision while different bytes claiming the id return `BadId` unchanged.
- [x] 3.4 Implement factual unique `(event id, relay)` occurrences separate from canonical event bytes; verify local acceptance records none, a first real source occurrence advances one revision, and a repeated source occurrence advances none.
- [x] 3.5 Implement NIP-01 replaceable and addressable coordinates and deterministic winner selection; verify in-order and out-of-order arrivals select the same winner and distinct usable `d` values remain independent.
- [x] 3.6 Implement retained same-author deletion facts for event ids and addressable coordinates; verify accepted targets retract, later target arrival cannot resurrect them, and another author's deletion changes nothing.
- [x] 3.7 Implement the minimum global, author, kind, exact single-letter tag, id, and lifecycle indexes, including usable expiry deadlines ordered by `(expiration, id)`, and complete filter evaluation; verify every filter axis, inclusive time bounds, source predicate, accepted-result limit, and expiry-index ordering against falsifying reference cases.
- [x] 3.8 Preserve raw repeated, malformed, unrelated, and valueless tags while deduplicating only index postings; verify raw round trips are byte/field equivalent and index strategy never duplicates or invents a result.
- [x] 3.9 Emit bounded change descriptions naming every affected id and coordinate for acceptance, occurrence, winner, deletion, and visibility transitions; verify incremental replay reaches the same snapshot as a complete read.
- [x] 3.10 Run focused Events tests under Cargo and Bazel; verify both execute the same verification, idempotency, occurrence, replacement, deletion, filter, limit, index-consistency, revision, and notification-order cases.

## 4. Implement State-Derived Expiry

- [x] 4.1 Add tolerant extraction of usable NIP-40 expiration timestamps while preserving every raw tag; verify malformed rows are ignored, multiple usable rows choose the earliest, and equality is due.
- [x] 4.2 Add the Events-owned clock/wait boundary and production absolute-deadline implementation; verify the EventStore owns no timer and source inspection finds no periodic sweep, sleep-and-retry loop, or traffic-triggered expiry fallback.
- [x] 4.3 Implement one current expiry wait derived after startup and completed transactions; verify an earlier deadline replaces it, an unchanged deadline does not restart it, and a non-current completion changes no state.
- [x] 4.4 Implement the atomic due-time transaction and already-due acceptance path from the stored ordered expiry index rather than an unbounded event scan; verify earliest-deadline lookup and due-prefix selection use `(expiration, id)` order, due events never become visible, expiry without later traffic retracts current events, and an empty due-time decision advances no revision or signal.
- [x] 4.5 Re-derive a fresh wait after every successful consumed completion, including when the next deadline has the same timestamp; verify deterministic controlled-clock tests reject superseded completions and accept the fresh same-deadline wait.
- [x] 4.6 Run the full expiry falsifier matrix under Cargo and Bazel; verify both execute the expiry cases, including equal-deadline id ordering and index removal after due selection, and the production memory-store path exposes no returned store-failure transition.

## 5. Implement Retained Raw Subscriptions

- [x] 5.1 Define immutable raw `Query<EventMatch>` plans with NIP-01 filter alternatives and explicit per-selection `ReadRelays::From` or `ReadRelays::OnlyFrom`; verify this slice exposes no implicit `Routed` construction, Router, relay state, or wire dependency.
- [x] 5.2 Normalize raw selection result identity by complete filters, source mode, and exact relay set while keeping acquisition identity separate; verify equal `From(r1)` and `OnlyFrom(r1)` selections never share result state even if their future acquisition keys agree.
- [x] 5.3 Implement the Subscriptions owner, normalized node retention, per-handle immutable query, complete current level, revision, and wake-only signal; verify `current()` is immediate and `changed()` wakes only after a complete newer level is readable.
- [x] 5.4 Implement synchronous finite opening by attaching to Events before reading the initial source revision; verify an adversarial commit at every opening boundary is either in the initial result or causes a later wake without another Events transition.
- [x] 5.5 Implement local matching for `From`, `OnlyFrom`, `From([])`, and `OnlyFrom([])`; verify `From` ignores occurrence for results, `OnlyFrom` requires an exact-set occurrence, the empty modes stay distinct, and opening creates no network work or polling.
- [x] 5.6 Implement incremental candidate lookup and reverse result membership from Events affected ids and coordinates; verify acceptance, occurrence-only changes, winner replacement, deletion, and expiry update one retained handle without scanning unrelated normalized nodes in selective fixtures.
- [x] 5.7 Implement `SnapshotRequired` recovery from one coherent Events snapshot; verify a handle deliberately held behind the retained change floor rebuilds to the same complete result as a freshly opened equivalent query.
- [x] 5.8 Implement handle-drop retention and normalized-node cleanup without unauditable reference counters; verify dropping one of two equivalent handles leaves the other live and dropping the last removes only Subscriptions-derived state.
- [x] 5.9 Implement irrelevant-change suppression and signal coalescing; verify unrelated Events commits do not advance an unaffected handle and several relevant commits consumed together yield one readable latest complete level rather than payload replay.
- [x] 5.10 Run focused Subscription tests under Cargo and Bazel; verify both execute the same synchronous-opening, missed-wake, source-mode, occurrence, lifecycle-retraction, snapshot-rebuild, sharing, drop, and no-poll cases.

## 6. Assemble the Public Slice and Prove It Honestly

- [x] 6.1 Implement `fava` assembly that requires an app-supplied EventStore, creates Events and Subscriptions, and delegates signed-event acceptance and raw subscribe operations without owning alternate state; verify compile-fail/API tests find no store-free constructor or second ingress/read path.
- [x] 6.2 Add a new compiled `events-lifecycle` scenario without modifying the richer aspirational examples; verify Cargo and Bazel build the same scenario source against production crates and no external integration, Router, Publications, transport, or acceptance-only mutation dependency appears.
- [x] 6.3 Drive valid externally signed events through the public assembly and one retained explicit-source handle; verify scenario output records exact Events/Subscription revisions and ids for initial empty state, acceptance, qualifying occurrence, winner replacement, same-author deletion, and clock-driven expiry without reopening or polling.
- [x] 6.4 Add negative scenario assertions for invalid signature, duplicate arrival, wrong-source occurrence, and irrelevant event changes; verify refused/no-op inputs produce no false result, revision, or wake.
- [x] 6.5 Run `cargo fmt --all -- --check`, workspace clippy with warnings denied, focused crate tests, `cargo test --workspace --all-targets`, the documented Bazel focused targets, and `bazel test //...`; verify every command reaches execution and record pass/fail separately rather than collapsing an environment stop into a test result.
- [x] 6.6 Run the lifecycle scenario from a clean build through both supported build entry points and retain exact HEAD, tool versions, commands, event ids, revisions, and stdout in the Slice 1 evidence record; verify the record explicitly says relay, restart retention, Publications, external integration, and full MVP remain unproved.
- [x] 6.7 Audit the final source and diff for forbidden scope growth and dirty-worktree damage; verify searches find no polling, compatibility surface, prior-codebase dependency, Router/wire/authentication/Publication implementation, direct EventStore reads from Subscriptions, or modifications to unrelated pre-existing paths.
- [x] 6.8 Re-run `openspec validate slice-1-production-events-and-subscriptions --strict` and the full Cargo/Bazel gates after the audit; verify all proposal requirements have executable evidence and only then mark this change ready for implementation review or archive.
