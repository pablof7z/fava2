[← Top](../README.md) | [← Storage & Reactivity](../domains/storage-and-reactivity.md)

# `nmp-resolver` vs `fava2`

**Verdict:** `fava2` replaces `nmp-resolver`'s centralized, `!Send`, `RedbStore`-coupled dependency graph (2,560 LOC) with decentralized `fava-live`, `fava-observations`, `fava-subscriptions`, `fava-relay`, and `fava` — eliminating `O(D × |batch|)` linear rescans and cartesian atom explosion. Port 4 concrete fixes ([Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)).

- [Mechanism Comparison](#mechanism-comparison)
- [Verified Learnings](#verified-learnings)
- [Rejected / Superseded](#rejected--superseded)
- [Where `fava2` Wins](#where-fava2-wins)

## Mechanism Comparison

| Dimension | `nmp-resolver` (2,560 LOC) | `fava2` (`fava-live`, `fava-observations`, `fava-subscriptions`, `fava-relay`, `fava`) |
|---|---|---|
| **Graph** | Centralized `Graph` of closed `Binding`/`Selector` nodes | Decentralized `fava-live` DAG + per-operation `NestedQueries` |
| **Projection** | Closed `Selector::{Authors, Ids, Tag, AddressCoord}` | Open Rust closures (`flat_map`, `bind_first`, `subscriptions`) + named extractors |
| **Event matching** | Linear scan over every `Derived` node + hex re-parsing + full `RedbStore` re-query | Scope-partitioned inverted index (`Anchor`) + `holders` reverse map + incremental `mapped` fold |
| **Refcounting & dedup** | Cartesian singleton `ContextualAtom`s + BLAKE3 hash table | `Arc::as_ptr` + lexical `Bindings` in `fava`; set-level partial subtraction & post-EOSE folding in `fava-relay` |
| **Identity** | Embedded `Engine::identity` + `set_active_pubkey()` | Plain `Live<Option<PublicKey>>` (`Fava::current_pubkey()`) |
| **Policy inheritance** | Never inherited into `Derived.inner` | Outer settings inherit; inner chained settings override (`Config::over`) |
| **Teardown** | `!Send` `Rc<RefCell<Vec<HandleId>>>` lazy `pending_drops` | `Send + Sync` immediate RAII `Drop` (except `NestedQueries::sweep` bug below) |

## Verified Learnings

| Finding | Live `fava2` Location | Bug & Minimal Fix | Plan |
|---|---|---|---|
| **`NestedQueries::sweep` leak on cloned `LiveQuery`** | `crates/fava/src/filter.rs:388-395`; `crates/fava/src/live_query.rs:604-636` | `sweep()` only stops a nested subscription when `entry.node.strong_count() == 0`. Holding any clone of a `LiveQuery` after rebinding a `Filter` field leaks the detached nested `Subscription`, `Observation`, and relay `Req` indefinitely (and dropping the handle later never triggers `sweep()`). Track active slot leases per key inside `NestedQueries`, keeping `entry.node: Weak` only for ABA safety. | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **`Anchor::of` missing `matches_nothing()`** | `crates/fava-observations/src/routing.rs:24-53`; `crates/fava-primitives/src/filter.rs:184-189` | Checks only `generic_tags.values().any(BTreeSet::is_empty)`, omitting empty `ids`/`authors`/`kinds`. Logged-out `Filter::new().kinds(1).authors(fava.current_pubkey())` falls through to `Anchor::Kinds([1])` or `Anchor::Broad` and evaluates on every incoming event. 1-line fix: `if filter.matches_nothing()`. | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **`Subscription::requests()` hides nested requests** | `crates/fava/src/lib.rs:1044-1050`; `crates/fava/src/live_query.rs:447-451, 776-817` | `Subscription::requests()` returns only `self.owner.demand.requests()`, hiding live inner kind-3 requests when the outer filter is still empty, even though `NestedQueries::requests()` already powers `ValueSubscription::requests()`. *Recursion note ([Verification #22](../verification.md)):* `NestedQueries::request_view` (`live_query.rs:801-806`) does not recurse into `subscription.owner.nested.request_view()`; decide multi-hop depth when exposing. | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **`docs/specs/fava.md` A43 cycle claim mismatch** | `docs/specs/fava.md:954-955` (A43); `crates/fava/src/live_query.rs:224, 524-584` | A43 claims a self-referential `Filter -> LiveQuery -> Filter` cycle *"holds"*, but `NestedQueries::started` invokes `(node.start)(...)` (line 541) **before** inserting `key` into `state.started` (line 575), causing synchronous stack overflow. Correct A43 (or ask before adding a cycle guard per A39/`AGENTS.md`). | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **Hint/provenance propagation on uncached nested targets** | `crates/fava-observations/src/mapped.rs:89-93`; `crates/fava-routing/src/lib.rs:50-60` | Even after restoring `fava-router-hints` ([Plan 007](../../../../specs/007-restore-router-hints/plan.md)), `reposts.flat_map(event_ids)` targeting uncached `E` cannot look up `E` in SQLite; only the upstream event's tag hint / source relay knows where `E` lives. Defer until `fava-router-hints` lands; keep `ObservationChange` clean (`observations.md:95-101`). | Post-[Plan 007](../../../../specs/007-restore-router-hints/plan.md) |

## Rejected / Superseded

| Mechanism in `nmp-resolver` | Why Rejected in `fava2` |
|---|---|
| Closed non-closure `Selector` AST | Superseded by Rust closures (`flat_map`) + named extractors (`live-values.md:447-451` A5, `fava.md:553-614`). |
| Centralized single-engine reactive tree | Rejected for decentralized `fava-live` + narrow owners (`fava.md:85`, `794/transcript^3537-3600`). |
| Embedded `Engine::identity` / `ActivePubkey` | Replaced by ordinary `Fava::current_pubkey() -> Live<Option<PublicKey>>` (`live-values.md:182-189`). |
| `RedbStore`-coupled resolver wrapping write transactions | Split cleanly across `fava-events` -> `fava-observations` -> `fava-subscriptions` (`subscriptions.md:536`, `observations.md:16-25`). |
| Non-inheriting `Derived` demand contexts | Outer settings inherit and inner overrides (`subscriptions.md:439-444`, `fava.md:1019-1041` A38). |
| Cartesian singleton `ContextualAtom` fan-out & BLAKE3 refcounting | Superseded by set-valued `FilterSnapshot`s + `fava-relay` sharing/folding (`routing.md:213-221`, `subscriptions.md:416`). |
| Enforced `limit` on live `Derived` updates | Rejected: `limit` bounds stored backfill only (`observations.md:105-110`). |
| Special `Selector::AddressCoord` & `authenticate_as` in demand hash | Replaced by generic `LiveQuery<T>` + `bind_first` + `SubscriptionSet` (`a841ed6d`) and engine-level AUTH (`fava.md:63-67`, `subscriptions.md:534`). |

## Where `fava2` Wins

- **Inverted index + incremental fold vs `O(D × |batch|)` rescans:** `fava-observations` builds `PreparedEvent` once, routes via `Anchor` posting lists, bypasses matching via `holders` on replacements/deletions, and folds incrementally (`mapped.rs`, 51 s -> 6.8 s on 1M tags).
- **Zero cartesian atom explosion:** Two 100-item bound fields produced 10,000 JSON+BLAKE3 `ContextualAtom`s in `nmp-resolver`; `fava2` keeps compact set-valued `FilterSnapshot`s end to end with partial-overlap subtraction and post-EOSE folding at `fava-relay` *(note: existing reverse-order superset covering in `cover.rs:117-137` is flagged for reconciliation against the 2026-12-01 ruling in [Decisions §B.1](../decisions.md#b-spec--policy-decisions))*.
- **`Send + Sync` immediate teardown:** No `Rc<RefCell>` `!Send` restriction or `poll_pending_drops()`.
- **Arbitrary typed reactivity:** Every `Filter` field is live; `flat_map`, `without`, `intersect`, `union`, `intersect_by`, `bind_first`, `subscriptions`, and `sorted(By)` compose without core grammar changes, with flattened `fava-live` dependency graphs preventing exponential diamond recomputes.
