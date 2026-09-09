# Apply evidence

## No-consumer and exact-layout audit — 2026-09-06

Fava2 is a new codebase with no external consumer integration. The current
repository has no migration, legacy adapter, import, alias, fallback decoder,
data conversion, versioned durable layout, or alternate API for another Fava
implementation.

The Publications wire state has one exact encoding: its serialized record has
no format-version field, and every persisted wire type rejects unknown fields.
It therefore accepts only the current layout rather than treating an earlier
layout as an input to convert or support.

Each redb store has one explicit initialization door, `create()`. Its `open()`
path opens the required table through a read transaction and fails when that
table is absent; it does not start a write transaction or create a table. The
Accounts, Events and Publications redb tests each create an uninitialized
database, call `open()` twice, and prove both calls fail without changing it.

The consumer-cutover OpenSpec change and the two Mosaico architecture plans
were removed. The remaining active OpenSpec changes specify library behavior
only, and their scope text records the no-consumer, one-layout boundary.

Verification completed successfully:

```sh
tools/cargow fmt --all -- --check
tools/cargow test --workspace --all-targets --locked
tools/bazelw test //:all
openspec validate slice-1-production-events-and-subscriptions --strict
openspec validate complete-architecture-contracts --strict
git diff --check
```

Cargo ran 152 tests and Bazel passed all 16 registered targets. The source
audit found no prior-Fava or Mosaico dependency, migration path, versioned
ledger, fallback decoder, or database-table creation in an `open()` path.

## 8.1–8.6 Complete architecture proof and reconciliation — 2026-09-06

[`architecture-scenarios.md`](architecture-scenarios.md) registers the executable Cargo/Bazel scenarios; no completion claim depends on an `examples/e2e/*/main.rs` sketch. The reactive-group, routed-read, staged-publication and authentication cases run through production Fava/Relays owners and qualified fixture transport completions.

Authentication coverage includes shared read/send AUTH resumption, account isolation, exact signer reattachment, an external signed author absent from Accounts, replacements after declined/refused/failed attempts, and stale policy/signing/socket completions. The new external-author fixture proves an immutable event reaches exact send demand without an Accounts entry. The new Relay fixture proves a later challenge supersedes both refused and failed attempts while retaining the connection's bound account. Application code does not retry AUTH, REQ or EVENT work.

`docs/architecture/publications.md`, `routing.md` and `API.md` now distinguish the narrow publication route source (revision plus destinations/reasons) from an inspectable read Route, describe shared builder construction, and name concrete destination reasons. `design.md` retains its baseline audit but adds a current implementation/evidence matrix, including `ExpiryBlocked` and explicit recovery. Deferred cancellation, retention/GC, routed closure, event eviction, pagination/auth hints and the other listed policies remain explicitly deferred.

Fava2 has no external consumer integration. The durable ledger has one exact current layout: it contains no format version, migration, importer, compatibility alias or fallback decoder.

Commands:

```sh
tools/cargow fmt --all -- --check
tools/cargow test -p fava one_handle_follows_saved_groups_to_host_state_through_fixture_transport --locked
tools/cargow test -p fava outbox_route_keeps_identity_through_live_absence_empty_and_late_lists --locked
tools/cargow test -p fava routed_publication_stages_app_and_outbox_destinations_then_delivers_late_recipient --locked
tools/cargow test -p fava authentication_waits_for_the_selected_account_to_become_available --locked
tools/cargow test -p fava externally_signed_author_absent_from_accounts_reaches_its_exact_send_demand --locked
tools/cargow test -p fava-relays accepted_authentication_recreates_the_exact_waiting_read_and_send --locked
tools/cargow test -p fava-relays later_challenge_replaces_bound_refused_and_failed_attempts --locked
tools/cargow test -p fava-relays reset_rejects_a_stale_authentication_answer_and_ok --locked
tools/cargow test --workspace --locked
tools/bazelw test //crates/fava:tests //crates/fava-relays:tests
tools/bazelw test //:all
openspec validate complete-architecture-contracts --strict
git diff --check
```

Result: every command exited 0. The eight focused Cargo scenario invocations each ran one nonzero-assertion test. The final workspace run passed 150 unit/integration tests and 3 nonzero doctests. Bazel's root suite contains 16 registered test targets and passed all 16 (4 executed, 12 cache hits). The only separately registered executable example is `//examples/e2e/events-lifecycle:test`, which passed. The remaining `examples/e2e/*/main.rs` files are intentionally illustrative and were not run as proof; their exclusion is explicit in `architecture-scenarios.md`.

### Pre-policy-sweep source manifest

Generated before the no-consumer policy sweep with `git rev-parse HEAD`, `git diff --name-only | sort`, and `git ls-files --others --exclude-standard | sort`.

```text
HEAD: 63c9396e96344d80aa4b3d9637ff3dfe20249ad2

Tracked modified paths:
BUILD.bazel
Cargo.lock
Cargo.toml
MODULE.bazel.lock
crates/fava-accounts/src/lib.rs
crates/fava-event-store-memory/src/lib.rs
crates/fava-event-store-memory/tests/conformance.rs
crates/fava-events/Cargo.toml
crates/fava-events/src/lib.rs
crates/fava-publications-redb/Cargo.toml
crates/fava-publications-redb/src/lib.rs
crates/fava-publications/src/lib.rs
crates/fava-relays/src/lib.rs
crates/fava-simple-groups/BUILD.bazel
crates/fava-simple-groups/Cargo.toml
crates/fava-simple-groups/src/lib.rs
crates/fava-simple-groups/tests/package.rs
crates/fava-subscriptions/BUILD.bazel
crates/fava-subscriptions/Cargo.toml
crates/fava-subscriptions/src/lib.rs
crates/fava-subscriptions/tests/retained.rs
crates/fava-transport-websocket/src/lib.rs
crates/fava/BUILD.bazel
crates/fava/Cargo.toml
crates/fava/src/lib.rs
docs/architecture/API.md
docs/architecture/README.md
docs/architecture/accounts.md
docs/architecture/authentication.md
docs/architecture/events.md
docs/architecture/persistence.md
docs/architecture/publications.md
docs/architecture/routing.md
examples/e2e/events-lifecycle/src/main.rs
examples/e2e/relay-auth/README.md
examples/e2e/relay-auth/main.rs

Untracked paths:
crates/fava-accounts-redb/BUILD.bazel
crates/fava-accounts-redb/Cargo.toml
crates/fava-accounts-redb/src/lib.rs
crates/fava-event-store-redb/BUILD.bazel
crates/fava-event-store-redb/Cargo.toml
crates/fava-event-store-redb/src/lib.rs
crates/fava-router-app/BUILD.bazel
crates/fava-router-app/Cargo.toml
crates/fava-router-app/src/lib.rs
crates/fava-router-fallback/BUILD.bazel
crates/fava-router-fallback/Cargo.toml
crates/fava-router-fallback/src/lib.rs
crates/fava-router-hints/BUILD.bazel
crates/fava-router-hints/Cargo.toml
crates/fava-router-hints/src/lib.rs
crates/fava-router-hints/tests/routed_reads.rs
crates/fava-router-outbox/BUILD.bazel
crates/fava-router-outbox/Cargo.toml
crates/fava-router-outbox/src/lib.rs
crates/fava-routing/BUILD.bazel
crates/fava-routing/Cargo.toml
crates/fava-routing/src/lib.rs
openspec/changes/complete-architecture-contracts/.openspec.yaml
openspec/changes/complete-architecture-contracts/architecture-scenarios.md
openspec/changes/complete-architecture-contracts/design.md
openspec/changes/complete-architecture-contracts/evidence.md
openspec/changes/complete-architecture-contracts/proposal.md
openspec/changes/complete-architecture-contracts/specs/inspectable-routing/spec.md
openspec/changes/complete-architecture-contracts/specs/integrated-reactive-subscriptions/spec.md
openspec/changes/complete-architecture-contracts/specs/owner-driven-progress/spec.md
openspec/changes/complete-architecture-contracts/specs/routed-publication-delivery/spec.md
openspec/changes/complete-architecture-contracts/specs/subscription-source-knowledge/spec.md
openspec/changes/complete-architecture-contracts/specs/typed-event-construction/spec.md
openspec/changes/complete-architecture-contracts/tasks.md

```

## 5.5–5.6 Complete Outbox and composition — 2026-09-06

Outbox now applies author write-relay semantics to implicit publications and
recipient read-relay semantics to their normalized `p`-tag recipients. Its
source-state matrix remains target-level routing data: existing Fava fixture
tests distinguish no source, Pending, Live absence, KnownEmpty and Stopped,
then prove a later accepted list advances one retained Route. The staged
publication fixture proves cached author-write and recipient-read choices are
destinations, while the indexer itself is only explicit support work.

All four Router implementations now project both read and immutable
publication work. Fava fixture coverage proves an explicit publication invokes
zero Routers and exposes no route; an implicit app route retains one identity;
configured hints become destinations; and fallback is acquired while Outbox is
unsettled, then replaced in the current Route by its ordinary choice without
removing the already committed fallback publication obligation.

Commands:

```sh
tools/cargow fmt --all -- --check
tools/cargow test -p fava -p fava-router-hints -p fava-router-outbox -p fava-router-app -p fava-router-fallback --locked
tools/bazelw test //crates/fava:tests //crates/fava-router-hints:routed_reads
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. Cargo ran 23 Fava tests and 6 Router Hints
integration tests; both selected Bazel targets and strict validation passed.

## 7.1–7.6 Typed event construction — 2026-09-06

`fava-publications` now exposes `EventBuilderExt` and `TagValue` directly on
the ordinary `nostr::EventBuilder`; there is no wrapper builder or second
publication lifecycle. Raw `Tag` rows, public keys, complete accepted Event
records and protocol-owned `SimpleGroup` values all use that operation.
`AcceptedEventReference` derives a relay hint only from one accepted occurrence
or an explicit caller hint; more than one occurrence has no unstated ranking.

The constructors derive thread and repost data only from the complete target.
Pinned fixtures cover NIP-10 marked root/reply tags, NIP-22 carried upper-case
root scope with lower-case parent tags for comments and addressable targets,
and NIP-18 kind 6/kind 16 repost body, coordinate and protected-content rows.
Missing target hint material refuses repost construction. The Fava NIP-42
constructor and NIP-29 group-management constructor now invoke the same
primitive; their other open-vocabulary rows remain explicit raw tags.

`tagged_builder_remains_the_exact_durable_publication_input` proves raw and
typed rows survive Publication reconstruction unchanged. The constructor tests
perform no owner operation: they return `nostr::EventBuilder`, so routing,
network, signing and publication effects cannot be started by construction.

Commands:

```sh
tools/cargow fmt --all -- --check
tools/cargow test -p fava-publications -p fava-simple-groups -p fava --locked
tools/bazelw test //crates/fava-publications:tests //crates/fava-simple-groups:tests //crates/fava:tests
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. Cargo ran 34 Publications tests, 5 NIP-29
package tests and 20 Fava tests; all three Bazel targets and strict OpenSpec
validation passed.

## 6.1–6.7 Routed publication delivery — 2026-09-06

`fava-publications` now owns a narrow `PublicationRouter` relationship and
retains the exact route identity for each implicit publication. The immutable
description derives from the accepted input and selected/signed author; explicit
destinations do not create a route. The route source delivers complete levels
to Publications, which atomically unions durable `AcquiredDestination` relay
reasons before creating an event-qualified `Delivery` after Events acceptance.

The durable ledger has one exact current encoding. It separately stores acquired
relay reasons and delivery outcomes; it has no version, migration or fallback
decoder.
Fava adapts Routing's immutable publication routes at assembly, so Routing owns
support subscriptions and pure router decisions while Publications owns the
durable acquisition/send boundary. Recovery rebuilds route discovery without
removing acquired relays or completed deliveries.

The production fixture stages app r1 plus cached author-write r2 and
recipient-read r3 destinations, then receives a later recipient list through
the indexer and acquires r4 for the same accepted event. The owner-local failure
test injects an indeterminate acquisition commit and proves no unconfirmed relay
appears in send demand. Publications unit tests additionally prove unsigned
acquisition has no fabricated event id, reason unions remain one delivery per
relay, and recovery preserves a completed fallback while adding an unfinished
ordinary destination. The Redb reopen test proves complete reasons survive the
declared format.

Commands:

```sh
tools/cargow fmt --all -- --check
tools/cargow test -p fava-publications -p fava-publications-redb -p fava -p fava-routing -p fava-router-app -p fava-router-fallback -p fava-router-hints -p fava-router-outbox --locked
tools/bazelw test //crates/fava-publications:tests //crates/fava-publications-redb:tests //crates/fava-router-hints:routed_reads //crates/fava:tests
```

Result: all commands exited 0. Cargo ran 27 Publications tests, 4 Redb reopen
tests, 20 Fava production-assembly tests, and 6 Router Hints integration tests;
the selected Bazel targets all passed.

## Baseline recheck — 2026-09-05

```text
HEAD: 63c9396e96344d80aa4b3d9637ff3dfe20249ad2
architecture SHA-256: af03db70324bb81d3f2b936ebf78497989f743d7d00a42ccdedd3005eb669a56
architecture-addendum SHA-256: 3f6357ce5313edace2f1f7694a7d4343612b1eda18612009848ebdce210af2b8
```

The full `fava2/architecture` and `fava2/architecture-addendum` pad documents
were reread through the pad CLI. They remain 2,842 and 83 lines respectively.

### Dirty source manifest

Generated with:

```sh
git rev-parse HEAD
git diff --name-only | sort
git ls-files --others --exclude-standard | sort
```

Tracked implementation/document changes:

```text
Cargo.lock
Cargo.toml
crates/fava-accounts/src/lib.rs
crates/fava-event-store-memory/src/lib.rs
crates/fava-event-store-memory/tests/conformance.rs
crates/fava-events/Cargo.toml
crates/fava-events/src/lib.rs
crates/fava-publications/src/lib.rs
crates/fava-relays/src/lib.rs
crates/fava-simple-groups/src/lib.rs
crates/fava-subscriptions/src/lib.rs
crates/fava-subscriptions/tests/retained.rs
crates/fava-transport-websocket/src/lib.rs
crates/fava/Cargo.toml
crates/fava/src/lib.rs
docs/architecture/API.md
docs/architecture/accounts.md
docs/architecture/authentication.md
docs/architecture/events.md
docs/architecture/persistence.md
examples/e2e/events-lifecycle/src/main.rs
examples/e2e/relay-auth/README.md
examples/e2e/relay-auth/main.rs
```

Untracked implementation crates:

```text
crates/fava-accounts-redb/
crates/fava-event-store-redb/
crates/fava-router-app/
crates/fava-router-fallback/
crates/fava-router-hints/
crates/fava-router-outbox/
crates/fava-routing/
```

The current OpenSpec change is also untracked during application and is excluded
from the implementation crate list above.

### Cargo workspace baseline

Command:

```sh
tools/cargow test --workspace --locked
```

Result: exit 0; 101 passed; 0 failed; 0 ignored. This includes nonzero unit,
integration, example and doctest targets. Cargo also reports zero-test targets
for several packages; those are not behavioral evidence. No Bazel or live-relay
command has been run for this recheck.

## 1.3 Store failure and expiry recovery — 2026-09-05

The EventStore contract and the local persistence/event architecture documents
agree on the required distinction: `NotCommitted` proves absence, while
`Indeterminate` requires rereading durable state and must never become an event
refusal. `MemoryEventStore` has no operational failure result. `RedbEventStore`
uses immediate durability, reports encoding before a write as `NotCommitted`,
and conservatively reports operational transaction failures as `Indeterminate`.

`fava-events` now contains an owner-boundary `FaultStore` test double. It
injects an unreadable current level, a known-noncommit transaction and a commit
whose acknowledgement is lost. The tests prove that the first two expose no
new Events level or wake, while an indeterminate committed mutation is
reconciled by exact reread and remains an indeterminate acceptance result.
The existing expiry test injects a failed due-time transaction, observes
`ExpiryBlocked`, verifies ingress refusal, then calls `recover_expiry()` and
observes the complete due set retired. No retry loop or additional store was
introduced.

Commands:

```sh
tools/cargow test -p fava-events --locked
tools/cargow test -p fava-event-store-memory --test conformance --locked
tools/cargow test -p fava-event-store-redb --locked
```

Result: exit 0 for all three commands: `fava-events` 6 unit tests plus one
compile-fail doctest; memory-store conformance 10 integration tests; Redb store
4 reopen/lifecycle integration tests.

## 1.4 Bazel graph parity — 2026-09-05

Added Bazel library/test targets for the existing untracked Accounts Redb,
EventStore Redb, Routing, Router App, Router Fallback, Router Outbox and Router
Hints crates. The root suite now names the three nonzero Cargo behavioral
targets missing from it: `fava-accounts-redb:tests`,
`fava-event-store-redb:tests`, and `fava-router-hints:routed_reads`.
`fava-publications-redb:tests` was already named. The remaining Router crates
have no Cargo behavioral target and are built as libraries through their
consumers.

Command:

```sh
tools/bazelw test //:all
```

Result: exit 0; 16 test targets passed (15 executed, 1 cached). The command
also analyzed and built the added library targets.

## 2.1–2.2 Publication-owned recovery and signing — 2026-09-05

`Publications::with_clock` now reads its restored level, subscribes to Accounts,
Events and its own wake signal, and uses only weak ownership in the observer.
The observer starts eligible signing and Events acceptance from each complete
level. A signer call is dispatched after the durable `Signing` transition and
outside the transition lock; its result is qualified by the retained
publication id, author and phase before it can commit. Owner shutdown wakes the
observer so it cannot keep Publications alive.

`recovered_unsigned_publication_resumes_on_its_exact_signer_attachment` rebuilds
an unsigned durable publication, attaches its exact signer, and waits for the
accepted result without a manual advancement call. `delayed_signing_does_not_block_other_progress_or_mutate_a_failed_owner`
holds Alice's signer, proves Bob reaches Events acceptance and a concurrent
current-state read completes, then fails the owner and proves Alice's late
signature cannot change its retained `Signing` fact.

Command:

```sh
tools/cargow test -p fava-publications --locked
```

Result: exit 0; 22 unit tests passed; 0 failed; 0 doctests.

## 2.3–2.4 Authentication availability and assembly-only wiring — 2026-09-05

After policy accepts NIP-42, Fava now retains the Relays-owned exact
`Signing` attempt while it waits on Accounts and Relays signals. It starts the
Accounts signing call only when the selected account is available, off the
runtime's transition path, and returns the result through Relays' existing
challenge/phase qualification. The new Fava scenarios prove that attachment
resumes the current challenge, a late policy decision after challenge
replacement emits no `AUTH`, and a delayed signer completing after connection
reset emits no `AUTH`.

Fava's assembly bridge now performs an initial demand reread and then only
translates Subscription and Publications levels into Relays demand. It no
longer invokes `advance_signing` or `advance_event_acceptance`. A shutdown
signal ends the bridge when Fava drops. The regression tests reconstruct an
already accepted signed Publication and observe its initial `Connect` effect
without a wake, then prove the bridge releases the last Accounts-held signer
after Fava drops.

Command:

```sh
tools/cargow test -p fava --locked
```

Result: exit 0; 12 unit tests plus one compile-fail doctest passed; 0 failed.

### Regression recheck after tasks 1–2

```sh
tools/cargow fmt --all -- --check
tools/cargow test --workspace --locked
tools/bazelw test //:all
```

All commands exited 0. Cargo completed 108 nonzero tests (including two
compile-fail doctests) with no failures. Bazel passed 16 test targets (7
executed and 9 cached), including the Fava, Events, Publications and retained
Subscriptions targets affected by automatic owner progress.

## 3.2 Typed closed-plan IDs and relay modes — 2026-09-06

`QueryValue` and `ScalarKind` now represent `EventId`. Closed templates can
bind that scalar into each materialized filter's exact `ids` set, and can use
fixed `From` or `OnlyFrom` relay sets as well as the existing bound relay
fields. Validation refuses an ID field of any other scalar kind before a plan
can be retained. An absent current-account value materializes no selection and
therefore no demand; a later exact ID produces only the matching filter and
the fixed relay demand.

Command:

```sh
tools/cargow test -p fava-subscriptions --test retained --locked
```

Result: exit 0; 16 retained-subscription integration tests passed; 0 failed.

## 3.1 Closed-plan demand retention — 2026-09-06

Closed nodes now retain every current materialized selection in the same
Subscriptions owner that serves raw demand. A closed selection has stable
filter demand identities while it remains materialized, retains any routed
Route object, and withdraws all demand when its final handle drops. Each update
materializes nested source and final selections, commits the selection level,
then wakes demand consumers to reread it. Route construction is the existing
synchronous Subscription/Router relationship and performs no wire I/O.

The retained integration tests cover an explicit closed selection and an
account-driven plan where both its contact-list input and final text-note
selection become routed demand through one final closed handle.

## 3.3 Exact closed-plan contributors and shared acquisition — 2026-09-06

Each materialized closed selection now has one stable work identity per filter
and a separate retained contributor identity for every complete source value
and its account/event origin. A static selection retains its own contributor.
When equal values materialize the same selection, Relays therefore receives one
work id with the complete contributor set. Adding or removing a contributor
updates that work in place; only the last departure withdraws it. The complete
`QueryValue`, including a correlated row, remains part of the contributor key.

`closed_demand_keeps_shared_work_until_its_last_exact_contributor_leaves`
proves first, duplicate, and last transitions for two source events that
materialize the same event-id filter. It observes one contributor, then two,
then the same retained work id with one, before the work is withdrawn.
`correlated_values_keep_one_bound_match_per_complete_pair` now uses two
different `(group id, relay)` rows and proves their two final explicit demand
entries retain their own tag filters and relay destinations.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava-subscriptions --locked
tools/bazelw test //crates/fava-subscriptions:retained
```

Result: exit 0 for all commands. Cargo ran 17 retained-subscription integration
tests (plus zero unit and doctest cases); Bazel ran the same 17-test target.

## 3.4 Unified incremental candidate and reverse-member index — 2026-09-06

The retained registry now uses one `SubscriptionKey` space for raw and closed
nodes. It indexes current materialized closed selections with the same
id/author/kind/wildcard matcher tables used by raw selections, and records all
closed result and source members in the same reverse-member table. A closed
update atomically replaces its matcher set and membership after committing its
new complete state. Incremental closed wake filtering now asks that shared
registry; missing change history deliberately returns all live raw and closed
nodes for full reevaluation.

`closed_incremental_index_matches_full_snapshots_for_event_transitions`
compares each incremental level with a freshly opened full evaluation after a
local-to-relay occurrence attachment, a replaceable metadata winner change, a
deletion, and expiry. Its closed query has independent TextNote and Metadata
filter branches. `closed_incremental_index_rebuilds_after_a_bounded_history_gap`
uses a one-change Events history and verifies the snapshot-required path
matches a new full evaluation after three committed events.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava-subscriptions --locked
tools/bazelw test //crates/fava-subscriptions:retained
openspec validate complete-architecture-contracts --strict
```

Result: exit 0 for all commands. Cargo and Bazel each ran 19 retained
subscription integration tests; strict OpenSpec validation passed.

## 3.5 Pending Publications as retained subscription input — 2026-09-06

Subscriptions can now assemble with a `Publications` owner. Its change level is
attached before initial evaluation and remains a retained dependency beside
Events, Accounts and relay-author levels. Ordinary state exposes matching
`PendingProjection` facts separately from verified `EventRecord`s. Closed state
does the same, and `ValuePlan::Extract` reads matching pending tags as
publication-identified contributors, so a pending list can materialize nested
and final demand without signing or transport activity. `OnlyFrom` selections
never match pending data because it has no relay occurrence. Fava's ordinary
assembly now installs this source for its own `subscribe` and closed-plan
operations.

`ordinary_subscription_retains_pending_publications_and_excludes_only_from`
opens both ordinary and occurrence-qualified handles before accepting an
offline publication; only the ordinary handle wakes with one pending fact.
`pending_publication_values_update_one_closed_plan_before_signing` opens a
follows-to-notes closed plan, accepts an unsigned local contact list, and
proves its tag value materializes the exact final author/relay demand while the
publication remains pending.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava --locked
tools/cargow test -p fava-subscriptions --test retained --locked
openspec validate complete-architecture-contracts --strict
```

Result: exit 0 for all commands. Fava passed 12 unit tests and one compile-fail
doctest; retained Subscriptions passed 21 integration tests; strict OpenSpec
validation passed.

## 3.6 Accepted/pending publication correlation — 2026-09-06

An ordinary `SubscriptionState` now commits an accepted-event-to-publication-id
map beside its Events records and pending projections. A pending projection
whose materialized event id is already in the query's accepted result is
suppressed from `pending`; all such publication ids are retained on that one
Events-owned record through `accepted_publications(event_id)`. A later
Publications level rereads the complete source and retracts the correlation
when its projections retire, without creating a replacement pending fact.

`accepted_event_carries_all_pending_publication_ids_without_resurrection`
constructs a recovered handoff before the Publications observer starts: two
durable publication identities name one accepted signed TextNote. It proves the
ordinary subscription has one accepted record, no duplicate pending projection,
and both ids on that record. After Publications consumes the handoff, deleting
the Event leaves both the accepted correlation and pending list absent.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava-subscriptions --locked
tools/bazelw test //crates/fava-subscriptions:retained
openspec validate complete-architecture-contracts --strict
```

Result: exit 0 for all commands. Cargo and Bazel each ran 22 retained
subscription integration tests; strict OpenSpec validation passed.

## 3.7 Complete retained subscription transitions — 2026-09-06

Subscription state now carries the exact Events revision and the exact
Publications revision sampled with its matching pending/correlation level. Raw
updates commit Events records, pending facts and publication correlations before
their one subscription wake. Closed opening attaches all dependency receivers
before sampling, prepares its initial materialized demand before registry
visibility, then registers state, reverse membership and demand as one visible
level. Later closed updates replace state and demand before waking readers.

`closed_attach_before_snapshot_prevents_a_concurrent_opening_miss` repeats a
racing accept/open sequence and proves every handle either starts with or later
wakes to the accepted Event. `unrelated_pending_levels_do_not_advance_an_ordinary_result_revision`
accepts a nonmatching pending metadata publication and proves a TextNote handle
neither wakes nor changes its retained level.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava --locked
tools/cargow test -p fava-subscriptions --locked
tools/bazelw test //crates/fava-subscriptions:retained
openspec validate complete-architecture-contracts --strict
```

Result: exit 0 for all commands. Fava passed 12 unit tests and one compile-fail
doctest; Cargo and Bazel each ran 24 retained subscription integration tests;
strict OpenSpec validation passed.

## 3.8 One ordinary raw/typed subscribe API — 2026-09-06

`Subscriptions::subscribe` and `Fava::subscribe` now take a
`SubscriptionInput`. A raw `Query` returns `RawSubscription` with its
`RawSubscriptionState`; `ReactiveQuery::project` creates `TypedQuery<T>`, and
that same `subscribe` operation returns `Subscription<T>` with
`SubscriptionState<T>`. Both inputs retain the existing shared dependency
graph and remain synchronous, finite opens. The public `SubscriptionInput`
documentation contains a compiled raw-and-typed example.

The NIP-29 package now returns `ReactiveQuery` or `TypedQuery<T>` and opens
them through `subscribe`. Fava, Routing, and every Router use the explicit raw
subscription types where they consume only raw support queries. The prior
`subscribe_closed`, `subscribe_projected`, `ClosedQuery`,
`ClosedSubscription`, `ProjectedQuery`, and LocalFirst entry points are gone.
The former LocalFirst promotion scenario is an ordinary-subscription test, and
the reactive retained tests build a typed query before passing it to
`subscribe`.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
rg -n '\b(ClosedQuery|ClosedSubscription|ProjectedQuery|subscribe_closed|subscribe_projected|local_first_subscriptions|LocalFirst)\b' crates examples --glob '*.rs'
tools/cargow test --workspace --locked
tools/bazelw test //:all
openspec validate complete-architecture-contracts --strict
```

Result: formatting and diff checks passed; the source search returned no
retired entry points. Cargo passed the complete locked workspace, including the
compiled public API doctest and 24 retained-subscription integration tests.
Bazel passed all 16 named test targets. Strict OpenSpec validation passed.

## 4.1–4.2 Retained source levels and exact relay coverage — 2026-09-06

Raw and typed subscription states now expose one `SubscriptionSource` per
materialized selection. Each source retains its selection, optional routed
Route identity, relay-set progress and per-relay `Pending`, `Live`, or
`Stopped { endings }` state. Source inspection is derived solely from retained
subscription plans, so it creates no demand. `RelayReadSource` maps each plan's
exact Relays demand ids onto its current `RelayReadPhase`; a stopped source
retains its exact `RelayReadEnd` values.

`source_entries_distinguish_routed_local_only_occurrence_and_absent_binding`
proves routed-empty, fixed local-only, impossible occurrence-qualified and
absent-binding levels remain distinct without demand. Fava's
`subscription_sources_map_exact_relay_read_phases` proves EOSE marks exact
coverage live, a late equal handle reads the retained live level and accepted
event, reset returns unfinished coverage to pending, and a stale EOSE changes
nothing. `subscription_source_retains_a_closed_read_ending` retains the exact
`CLOSED` message and connection-qualified ending.

## 4.3 Relay-author document bridge — 2026-09-06

Fava now supplies one Relays snapshot adapter to both `RelayAuthorSource` and
`RelayReadSource`. Relay-author queries observe Relays revisions directly. The
adapter exposes a loaded key, and preserves the previous usable key while a
refresh is loading or has failed; a successful document without `self`
deliberately retracts that authority. Structural relay-author demand continues
to drive Relays' existing NIP-11 load path.

`relay_document_key_requalifies_stored_group_state_without_polling` starts
with two already accepted host-state events. It proves the first NIP-11 key
admits matching stored state, a failed refresh preserves it, a successful
missing key retracts it, and a successful replacement key admits the other
stored state.

## 4.4–4.5 Fixture runtime and one-handle group flow — 2026-09-06

The Fava test fixture now consumes only public `Effect` values and returns only
the matching public connection, document, WebSocket-frame and Events-acceptance
completions. `fixture_runtime_keeps_slow_document_reload_separate_from_fast_websocket_work`
proves a stale HTTP result cannot replace the current document load, while an
independent fast relay completes its current document request and exact
REQ/EOSE read to `Live`.

`one_handle_follows_saved_groups_to_host_state_through_fixture_transport`
opens one final follows-to-saved-groups-to-state handle through Fava. Two
groups with the same id but different hosts remain independent; relay-delivered
state events also appear in a broader local subscription. Switching accounts
and replacing the follow list each retain the shared host demand and retract
only Bob's unique host demand.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test --workspace --locked
tools/bazelw test //:all
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. Cargo passed the locked workspace, including 17
Fava tests, 25 retained-subscription integration tests and the compiled public
API doctest. Bazel passed all 16 named test targets; strict OpenSpec validation
passed.

## 5.1 Inspectable Route snapshots — 2026-09-06

`RoutedReadRoute` now exposes `RouteState`: a stable route id and revision,
composed target results and progress, exact reason-preserving destinations, and
one `RouterState` for every configured stable `RouterId`. Each `RouterState`
retains only the complete raw subscription states for that Router's declared
support queries, together with its own pure ordinary or fallback contribution.
Read routes currently expose the one valid `WholeWork` target; publication
target expansion remains in the later routed-publication tasks.

Routers now implement `choose` rather than returning an unattributed
destination set. Routing derives its current choices from all ordinary
contributions, or fallback contributions only while ordinary choices are empty,
and merges every reason on a shared relay. The routed-read fixture verifies an
App Router has no support state while Relay Hints sees exactly its explicit
local support query; their stable ids differ and their shared relay retains
both `App` and `Hint` reasons in the current target choice.

Commands:

```sh
tools/cargow check --workspace --tests --locked
tools/cargow test -p fava-router-hints --locked
tools/cargow test -p fava --locked
tools/bazelw test //crates/fava-router-hints:routed_reads //crates/fava:tests //crates/fava-subscriptions:retained
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. The focused Cargo tests passed the routed-read
fixture and 17 Fava tests; all three focused Bazel targets passed; strict
OpenSpec validation passed.

## 5.2 Explicit support acquisition failures — 2026-09-06

Routing now validates every Router-declared support query before opening it.
A routed support query produces the retained `RouteFailure::RoutedSupport`
state and never recursively attaches work. A failed explicit support read
produces `RouteFailure::SupportRead`, which remains inspectable through the
routed subscription source instead of becoming a panic or an empty successful
Route.

The store-failure fixture opens one explicit support, fails the next, then
opens the routed primary after the injected failure. It proves failed route
preparation drops the support handle acquired before the failure: only the
primary failed-route node remains and there is no read demand. The recursive
support fixture likewise leaves only its primary failed-route node.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava-router-hints --locked
tools/cargow test -p fava --locked
tools/cargow test -p fava-subscriptions --test retained --locked
tools/bazelw test //crates/fava-router-hints:routed_reads //crates/fava:tests //crates/fava-subscriptions:retained
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. The Cargo routed-read tests, 17 Fava tests and
25 retained-subscription tests passed; all three focused Bazel targets passed;
strict OpenSpec validation passed.

## 5.3 Shared ordinary support contributors — 2026-09-06

Each retained routed raw node owns its Route, and each Route owns one ordinary
`RawSubscription` handle for every exact `(RouterId, Query)` support input.
Those handles use the same ordinary Subscription registry as an app query, so
equivalent supports retain one semantic request and release it only after the
last owning handle is gone.

`routes_and_an_app_retain_shared_support_until_the_last_handle_leaves` opens a
TextNote Route, an equivalent duplicate TextNote handle, a distinct ContactList
Route and an app subscription that all name one normalized explicit Metadata
support query. It proves the duplicate sees the retained same Route identity,
each Route's Router state retains that exact query, there is exactly one
explicit support demand, and it remains after the first route and then the
second route are released. The final app release retracts both the support
node and its request.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava-router-hints --locked
tools/cargow test -p fava --locked
tools/cargow test -p fava-subscriptions --test retained --locked
tools/bazelw test //crates/fava-router-hints:routed_reads //crates/fava:tests //crates/fava-subscriptions:retained
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. The routed-read fixture has four scenarios;
the 17 Fava tests and 25 retained-subscription tests passed. All three focused
Bazel targets and strict OpenSpec validation passed.

## 5.4 Atomic reactive read-work replacement — 2026-09-06

`Route` now retains a replaceable read-only work record: normalized filters,
routing-only input and exact ordinary support handles. Replacement first
prepares every new explicit support, snapshots the new complete Router state,
commits the same Route's next revision, then drops the replaced work. Support
observers subscribe before that commit, so any result that arrives during the
transition re-reads the current work; a late old support cannot overwrite it.
The replacement operation belongs only to `RoutedReadRoute`; publication work
has no replacement boundary and remains for the immutable routed-publication
tasks.

Reactive materialization now recognizes one lineage-preserving routed
replacement with equal filter arity and moves its retained demand entry to the
new selection. The account contributor is stable across current-account
revisions, allowing an author change to retain its one logical Route while it
uses fresh contributor membership and the new filter.

`reactive_author_replacement_keeps_one_complete_route_and_ignores_old_support`
selects Alice, then Bob, through a current-account author template and a real
Routing owner. It proves both sources reference the same Route identity, the
Route revision advances to complete Bob support without a zero-source snapshot,
and Bob support is present before Alice support disappears. An accepted event
for the retired Alice support produces no reactive Route revision or source
change.

Commands:

```sh
tools/cargow fmt --all -- --check
git diff --check
tools/cargow test -p fava-router-hints --locked
tools/cargow test -p fava-subscriptions --test retained --locked
tools/cargow test -p fava --locked
tools/bazelw test //crates/fava-router-hints:routed_reads //crates/fava-subscriptions:retained //crates/fava:tests
openspec validate complete-architecture-contracts --strict
```

Result: all commands exited 0. The routed-read fixture has five scenarios; the
25 retained-subscription tests, 17 Fava tests and its public doctest passed.
All three focused Bazel targets and strict OpenSpec validation passed.

## 5.7 Retained Route inspection — 2026-09-06

`SubscriptionSource` retains the `Arc<dyn RoutedReadRoute>` that already owns
each routed selection's semantic work. Its accessor clones that retained Arc;
it never asks Routing to construct a new Route. Explicit sources retain no
Route. The read-work replacement path keeps the Arc while advancing its
complete Route revision.

The shared-support fixture now reads a routed source twice and verifies pointer
identity both times and across an equivalent second raw handle; it also proves
the explicit app source has no Route. The reactive author replacement fixture
proves a materialized routed source still exposes the same Route Arc after its
support work changes from Alice to Bob.

Commands:

```sh
tools/cargow fmt --all -- --check
tools/cargow test -p fava-router-hints --locked
tools/bazelw test //crates/fava-router-hints:routed_reads
```

Result: all commands exited 0. All six routed-read scenarios passed in Cargo
and Bazel.
