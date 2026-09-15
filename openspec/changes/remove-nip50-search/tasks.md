## 1. Reconcile active OpenSpec changes

- [x] 1.1 Verify `separate-relay-event-ownership` no longer references NIP-50 search in any artifact. Confirm `Events::accept` and `EventStore::save` signatures carry no search texts, delta specs contain no search scenarios or search-association requirements, and tasks contain no search-association verification steps. Verify with `openspec validate separate-relay-event-ownership --strict`.
- [x] 1.2 Update `scoped-operations/specs/relay-access/spec.md`: in the MODIFIED "A REQ asks the relay only for what its open relay subscriptions do not cover" requirement, change the subset-coverage rule from "If neither has `limit` or `search`, and F and N are equal in every field except the values of exactly one set field..." to "If neither has `limit`, and F and N are equal in every field except the values of exactly one set field...". Verify with `openspec validate scoped-operations --strict`.
- [x] 1.3 Update `relay-state-without-demand/specs/relay-access/spec.md`: remove `search` from all demand-enumeration lists (e.g. "While a handle, or any REQ, search, count, send or notice stream...") and from the design.md non-goals list. Verify with `openspec validate relay-state-without-demand --strict`.
- [x] 1.4 Update `event-ingest-matching/design.md`: remove `SubscribeError::Search` from the list of unchanged items. Verify with `openspec validate event-ingest-matching --strict`.

## 2. Remove search-provenance types

- [x] 2.1 In `fava-event-model`, delete `SearchProvenance` (struct, `new`, `relay`, `text`, derives). Remove `Delivery.searches: BTreeSet<SearchProvenance>`, `Delivery::with_searches`, and `EventRecord.searches: Arc<BTreeSet<SearchProvenance>>` and its accessor. Verify `git grep -n 'SearchProvenance\|with_searches\|\.searches' -- crates/fava-event-model` is empty and `tools/cargow nextest run -p fava-event-model --locked --offline` passes.
- [x] 2.2 Remove every remaining call site that passes or reads `.searches` on `Delivery` or `EventRecord` across `fava-events`, `fava-relay`, examples, and tests. Verify `git grep -n '\.searches\b' -- crates examples` is empty.

## 3. Remove store search query

- [x] 3.1 Remove `EventStore::query_search` from `fava-event-store` and its default implementation. Verify `git grep -n 'query_search' -- crates/fava-event-store` is empty and `tools/cargow nextest run -p fava-event-store --locked --offline` passes.
- [x] 3.2 In `fava-event-store-sqlite`, remove the `searches` table from schema creation/validation, `save_searches`, the `query_search` implementation, and the searches branch (type 1) of `read_metadata`. Verify the SQLite suite passes: `tools/cargow nextest run -p fava-event-store-sqlite --locked --offline`. Confirm whether `open` rejects or tolerates a file that already contains a `searches` table; document the finding in `design.md` and in release notes if old files become unreadable.
- [x] 3.3 Verify `git grep -n 'searches\|save_searches\|query_search\|SearchProvenance' -- crates/fava-event-store crates/fava-event-store-sqlite` is empty.

## 4. Remove fava-events search machinery

- [x] 4.1 Remove `SearchShared`, `SearchRegistry`, and the `Search` view type from `fava-events`. Remove `Events::search` and the search-matching branch of event acceptance (the path that calls `SearchRegistry::matching` or `SearchRegistry::all`). Verify `git grep -n 'SearchShared\|SearchRegistry\|Events::search\b' -- crates/fava-events` is empty.
- [x] 4.2 Delete `crates/fava-events/tests/search.rs` and remove it from any test manifest. Verify `tools/cargow nextest run -p fava-events --all-targets --locked --offline` passes with no search test file.
- [x] 4.3 In `Events::watch`, `Events::query`, and `Events::count`, strip `filter.search = None` on every `Filter` before passing it to the store or subscription matching. Verify a unit test asserts that `Events::query` with `filter.search: Some("x")` returns the same results as with `filter.search: None` even when a matching event's content contains that text. Verify `tools/cargow nextest run -p fava-events --all-targets --locked --offline` passes.

## 5. Remove fava-relay search entry point and wire stripping

- [x] 5.1 Remove `Relay::search`, the `Search` return type (relay-side), and `Context::search` from `fava-relay`. Verify `git grep -n 'fn search\b\|Context::search\|relay::Search\b' -- crates/fava-relay` is empty.
- [x] 5.2 In `fava-relay/src/wire.rs` REQ serialization, strip `filter.search` (set it to `None`) before encoding each `Filter` in the outgoing array, so no Fava-originated REQ ever carries a NIP-50 search field to a relay. Verify a unit test asserts that a `Filter` with `search: Some("x")` serializes as a JSON object without a `"search"` key.
- [x] 5.3 Verify `tools/cargow nextest run -p fava-relay --all-targets --locked --offline` passes.

## 6. Remove subscription search rejection

- [x] 6.1 Remove `SubscribeError::Search` variant from `fava-subscriptions`. Remove the test that verifies search subscriptions are refused. Strip `filter.search = None` on every `Filter` before subscription filter matching. Verify a unit test asserts a subscription with `filter.search: Some("x")` matches only on non-search fields. Verify `git grep -n 'SubscribeError::Search\|search.*refused\|refused.*search' -- crates/fava-subscriptions` is empty and `tools/cargow nextest run -p fava-subscriptions --all-targets --locked --offline` passes.

## 7. Clean up callers, examples, and documentation

- [x] 7.1 Remove or migrate every example, benchmark, and integration test that calls `Relay::search`, `Events::search`, constructs a `SearchProvenance`, or handles `SubscribeError::Search`. Verify `git grep -nE 'Relay::search|Events::search|SearchProvenance|SubscribeError::Search' -- crates examples docs` is empty.
- [x] 7.2 Update `docs/architecture/subscriptions.md`: remove the NIP-50 search section. Verify the doc mentions neither `Relay::search` nor `SearchProvenance`.

## 8. Full verification

- [x] 8.1 Run `tools/cargow fmt --all -- --check` and `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings`; fix all warnings before proceeding.
- [x] 8.2 Run `tools/cargow nextest run --workspace --all-targets --locked --offline` and `tools/check-build-parity.sh`; all must pass.
- [x] 8.3 Run `tools/bazelw test //:all --nocache_test_results --repository_disable_download`; all must pass.
- [x] 8.4 Run `openspec validate remove-nip50-search --strict`; zero errors or warnings.
