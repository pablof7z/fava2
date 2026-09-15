## Context

See `proposal.md` — Why. The NIP-50 feature spans three layers that must all be removed together:

1. **Entry point** — `Relay::search(text, filters)` in `fava-relay`, which builds filters with `.search(text)` and returns a `Search` handle backed by a `SearchShared`.
2. **Provenance tracking** — `SearchProvenance` (relay URL + search text pair), `Delivery.searches`, `EventRecord.searches`, `SearchRegistry`, and `SearchShared` in `fava-event-model` and `fava-events`.
3. **Persistence** — the `searches` SQLite table, `save_searches()`, SQLite `query_search()`, and the searches branch of `read_metadata()` in `fava-event-store-sqlite`.

The `nostr::Filter.search` field is an upstream representation that Fava cannot remove. Every Fava entry point that accepts a `nostr::Filter` SHALL strip `filter.search` (set it to `None`) before using the filter for matching, querying, counting, or wire encoding, so no Fava operation gives the field any semantics.

Four active OpenSpec changes reference NIP-50 constructs and must be reconciled before they are applied: `separate-relay-event-ownership`, `scoped-operations`, `relay-state-without-demand`, and `event-ingest-matching`. The first is reconciled in this planning turn. The remaining three are identified in tasks.

## Goals / Non-Goals

**Goals:**

- Remove all three layers of NIP-50 relay search from code, types, storage, tests, docs, and active specs.
- Preserve `nostr::Filter.search` as an upstream representation only — Fava cannot remove the upstream field.
- Strip `filter.search = None` at every Fava boundary that accepts a `nostr::Filter` (subscription matching, `Events::watch`/`query`/`count`, relay REQ wire encoding); the field is silently ignored at all layers. Remove `SubscribeError::Search`.
- Leave active changes' unrelated decisions intact.

**Non-Goals:**

- Adding a replacement search mechanism (local full-text index, alternative NIP, etc.).
- Migrating SQLite databases that contain a `searches` table (see Risks).
- Providing any interpretation of `filter.search` text — the field is stripped at Fava boundaries, not evaluated.

## Decisions

### 1. Remove rather than stub

Every search type, method, field, and table is deleted. No stub, deprecated variant, or compatibility alias is left. This avoids a hidden codepath that silently does nothing and misleads readers.

Alternative rejected: keep `Relay::search()` returning an empty result. That advertises NIP-50 as a supported operation and invites callers to rely on always-empty behavior.

### 2. Drop `SubscribeError::Search`; strip `filter.search` at all Fava filter boundaries

`SubscribeError::Search` was justified by "use relay search instead." With the relay search gone, there is no redirection target. Dropping the variant lets subscriptions with `filter.search` text proceed. Every Fava entry point that accepts a `nostr::Filter` — subscription matching, `Events::watch`/`query`/`count`, and relay REQ wire encoding — SHALL set `filter.search = None` before use, so the field has no semantics at any layer. The upstream `nostr::Filter.search` field cannot be removed; stripping at every Fava boundary is the only way to make it inert.

Alternative rejected: let `filter.search` text reach `Filter::match_event` for subscriptions and queries. That gives the `search` field local content-matching semantics, which is still NIP-50 support — NIP-50's filter field interpreted by the receiver. Stripping at all boundaries is the correct approach.

### 3. Strip `filter.search` at the relay wire boundary

When a `nostr::Filter` with a non-empty `search` field reaches the wire-encoding path (REQ serialization in `fava-relay/src/wire.rs`), Fava SHALL strip the `search` field before writing the JSON array. This ensures that even if a caller constructs a filter with `search` text and makes a plain REQ, Fava never forwards a NIP-50 query to a relay.

Alternative rejected: error on REQ with `search` text. An error changes observable behavior for callers that happen to include `search` in a filter used for a regular REQ, and the local matching behavior is harmless anyway.

### 4. SQLite schema: no migration

The SQLite `create` and `open` functions validate the schema. If that validation is strict (rejects extra tables), old databases with a `searches` table will fail to open after this change. No migration is provided: removing the `searches` table from existing files is the user's responsibility. The existing policy for format breaks (see `event-cache` spec: "Opening SHALL refuse a file that does not hold the store's current tables") already establishes that old layouts fail without being changed.

Implementation note: verify whether the SQLite open path rejects extra tables (strict) or tolerates them (lenient). If lenient, the change is transparent to existing databases; if strict, document the break in the migration plan and in the CHANGELOG.

### 5. Active change reconciliation order

`separate-relay-event-ownership` is reconciled in this planning turn by removing search texts from `Events::accept`, `EventStore::save`, relay-pipeline descriptions, delta-spec scenarios, and task verification steps.

`scoped-operations`, `relay-state-without-demand`, and `event-ingest-matching` carry smaller search references (one rule clause, one demand-list entry, and one "unchanged" list entry, respectively). They must be reconciled before application but are not edited in this turn.

## Risks / Trade-offs

- [Existing SQLite databases contain a `searches` table and search-provenance rows.] → Data is silently abandoned. If the SQLite open is strict, users must delete and recreate the database. Document this clearly at the call site and in release notes.
- [Four active changes reference removed constructs.] → Reconcile all four before applying any of them. `openspec validate --strict` on each affected change after reconciliation is the gate.
- [Dropping `SubscribeError::Search` silently changes subscription behavior for callers that handled it.] → Removing a variant is a compile error at the call site, so no silent breakage. Callers must update their match arms.

## Migration Plan

1. Reconcile `separate-relay-event-ownership` (done in this turn), then `scoped-operations`, `relay-state-without-demand`, and `event-ingest-matching` (tasks below).
2. Remove provenance types: `SearchProvenance`, `Delivery.searches`, `EventRecord.searches`, `with_searches` constructors from `fava-event-model`.
3. Remove `EventStore::query_search` from `fava-event-store` and its SQLite implementation; remove the `searches` table and all queries against it from `fava-event-store-sqlite`. Check whether strict schema validation makes old files unreadable; document accordingly.
4. Remove `Search`, `SearchShared`, `SearchRegistry`, `Events::search`, and the search-matching branch of event acceptance from `fava-events`. Remove `fava-events/tests/search.rs`.
5. Remove `Relay::search`, `Search` return type, and `Context::search` from `fava-relay`. Add wire-layer stripping of `filter.search` in REQ serialization.
6. Remove `SubscribeError::Search` from `fava-subscriptions`. Strip `filter.search = None` at every fava-subscriptions filter entry point. Strip `filter.search = None` in `Events::watch`, `Events::query`, and `Events::count` entry points in `fava-events`. Remove the search-rejection test.
7. Update `docs/architecture/subscriptions.md`.
8. Verify with `tools/cargow nextest run --workspace --all-targets --locked --offline`, `tools/bazelw test //:all --repository_disable_download`, and `openspec validate remove-nip50-search --strict`.
