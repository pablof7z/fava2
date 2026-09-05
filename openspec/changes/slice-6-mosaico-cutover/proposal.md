## Why

Fava2's owner crates are executable through Slice 5: Accounts, Events, Subscriptions, Publications and Relays each serialize their own truth, `fava-simple-groups` holds NIP-29, and 83 tests pass under both Cargo and Bazel. Mosaico still runs the old engine shape. A grep of the Mosaico worktree on 2026-09-05 finds `AppRelayRouter` (8), `indexerRelay`/`indexer_relay` (42), `Observation` (49), `SubEffect` (48), `ObservedViews` (29), `RowTransition` (26), `SubscriptionQuery` (19), `RecentRows` (15), `observe_sync` (5), `all_terminal` (3) and `.settled(` (3) still present. Slice 6 is the last slice, and the actual Mosaico binary — not a Fava-only example — is the MVP's acceptance boundary.

## What Changes

- **BREAKING** Mosaico configuration owns one singular `relay` used for groups, profiles, reads and publications. The `relays` collection and the `indexerRelay` field are removed, `mosaico setup --relay` rewrites existing configuration once, and runtime parsing accepts only the new field with no fallback key.
- Every old-Fava package leaves Mosaico's dependency graph and no absolute path dependency is committed. Mosaico continues to consume Fava2 through the relative `path = "../fava2/crates/*"` entries. Pinning one Fava2 revision through a single dependency source is a deliberately deferred obligation of this slice, not a satisfied one: Fava2 has no git remote, so there is nothing to pin against.
- The daemon assembles one Fava: Events over `MemoryEventStore`, Publications over `fava-publications-redb`, several attached local signers, and the always-decline authentication policy. No Router is assembled.
- `FavaHost` becomes lifecycle and assembly glue only. Retained Fava2 `Subscription` handles replace `Observation`, `observe_sync`, the `SubscriptionQuery`/`SubEffect` translation and the `ObservedViews`/`RowTransition`/`RecentRows` mirror. Product readers and the demux worker reread each handle's complete current snapshot; the demux uses Mosaico's existing durable arrival and inbox claims for one-time local effects and never becomes a second owner of relay truth.
- Every publication selects its exact session or backend account with `with_account` and returns after durable acceptance. Acknowledgement RPCs await the fixed Publication's `is_terminal()` level and report success only from `all_destinations_accepted()` or an exact `DeliveryState::Accepted`. BUD-11 upload authorization uses direct signing and touches Publications not at all.
- The daemon observes `PublicationsCondition` as a level and exits with the exact storage error when it becomes `Failed`. A Publication waiter reads the owner condition before terminality so storage failure cannot leave an RPC waiting forever.
- NIP-29 query and building semantics move to `fava-simple-groups`; Mosaico keeps its profile, status, chat, reaction, attachment and lifecycle codecs.
- **BREAKING** The bridge modules, router and indexer configuration, the special kind-9007 subgroup builder path, the terminal-receipt helpers and every test whose only purpose was the retired API are deleted in the same change that replaces them.
- `daemon reset-state` containment includes the new `publications.redb` while preserving any separately archived legacy store.

## Capabilities

### New Capabilities

- `singular-relay-configuration`: One configured relay owns groups, profiles, reads and publications; the plural and indexer fields, and any implicit relay path, are gone.
- `fava2-engine-assembly`: The daemon's single Fava assembly, its declared dependency source, its absent Router, and the state files it contains.
- `retained-host-observation`: `FavaHost` as glue over retained `Subscription` handles whose complete current snapshot is the only read shape, with no relay-derived mirror and no second owner of relay truth.
- `durable-publication-acknowledgement`: Account-selected publication that returns after durable acceptance and reports success only from exact acceptance, with direct signing kept outside Publications.
- `publications-failure-termination`: Observing the owner condition as a level, ending the daemon on `Failed`, and recovering by reconstruction rather than in-place retry.

### Modified Capabilities

None. The Slice 1 capabilities (`event-store`, `accepted-events`, `retained-subscriptions`) describe Fava2 owner behavior that this slice consumes without changing.

## Impact

- **This change plans work in a second repository.** The planning artifacts live in `/Users/pablofernandez/Work/fava2/openspec`, whose `allowedEditRoots` is the Fava2 repo, but the implementation edits `/Users/pablofernandez/Work/mosaico`. Applying it requires operating in the Mosaico worktree; only the pinned-revision and source-gate obligations land in Fava2.
- **The cutover is already in progress and uncommitted.** As of 2026-09-05 the Mosaico worktree at `e397bbc0` carries roughly 200 modified or deleted files, including a `Cargo.toml` already repointed at `../fava2/crates/*`. This change describes the whole slice; applying it must reconcile with that work rather than restart it.
- Affects Mosaico configuration parsing and `mosaico setup`, `FavaHost`, the daemon server and its demux worker, channel and group RPCs, attachment authorization, `daemon reset-state`, and the Mosaico architecture documents.
- Removes the old-Fava crate graph, the app-relay Router, the separate profile indexer path and the observation bridge from Mosaico's dependency and module surface.
- Fava2 has no git remote. The decision recorded on 2026-09-05 is to keep the relative development path and carry the pinning obligation forward rather than publish, vendor or release Fava2 in this slice. Every other gate must pass; this one is reported as unmet.

## Scope and Exclusions

This slice ends at one Mosaico daemon running on one configured, unauthenticated NIP-29 relay with several concurrent local session keys. It does not add Routing, multi-relay product paths, successful NIP-42 authentication, durable Events, event eviction or garbage collection, a fallible `EventStore` recovery transition, legacy `fava.redb` migration, publishing or vendoring Fava2 for a pinned dependency source, or any dual-engine, shadow-observation or compatibility path. Reconciling the Slice 2–5 evidence record is separate work and is not part of this change.

## Migration and Rollback

This is a clean cut, not a live dual-engine migration. `state.db` needs no relay-data migration: schema 25 already excludes relay-derived rows and retains the host-local sessions, routes, inbox, claims, arrival sequence and attachment bindings Mosaico still owns. Existing configuration must be rewritten once by `mosaico setup --relay` before the new daemon starts. Fava2 opens a new `publications.redb` and never opens, imports or rewrites the old `fava.redb`; a deployment must settle or deliberately abandon legacy publication obligations before cutover. Before Fava2 accepts its first Publication, rollback is restoring the old binary, old configuration and archived old store. After acceptance no automated downgrade is claimed: the old binary cannot see Fava2's durable obligations, and delivery quiescence without a closed destination-set fact is not terminality. Keep the old store and exact old binary until the acceptance run and one restart cycle pass, then archive them deliberately.

## Acceptance Evidence

Completion requires `cargo check --locked --all-targets`, `just fmt-check`, `just lint`, `just loc-check`, `just test-unit`, `just test-hermetic-integration`, `just test-local-relay`, `just test-local-nip29` and `just test-behavior-contracts` to pass in Mosaico against the Fava2 revision named in the evidence record. A daemon fixture must inject Publications failure and observe explicit daemon termination rather than an RPC hang or an in-place retry. A source gate must reject legacy Fava packages, absolute path dependencies, Router and indexer types, the retired observation-bridge vocabulary, `all_terminal()` and the old `.settled(...)` receipt path. The evidence record must name the exact Fava2 revision the run was built against, must state that the single-pinned-source obligation is unmet and why, and must not claim proof for authentication, routing or durable Events.
