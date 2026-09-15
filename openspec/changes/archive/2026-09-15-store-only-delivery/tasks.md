## 1. fava-relay: replies-only REQs for every caller

- [x] 1.1 Make `relay.req(filters)` return the replies-only handle (`ReqReply { Eose, Closed }`) for all callers and delete the event-yielding `ReqItem` variant; verify no `ReqItem::Event` consumer remains outside fava-subscriptions' no-op branch (grep + compile).
- [x] 1.2 Delete `Shared::deliver` and its per-reader filter matching; make `run_pipeline` forward every wire event to the cache with transport context attached (relay occurrence, the REQ's filters, search provenance) and no processing decisions of its own — remove wire-level validity and filter gating from the relay tier; verify with a test that EOSE is yielded only after every preceding event has been forwarded (cache receives A, B before the REQ yields EOSE), including events the cache discards.
- [x] 1.3 Delete kept-events (`KEPT_EVENTS`), joiner replay, `Reader::replaying`/`held` and any `seen_on` path; verify a joiner REQ on same filters yields EOSE and its consumer reads previously sent events from the store.
- [x] 1.4 Delete the `CacheOwner::Injected` variant; make `Context::accept` require a store-backed cache; verify the crate compiles with no `EventAcceptor` escape hatch and no store reads (grep `seen_on`, `fava_events` read APIs in fava-relay → none).

## 2. fava-events: ingest decisions and search provenance

- [x] 2.1 Take over ingest processing the relay no longer performs (validity, REQ-filter matching against attached transport context, dedup, supersession), coordinated with the pending `event-ingest-matching` change; verify a forwarded event the relay sent outside its REQ's filters is decided by the cache, per the cache's own rules.
- [x] 2.2 Record search provenance (relay + NIP-50 text) beside relay occurrences when a forwarded event carries it, dropped when the event is dropped; verify with a store test that two searches of different text on one relay produce two distinct provenance sets.
- [x] 2.3 Add the search's live view over a provenance set (no local text matching); verify a test forwards a result whose content lacks the search text and the search view still yields it.

## 3. Consumer migration

- [x] 3.1 Migrate `fava/src/lib.rs:564` and every other `relay.req()` event reader in tests/tools/examples to cache reads or replies-only REQs; verify the full test suite compiles and passes (`just` recipes per repo convention).
- [x] 3.2 Migrate bdd/e2e harnesses that assert on REQ event streams to assert on the store or on subscriptions; verify the e2e suite passes.

## 4. Spec conformance

- [x] 4.1 Write conformance tests for each delta scenario in `specs/relay-access/spec.md` (events-then-EOSE store guarantee, closed-with-message, auth re-send, drop-and-return, reading-what-a-relay-already-sent, relay-ranks-its-own-results); verify every scenario name maps to a passing test.

## 5. Coordination with pending changes

- [x] 5.1 Revise `relay-subscription-sharing` before either change applies: drop its per-subscription-delivery, kept-events, and joiner-replay sections; keep sharing-by-reference, pending debounce, never-replace-sent-REQ, and stale-reply dropping as prerequisites of this change; verify both changes' proposals cross-reference the split and `openspec validate` passes for both.
- [x] 5.2 Confirm `store-only-delivery` and `subscription-relay-status` compose: the per-relay status in `subscription-relay-status` still derives truthfully when REQs are replies-only (statuses read connected + EOSE/Closed, no event assumptions); verify `subscription-relay-status`'s conformance tests pass after this change lands.
- [x] 5.3 Confirm the ingest-decision handoff with the pending `event-ingest-matching` change: the cache-side processing rules (validity, matching, dedup, supersession) live there, not in this change's specs; verify neither spec mandates relay-tier processing after both land.