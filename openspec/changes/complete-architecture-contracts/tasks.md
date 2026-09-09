## 1. Reconcile the moving baseline

- [x] 1.1 Re-read both architecture pads and current dirty source; update the design gap table with any intervening implementation and verify every retained gap still has concrete source evidence.
- [x] 1.2 Capture a reproducible source manifest including untracked crates, run `tools/cargow test --workspace --locked`, and record target counts and exact failures rather than reusing the proposal's 101-test baseline.
- [x] 1.3 Reconcile the existing redb backends and expiry blocked/recover behavior with local docs; verify read failure, known noncommit, indeterminate commit and explicit recovery behavior using owner-boundary fault injection, without building another store or retry loop.
- [x] 1.4 Add missing Bazel targets/suite membership for existing redb and Router packages; verify every Cargo behavioral target has a named Bazel counterpart and both build graphs include the same implementation.

## 2. Complete owner-driven effects and recovery

- [x] 2.1 Give Publications an owner-local initial level read and Accounts availability observation; verify a recovered unsigned publication resumes after exact signer attachment with no unrelated query, publication or manual advance call.
- [x] 2.2 Move signature execution outside Publications transition locks and qualify completions by current identity/phase; verify a delayed Alice signer does not block Bob's publication or current-state reads and a late result cannot mutate failed work.
- [x] 2.3 Make current Relays authentication signing wait on exact account availability; verify reattachment resumes the current challenge and stale policy/signing results after challenge replacement or reset do nothing.
- [x] 2.4 Reduce Fava assembly to public dependency/effect wiring and remove app-required advancement paths; verify initial recovered signed send demand starts without an extra wake and dropping the assembled graph releases observers/tasks.

## 3. Complete the retained reactive subscription graph

- [x] 3.1 Unify raw and closed query node retention under Subscriptions; verify nested and final selections contribute semantic demand through one final handle and opening performs no network I/O.
- [x] 3.2 Complete id binding and fixed/bound relay template modes with scalar validation; verify invalid types fail at construction and empty bindings never broaden filters.
- [x] 3.3 Retain exact contributor sets for materialized values/selections and shared acquisition; verify first/duplicate/last contributor transitions and two group-id/relay values remain independently bound.
- [x] 3.4 Extend candidate and reverse-result indexing to the unified dependency graph; compare incremental results with full snapshot evaluation for replacements, deletion, expiry, occurrence-only updates, multiple filter branches and bounded-history fallback.
- [x] 3.5 Derive pending Publications matches inside ordinary/closed evaluation; verify offline pending-list changes update dependent values while exclusive-occurrence selections exclude them.
- [x] 3.6 Commit accepted/pending correlation in subscription snapshots; verify two publication ids promoting to the same signed event produce one accepted match carrying both ids, and retired pending projections never reappear after lifecycle removal.
- [x] 3.7 Publish result, matches, source revisions and demand as one local subscription transition; verify a dependency change during opening causes a later wake and unchanged projections do not emit artificial result revisions.
- [x] 3.8 Present raw and typed results through the single ordinary subscribe operation, migrate Fava2 callers and delete the replaced closed/projected/local-first entry paths and dedicated tests; verify public API examples compile and source search finds no remaining retired entry points.

## 4. Add source knowledge and actual relay-author integration

- [x] 4.1 Expose per-materialized-selection source state beside results; verify routed-empty, explicit local-only, empty occurrence qualification and absent binding are four distinguishable levels, and inspection creates no demand.
- [x] 4.2 Map exact Relays coverage to Pending/Live/Stopped source state; verify post-EOSE attachment only inherits covered state, stopped work retains exact endings, and stale old-connection EOSE/CLOSED cannot settle replacement sources.
- [x] 4.3 Connect structural relay-author demand to actual Relays document state in Fava assembly; verify first demand loads, a late usable key admits stored state, failed refresh preserves the key, and successful missing/new keys retract old contributions without polling.
- [x] 4.4 Drive NIP-11 and WebSocket effects in the supported fixture runtime through qualified public completions; verify replacement/reload supersedes old HTTP results and one slow relay does not block another.
- [x] 4.5 Build the one-handle follows-to-saved-groups-to-host-state scenario through real production assembly and fixture transports; verify changing accounts/follows retracts only unique demand, same group ids remain host-scoped, and broader subscriptions receive accepted events discovered by the nested query.

## 5. Complete inspectable Routing

- [x] 5.1 Add stable Route/Router identity and complete work, target resolution, progress and reason snapshots; verify each Router sees only its exact declared query states and inspection preserves every contribution to a shared relay.
- [x] 5.2 Validate all support acquisition as explicit before opening; verify routed support is refused without recursion, store read failure returns an inspectable error rather than panic/empty success, and failed preparation releases any newly acquired support.
- [x] 5.3 Retain exact Route/Router/Query contributors through ordinary Subscriptions; verify two Routes and an app share support until the last contributor leaves, including duplicate attach/detach attempts.
- [x] 5.4 Implement atomic read-work replacement on the same Route and keep publication work immutable; verify new support attaches before old release, no empty intermediate snapshot appears, and late old-work results are ignored.
- [x] 5.5 Complete outbox author/recipient roles and the full accepted-list/source-progress matrix from the spec; verify known-empty, absent-from-nonempty-live-sources, stopped, pending and no-source cases remain distinct and later live lists update the same Route.
- [x] 5.6 Complete app, hint and fallback contributions for both work kinds; verify explicit work invokes zero Routers, indexers are not implicit destinations, and fallback gives way to ordinary choices without waiting for settlement.
- [x] 5.7 Expose the exact retained Route through routed subscription sources; verify repeated inspection returns the same identity, explicit sources have none, and read-work replacement remains inspectable.

## 6. Complete routed publication delivery

- [x] 6.1 Fix publication routing descriptions from durable complete input and author, retain implicit Routes and expose them through Publication; verify newer replaceable winners cannot change input/work and explicit destinations never create a Route.
- [x] 6.2 Separate acquired destinations/reason sets from later event-qualified deliveries; verify an unsigned waiting publication can durably acquire choices without a fabricated event id or pre-acceptance send.
- [x] 6.3 Consume complete Route levels in Publications and atomically union destinations/reasons; verify repeated revisions are idempotent and new reasons on one relay do not create duplicate delivery.
- [x] 6.4 Keep one exact durable ledger encoding with no version, migration or fallback decoder; verify reopen retains complete input, acquired reasons and exact outcomes from that same layout.
- [x] 6.5 Rebuild implicit discovery on recovery while retaining committed obligations; verify an already acquired fallback destination survives a changed Route and only unfinished eligible delivery resumes.
- [x] 6.6 Prove the r1/r2/r3-then-r4 sequence with delayed indexer discovery through production assembly; verify early sends proceed, r4 receives the same event after durable acquisition, and current settlement never makes routed work terminal.
- [x] 6.7 Inject post-acceptance acquisition commit failures; verify unconfirmed destinations never send and existing failed-owner behavior remains intact, including frozen facts, wakeups and reconstruction from reopened state.

## 7. Implement the builder addendum

- [x] 7.1 Establish one ordinary shared builder boundary compatible with Accounts and durable Publications input; verify mixed protocol extensions return that builder and no parallel builder/publication lifecycle remains.
- [x] 7.2 Implement the one typed/raw tag operation for public keys, complete accepted references, markers and protocol values; verify exact raw preservation, complete applicable references and absence of Routing/network/signing effects.
- [x] 7.3 Implement target-derived hint handling without inventing a multiple-occurrence ranking contract; verify explicit/single-occurrence hints have justified provenance and missing required hint material cannot silently produce an invalid repost.
- [x] 7.4 Implement reply construction from complete accepted targets; verify pinned NIP-10 root/nested-note vectors and NIP-22 root-scope/parent vectors, including reply-to-comment and addressable targets, without caller-supplied thread position.
- [x] 7.5 Implement repost construction through the same primitive; verify pinned NIP-18 kind-6/kind-16, exact target/body, protected-content and coordinate/reference vectors with appropriate hint material.
- [x] 7.6 Migrate Fava2 examples and protocol constructors to the shared primitive, preserving explicit raw use for unknown vocabulary; verify signing and publication reopen preserve complete builder content and existing signed-event bytes.

## 8. Prove and reconcile the complete contracts

- [x] 8.1 Register runnable Cargo/Bazel architecture scenarios rather than illustrative `main.rs` files; verify reactive group, routed read, staged publication and authentication scenarios each execute nonzero assertions through production owners.
- [x] 8.2 Run real-transport authentication fixtures for successful shared read/send authentication, challenge replacement after each ending, account isolation, signed author absent from Accounts, signer reattachment and stale completions; verify exact wire frames and public levels without app retry logic.
- [x] 8.3 Run `tools/cargow test --workspace --locked` and `tools/bazelw test //:all`, plus registered relay fixture commands; record exact source manifest, commands, nonzero scenario counts and any unrun proof separately.
- [x] 8.4 Reconcile local architecture docs and the design inventory with completed behavior, including newer expiry recovery; verify each claimed-complete row links to executable evidence and deferred policies remain explicitly deferred.
- [x] 8.5 Confirm Fava2 ships no consumer-specific compatibility path, migration task or external integration requirement.
- [x] 8.6 Validate `complete-architecture-contracts` with `openspec validate --strict` and verify every capability scenario maps to passing evidence before marking this change implemented; keep all outstanding work unchecked.
