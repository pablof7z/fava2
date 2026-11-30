[← Top](../README.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Storage & Reactivity

**Verdict:** `fava2` replaces `nmp-store` (19,750 LOC, 26 `redb` tables), `nmp-grammar` (3,191 LOC, 6-domain catch-all), and `nmp-resolver` (2,560 LOC, `!Send` linear-scan graph) with ~6× smaller pluggable storage crates, native `Event { sig: Option<Signature> }`, and decentralized `fava-live` + inverted-index `fava-observations`. Actionable fixes land in [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) and [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) (plus atomic JSON writes in [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) and hint/builder items in [Plan 007](../../../../specs/007-restore-router-hints/plan.md) / [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md)).

- [Crates in This Domain](#crates-in-this-domain)
- [Actionable Plans](#actionable-plans)
- [Owner Decisions](#owner-decisions)
- [Permanently Rejected Patterns](#permanently-rejected-patterns)

## Crates in This Domain

| NMP Crate | `fava2` Counterpart(s) | Key Takeaways | Drill-Down |
|---|---|---|---|
| **`nmp-store`** | `fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, `fava-publications-store-json`, `fava-publications-store-memory` | Atomic `JsonPublicationStore::save` (`008`); SQLite `event_tags` `created_at` PK + `(pubkey, created_at)` index, batched `latest()`, memory LRU replaceable dedup, `versions()` `.identifier()`, `deletion_targets` `a`-tag normalization, SQLite operational hygiene & cold NIP-40 expiry (`010`). | [crates/nmp-store.md](../crates/nmp-store.md) |
| **`nmp-grammar`** *(+ deleted `nmp-event-edit`)* | `fava-primitives`, `fava-event-builder`, `fava-nip19`, `fava-nip51` | Confirmed tag/JSON edit plans never lived here (`da0fd435`). Relay hints, `content!` `npub`/`nprofile` drift, and monotonic `created_at` floor go to Owner Decisions; `OK false "duplicate:"` unilateral rewrite rejected. | [crates/nmp-grammar.md](../crates/nmp-grammar.md) |
| **`nmp-resolver`** | `fava-live`, `fava-observations`, `fava-subscriptions`, `fava-relay`, `fava` | Fix `NestedQueries::sweep` leak on cloned `LiveQuery`, `Anchor::of` `matches_nothing()`, `Subscription::requests()` nested visibility, and `fava.md` A43 cycle claim (`009`). | [crates/nmp-resolver.md](../crates/nmp-resolver.md) |

## Actionable Plans

| Plan | Items Originating Here |
|---|---|
| **[Plan 009 — `fava` Reactivity & Facade Hygiene](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)** | `NestedQueries::sweep` active-slot lease fix (`fava`); 1-line `Anchor::of` `matches_nothing()` fix (`fava-observations`); expose nested requests on `Subscription::requests()` (`fava`); reconcile `docs/specs/fava.md` A43 cycle claim (`fava`). |
| **[Plan 010 — Event Store Indexes & Consistency](../../../../specs/010-event-store-indexes-and-consistency/plan.md)** | `event_tags` `(name, value, created_at, event_seq)` PK + `events(pubkey, created_at)` index; batch `latest()` queries; `fava-event-store-memory` LRU coordinate dedup; `EventStore::versions` `.identifier()` filter; `fava-events::deletion_targets` `a`-tag normalization & kind filter; `PRAGMA busy_timeout`, `records::remove` by `event_seq`, `RelayUrl` parse memoization, cold NIP-40 `expires_at` partial index, bounded `deleted_ids` with in-memory negative fast-path, stale README cleanup. |
| **[Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) & [Plan 007](../../../../specs/007-restore-router-hints/plan.md)** | Atomic temp-file + rename in `fava-publications-store-json::save` (`008`); `fava-router-hints` foundation for future nested-query provenance (`007`). |

## Owner Decisions

- **`fava-event-builder` automatic relay hints (A11) & `content!` `npub`/`nprofile` (A15 vs `nip19.md` A8)** → [Decisions §B.5](../decisions.md#b-spec--policy-decisions)
- **Monotonic `created_at` floor for replaceable/addressable drafts (A5)** → [Decisions §B.4](../decisions.md#b-spec--policy-decisions)
- **`OK false` prefix policy** → [Decisions §B.2](../decisions.md#b-spec--policy-decisions)

## Permanently Rejected Patterns

- Monolithic 26-table `redb` store, hand-rolled 64-shard LSM postings & binary event arena (3,274 LOC), inode sidecar locking (857 LOC), 18 fault-injection hooks, `SCHEMA_VERSION` refusal machinery, durable coverage intervals & claim-based `gc()`, 2,745-LOC semantic-edit tables, provisional kind-5 suppression stash, `seen_at` / `EventCursor`, `VerifiedSignature` store type, NIP-50 `search`, hard-deleting replaced rows.
- Closed `Binding`/`Selector`/`ConcreteFilter`/`DescriptorHash` AST, cartesian singleton `ContextualAtom` fan-out, `!Send` `Rc<RefCell>` lazy `pending_drops`, embedded `ActivePubkey` identity register, sentinel zero-signatures, `nostr` crate dependency, `fava-publications-store-memory` terminal eviction (false positive; README explicitly doctests retention).
