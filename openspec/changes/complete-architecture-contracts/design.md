## Context

See [proposal.md](proposal.md) for motivation and scope. This is a contract-completion plan over existing code, not a rewrite of the six owners.

### Source and proof baseline

Audited on 2026-09-05 at dirty HEAD `63c9396e96344d80aa4b3d9637ff3dfe20249ad2`. The dirty tree already includes changes to Accounts, Events, Subscriptions, Publications, Relays, assembly and architecture docs, plus untracked Accounts/EventStore redb and Router crates. A commit hash alone does not identify this tested tree. Reinspect before application; do not discard this work.

`pad list --json` returned `architecture`, `architecture-addendum`, `architect-system-prompt` and `fava-spec`. The requested architecture comparison uses explicit `pad read fava2/architecture` and `pad read fava2/architecture-addendum`. The latter is included as the related builder intent; prompt and older spec pads are not silently promoted into additional scope. SHA-256 of the complete CLI projections:

- architecture: `af03db70324bb81d3f2b936ebf78497989f743d7d00a42ccdedd3005eb669a56` (2,842 lines).
- architecture-addendum: `3f6357ce5313edace2f1f7694a7d4343612b1eda18612009848ebdce210af2b8` (83 lines).

The read surface did not report a document revision; these fingerprints identify the inspected content without inventing one. Paths such as `queries.md` below are the architecture concepts, also mirrored under `docs/architecture/`. Illustrative Rust spellings are not requirements by themselves.

Baseline command: `tools/cargow test --workspace --locked`, exit 0, **101 passed, zero failed**, including doc tests. Zero-test targets were not counted as behavioral proof. This run covers workspace members only. Most `examples/e2e/*/main.rs` files are illustrative and are not Cargo workspace executables; `events-lifecycle` is the included example. No new real-relay or Bazel acceptance run was performed for this audit. The root Bazel suite also omits the new redb and Router packages, so historic Cargo/Bazel parity cannot describe this tree.

`openspec list --json` reports Slice 1 at 48/48. `openspec/specs/` has no main spec files. This proposal adds six flat capability paths without adding an external consumer integration.

### Apply recheck — 2026-09-05

The first apply recheck read the full named pads again and produced the same fingerprints above. `git rev-parse HEAD` remained `63c9396e96344d80aa4b3d9637ff3dfe20249ad2`. The dirty code and untracked crate set match the audit baseline; no implementation landed between proposal and application. The source evidence table below remains current. The fresh workspace run is recorded in [evidence.md](evidence.md); it reports 101 passed and zero failed. This recheck does not elevate the documented gaps to completed behavior.

### What exists and what remains

Paths in this table are repository-relative. Symbols and structural evidence are included so a later implementer can recheck moving line numbers.

| Pad area | Current implementation evidence | Classification and remaining work |
|---|---|---|
| Accounts | `crates/fava-accounts/src/lib.rs`: current snapshots, session payload, signer attachment, account selection, direct `sign`, availability refresh; `tests/accounts.rs` | Implemented core with passing tests. Effect progress remains incomplete: signer is synchronous and availability does not itself wake Publications in normal assembly. Preserve Accounts as the single signing boundary. |
| Events validity, occurrence and lifecycle | `crates/fava-events/src/lib.rs`: `accept`, ordered snapshot query indexes, replacement/deletion rules, expiry index, snapshot codec; memory conformance tests | Implemented and tested. Do not rebuild lifecycle semantics or another EventStore abstraction. Query indexes exist; their whole-snapshot rebuild cost is a performance observation, not evidence that indexes are absent. |
| Durable Events / Accounts sessions | `crates/fava-event-store-redb/src/lib.rs`, `crates/fava-accounts-redb/src/lib.rs`: reopen tests, immediate durability, session restore; Events `ExpiryBlocked` / `recover_expiry` and owner-boundary failure tests | Implemented in dirty/untracked work and covered by this Cargo run. Local persistence and Events docs now state the implemented explicit recovery behavior; the pad's older “unsettled” wording remains provenance, not a reason to rebuild storage. No new backend is required here. |
| Raw retained queries | `crates/fava-subscriptions/src/lib.rs`: `Registry`, candidate/reverse indexes, `Node`, `read_demand`; `tests/retained.rs` | Implemented basic matching, source-mode distinctions and lifecycle retractions. Preserve this baseline while generalizing the graph. |
| Closed reactive queries | Same file: `ValueSet`, `EventSelectionTemplate`, `evaluate_closed`, `ClosedNode`; owner `read_demand()` iterates `registry.nodes` only, not `closed_nodes` | Partial. Closed queries update local results but do not contribute nested/final relay demand. Templates lack id binding and fixed explicit relay modes. Closed invalidation reevaluates materialized selections rather than maintaining the full shared indexed dependency graph. |
| Local-first queries | Same file: `LocalFirstSubscriptions`, `LocalFirstSubscription::current`; `Contributor` has only Account/Event variants | Partial and separate. Pending matches are absent from ordinary/closed plans. The wrapper recomputes from independent current levels and does not carry accepted-match publication-id correlations. Complete the unified committed projection; remove the separate lifecycle. |
| Subscription knowledge | `SubscriptionState` has revision, Events revision and events; `ClosedSubscriptionState` adds Accounts revision, matches/bound matches/result | Missing per-selection sources, per-relay Pending/Live/Stopped, exact request coverage and retained Route exposure. Empty results currently cannot explain discovery progress. |
| NIP-29 package | `crates/fava-simple-groups/src/lib.rs`: reference codec, `saved_by`, `state_of`, tolerant state projections and management builders; package tests use a fake `RelayAuthorSource` | Pure protocol vocabulary exists and tests pass. Real assembly is incomplete: `Fava::new` calls `Subscriptions::with_accounts`, selecting `NoRelayAuthors`. Its one unchanged relay-backed reactive proof still needs building. |
| Relays / NIP-11 | `crates/fava-relays/src/lib.rs`: connections, exact request coverage, EOSE/CLOSED/OK, document load/reload, compatibility and backoff tests | Substantial implementation. Preserve wire ownership. Connect complete levels to source projections and actual relay-author demand. The existing effect interface is not proof that every platform runtime drives document loading. |
| Authentication | Relays tests cover accepted AUTH, account isolation and stale challenges; `crates/fava/src/lib.rs::complete_authentication` runs policy then Accounts signing | State-machine coverage exists. Assembly signs immediately after policy and turns signing errors into an ending; it does not retain an availability-driven wait. Real transport falsifiers and delayed-signing concurrency remain unproven. |
| Routing core | `crates/fava-routing/src/lib.rs`: immutable read-only `Route`, merged support map, destination set, ordinary/fallback choice | Partial. No publication work, target resolution/progress, Router-stamped input snapshots, atomic work replacement or public Route state. Every Router receives the merged support map. `route_for` opens support without rejecting routed queries and panics on store read failure. |
| Router implementations | `fava-router-app`, `fava-router-outbox`, `fava-router-hints`, `fava-router-fallback`; hint routed-read test | Initial read routing works. Outbox consumes accepted write relays but cannot distinguish pending, absence, known-empty or stopped discovery; publication author/recipient routing is absent. Hints currently combine constructor hints and referenced-event occurrences. Preserve justified inputs, complete work attribution. |
| Publication durability and promotion | `crates/fava-publications/src/lib.rs`, `fava-publications-redb`: durable acceptance, fixed input, owner failure, event handoff, terminality and recovery tests | Implemented baseline. Explicit delivery and failure distinctions are not new work. Preserve them through destination-ledger changes. |
| Publication routing | `acquire_routed_destination` is a manual one-relay operation; `DestinationReason` is coarse; `Fava::with_routing` attaches only to Subscriptions | Missing route retention, immutable routing description, automatic discovery consumption, complete reason union and routed recovery. Current acquisition associates destinations with an event id before a builder necessarily has one; separate destination obligation from later event-qualified delivery. |
| Owner progress and assembly | `Fava::new` bridge wakes on read demand/Publications, then manually advances signing/acceptance; it does not observe Accounts or initially drain recovered levels. `Publications::sign_one` holds its transition lock across `Accounts::sign` | Partial. Recovered waiting work can stall without an unrelated wake; slow signing serializes other publication transitions. Root assembles signals/effect executors; Publications decides its own transitions. |
| Consumer verbs | `Fava::subscribe`, `subscribe_closed`, `subscribe_projected`, `local_first_subscriptions` | Four user paths implement parts of the pad's one subscription contract. Consolidate only when the full replacement is ready; remove obsolete paths and dedicated examples/tests in that slice. |
| Builder addendum | Current crates import `nostr::EventBuilder` and manually build `Tag` rows; no Fava complete-target tagging/reply/repost contract | Missing the consumer abstraction. Dependency helpers are reusable implementation material, not evidence that Fava satisfies the complete accepted-target and preservation contract. |
| External consumer integration | None | Fava2 has no consumers. This change supplies only library contracts and does not preinstall a migration or compatibility path. |

### Explicitly later or undecided

- Saved-group kind-10009 mutation is explicitly future work in `nip29.md`. Reading exists. A complete update constructor must preserve public/private/unknown material; encrypted edits need explicit crypto inputs. No mutation API or encryption policy is invented in this change.
- Publication cancellation, retention/removal, routed destination-set closure and durable GC need new policy. Quiescence and current Route settlement cannot authorize removal. Event eviction must prove no lifecycle resurrection.
- NIP-67 pagination/auth hints, additional reactive operators, automatic rebasing, foreign-language bindings and final crate count remain deferred.
- The addendum leaves ordering preference among multiple valid occurrence hints open. This proposal specifies provenance and protocol-valid construction, not an implicit ranking. Explicit hints and a single occurrence are sufficient deterministic acceptance fixtures. A required but unavailable hint must be supplied; exact typed error spelling is an implementation detail.
- `SPEC.md` and provisional API inventories are not authority to add materializers, runtime protocol registration or every illustrative symbol.

## Implementation reconciliation — 2026-09-06

The gap table above is the 2026-09-05 audit snapshot; it is not a statement
that those gaps remain. The completed implementation is reconciled below with
the executable evidence that exercises each owner boundary. The command
transcripts and source manifest are maintained in [evidence.md](evidence.md).

| Completed contract | Production owner boundary | Executable evidence |
| --- | --- | --- |
| Retained reactive graph, source knowledge and relay-author qualification | Subscriptions owns the closed plan and complete levels; Relays supplies qualified source/document inputs through Fava assembly. | `one_handle_follows_saved_groups_to_host_state_through_fixture_transport`, `subscription_sources_map_exact_relay_read_phases`, `relay_document_key_requalifies_stored_group_state_without_polling` in `crates/fava/src/lib.rs`; `tools/cargow test -p fava --locked`. |
| Inspectable read routing | Routing retains route work, support subscriptions and per-Router contributions; explicit reads bypass it. | `explicit_read_scopes_never_invoke_a_router_but_routed_demand_does`, `outbox_route_distinguishes_no_source_pending_and_stopped_discovery`, `outbox_route_keeps_identity_through_live_absence_empty_and_late_lists` in `crates/fava/src/lib.rs`; `tools/bazelw test //crates/fava:tests //crates/fava-router-hints:routed_reads`. |
| Routed publication delivery | Publications owns immutable input, durable destination/reason acquisition and event-qualified delivery; Routing remains discovery-only. | `routed_publication_stages_app_and_outbox_destinations_then_delivers_late_recipient` in `crates/fava/src/lib.rs`; `route_acquires_reasons_before_acceptance_and_keeps_one_delivery_per_relay`, `recovery_rebuilds_routes_without_losing_acquired_or_completed_delivery`, and `failed_route_acquisition_never_exposes_an_unconfirmed_send` in `crates/fava-publications/src/lib.rs`. |
| Owner-driven signing and NIP-42 | Publications and Relays qualify current async completions; Accounts remains the signing primitive. | `recovered_unsigned_publication_resumes_on_its_exact_signer_attachment`; Fava authentication tests; Relays tests `accepted_authentication_recreates_the_exact_waiting_read_and_send`, `accepted_alice_connection_never_carries_bobs_event`, and `reset_rejects_a_stale_authentication_answer_and_ok`. |
| Typed event construction | `fava-publications` extends the ordinary builder; protocol packages contribute tags through that boundary. | `tag_value_preserves_raw_rows_and_adds_complete_typed_references`, `reply_builds_marked_nip10_root_and_parent_rows`, `reply_to_comment_carries_root_scope_and_names_the_exact_parent`, `reply_to_addressable_target_names_root_scope_and_exact_version_parent`, `repost_uses_pinned_kind_body_references_and_protected_content`, and `tagged_builder_remains_the_exact_durable_publication_input` in `crates/fava-publications/src/lib.rs`. |
| Explicit expiry recovery | Events owns the scheduled expiry transition and exposes `ExpiryBlocked` until an explicit owner recovery. | `expiry_failure_blocks_without_retry_until_explicit_recovery` in `crates/fava-events/src/lib.rs`; `tools/cargow test -p fava-events --locked`. |

The deferred policies in the preceding section remain deferred: routed-work
closure, cancellation, retention/GC, event eviction, NIP-67 pagination and
auth hints, additional query operators, automatic rebasing, foreign-language
bindings and a final crate layout. External consumer integration remains out of scope.

## Goals / Non-Goals

**Goals:** Close the behavior gaps through the existing owners; make each result independently reviewable; require proof through supported assembly; keep source revisions and exact identities visible where they explain current work.

**Non-Goals:** A root scheduler owning domain transitions, an app-side query coordinator, a second relay document cache, a runtime protocol registry, speculative query features or a compatibility facade. The current persistence contract remains intact except the publication ledger must encode complete acquired reasons and unsigned destinations.

## Decisions

### Complete the Subscriptions graph before Routing progress

Extend the retained graph to represent closed input nodes, materialized selections, typed bindings and exact contributors in the same owner as ordinary raw queries. One subscription revision commits matches, pending correlations, sources and semantic demand before signalling. Reuse candidate/reverse indexes and bounded-change fallback; add dependency edges for nested values rather than opening app-visible intermediate subscriptions.

This preserves finite synchronous opening and one lifecycle. Keeping the existing local-only `ClosedNode` evaluator as a second acquisition engine would duplicate demand and source rules. Protocol projections remain pure final-result computations; they do not generate demand. Public generic types and trait spellings can be selected to preserve type checking without committing to the pad's pseudocode.

### Source knowledge is derived from Relays, not another wire machine

Expose read-only Relays levels and wake signals to Subscriptions through a narrow typed dependency. Map exact immutable coverage to semantic selections and retain the exact existing Route on routed sources. Relay-author predicates also derive document demand; wire the actual owner instead of the current `NoRelayAuthors` default. Platform HTTP/WebSocket effects return qualified results to Relays.

Do not store EOSE in Events or make Routing listen to socket messages. That would create competing knowledge and make stopped-versus-absent semantics unverifiable. Source state remains generic beside protocol results, never a substitute for bound projection inputs.

### Routing owns complete work revisions and typed target contributions

Expand read-only routing into one work model for mutable read descriptions and immutable publication descriptions. Assign stable Router identities at assembly. Validate support queries before opening, retain each Router's exact query map, and publish complete target/progress/reason snapshots. Acquire new contributor identities before committing a replacement revision and release obsolete ones afterward. Return a typed support/open failure without panic or fabricated empty results; exact error representation remains local.

A merged destination set can still be derived for demand, but cannot be authoritative: it loses why a target selected nothing and which input established absence. Routers remain pure. All discovery, including outbox and occurrence reads, uses ordinary explicit subscriptions.

### Publications owns discovery consumption and the durable ledger

Fix or losslessly derive the immutable publication description from persisted accepted input and author. Retain its ordinary Route through a narrow public relationship. On every relevant Route wake, read its complete revision and atomically union destinations/reasons. Represent acquired destinations independently of an event id until signing and Events acceptance supply the one immutable event; do not insert a sentinel event id into a delivery record.

Keep event-qualified delivery answers separate from acquisition. Rebuilt Routes can add obligations after restart but never remove acquired ones. Preserve the existing post-acceptance failure contract. This avoids both a root routing policy loop and per-Router delivery paths. The current manual destination operation is replaced by owner-local consumption, not kept as an alternate policy door.

### Owners launch effects outside their transition locks

Publications observes Accounts and its retained dependencies, reads initial recovered levels, commits effect intent, then requests signing outside its local transition. Completion returns with the expected publication/phase identity. Relays does the equivalent for policy/signing occasions, waiting on the exact account's availability where necessary. Accounts remains the single primitive for obtaining signatures.

Assembly wires dependencies and effect executors; it does not decide when a Publication changes phase. Leaving `advance_signing` calls in a root bridge tied to unrelated demand signals would preserve the observed stall. Blocking a transition while a signer runs would preserve cross-account serialization even if wrapped in an async task. Add explicit lifetime teardown for observers so retained owners do not form immortal signal/task cycles.

### One builder, protocol-owned reference construction

Use a single shared ordinary builder type with one generic append operation for raw and typed rows. If the current dependency type cannot host this contract through supported extension traits, move the shared builder boundary deliberately and adapt persistence/signing once; do not expose a parallel wrapper builder. Protocol packages implement immutable reference/reply/repost construction through that primitive.

The pad defines Fava's consumer requirements. Wire conformance was checked against the primary [NIP-10](https://github.com/nostr-protocol/nips/blob/master/10.md), [NIP-18](https://github.com/nostr-protocol/nips/blob/master/18.md) and [NIP-22](https://github.com/nostr-protocol/nips/blob/master/22.md) texts on 2026-09-05. Reply fixtures cover marked note threads and carried comment root scope. Repost fixtures cover ordinary and protected bodies, exact references and required hint material. Fava's preservation and complete-target convenience are application contracts beyond those protocol minimums. Pin the fixture source revision when implementing so later NIP edits do not silently change expectations.

## Risks / Trade-offs

- **Moving dirty baseline** → Recompare pad fingerprints, source symbols and tests before applying each slice. Treat newly implemented behavior as existing work, not something to overwrite.
- **Scope spans several independently useful slices** → Deliver the ordered groups in `tasks.md`; require each replacement to delete its obsolete path and retain passing regression gates. Do not label the whole change done after only the MVP-compatible parts pass.
- **Persisted ledger shape changes** → Keep one exact current layout. This new codebase has no deployed state or consumers, so it contains no version field, migration, importer, fallback decoder or conversion path.
- **Pad and dirty docs disagree about expiry recovery** → Record the exact newer implementation and its tests without silently upgrading it to an approved architecture decision. Preserve it and report remaining fault-injection proof. No backend rewrite follows from stale prose.
- **A green workspace run can hide absent E2E targets** → Add actual Cargo/Bazel executable targets for the required scenarios, record nonzero scenario counts and use real fixture connections.
- **Shared builder changes ripple into signing and durable encoding** → Exercise raw preservation, signed-byte identity and reopen behavior in the same slice; do not introduce a second serialized intention type or publication path.

## Execution order

1. Reconcile the baseline and use existing lifecycle/store tests as regression gates. Add missing build targets for already-present packages.
2. Complete owner effect progress and the unified query graph. Wire source/document levels, then prove one unchanged reactive group subscription through real assembly.
3. Complete Routing snapshots/support and publication discovery/ledger recovery, with explicit-relay bypass regression checks.
4. Complete builder construction and migrate examples/callers to the one public path. Remove retired public entry points in the corresponding replacement slices.
5. Run the full architecture fixtures and strict OpenSpec validation. Reconcile local architecture documents and record pad discrepancies for review; do not mutate the pad as part of this planning workflow.

This proposal introduces no consumer integration or persisted-layout evolution policy. It validates only the current codebase's one exact durable representation.
