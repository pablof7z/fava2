## Context

At `ef6e1f5`, `fava-relay` runs two delivery paths beside the store: `Shared::deliver` pushes every accepted event to readers whose filters match, and REQ joiners replay from `seen_on` (store read) — pending `relay-subscription-sharing` replaces the replay with per-subscription "kept events" but keeps direct delivery for event-taking readers. No production consumer uses the direct path: fava-subscriptions ignores `ReqItem::Event` (subscriptions.rs:985) and Outbox never reads its lookups (fava-router-outbox lib.rs:113-114); the remaining readers are tests, tools, and examples. `CacheOwner::Injected` (context.rs:75) lets the relay run with no store at all.

See proposal.md for the directive: there are no direct consumers; every event flows through fava-events.

## Goals / Non-Goals

**Goals:**
- One delivery path: relay → event cache → consumer. The relay tier transports and forwards; it never distributes and never decides what is stored or visible.
- The event cache owns every processing decision (validity, matching, dedup, storage) — the relay attaches transport context and nothing more.
- EOSE stays truthful: a REQ reports EOSE only after every prior event from that relay has been forwarded.
- Search keeps the relay's ranking — results a local text match would not select must still be deliverable, which forces a provenance key since watches cannot identify them.

**Non-Goals:**
- REQ sharing, debouncing, never-replacing a sent REQ, stale-reply dropping — owned by `relay-subscription-sharing`; this change consumes them.
- Subscription behavior (`event-subscriptions` spec) — already store-first; unchanged.
- Count, send, notice, NIP-11 — unchanged.

## Decisions

### 1. One replies-only REQ type for every caller
`relay.req(filters)` returns the replies-only handle (`ReqReply { Eose, Closed }`) that `relay-subscription-sharing` introduces for fava-subscriptions and Outbox. All callers use it. The event-taking `ReqItem` variant is deleted, not deprecated: no production consumer exists, and a deprecated path keeps `deliver` alive. *Alternative rejected*: keeping `req()` for events and adding `req_replies()` — two public paths with one unused contradicts the change's premise.

### 2. Delete the relay's distribution machinery; joiners read the cache
`Shared::deliver`, per-subscription delivery, kept events (`KEPT_EVENTS`), `seen_on`, and the `replaying`/`held` buffering are deleted. fava-relay never reads the store — it forwards on accept and yields EOSE/Closed only. A late consumer's backfill comes from the subscription layer's cache backfill (store-first, observe-second), which already exists. *Consequence:* this supersedes those sections of `relay-subscription-sharing`; that change must be revised before either is applied.

### 3. The relay forwards, the cache decides
The pipeline forwards every wire event with transport context attached — relay occurrence, the REQ's filters, and search provenance (relay + text) — and makes **no** processing decisions: no signature gating, no filter matching, no dedup. The event cache decides what to store, drop, or make visible, using the attached filters when it wants the REQ's context; its rules are owned by the pending `event-ingest-matching` change. *Why the filters ride along:* a cache that wants to reject events a relay sent outside its REQ needs the REQ's filters — but the decision stays the cache's. *Alternative rejected:* the relay validating against wire filters before forwarding — it re-introduces a processing decision in the wrong layer and re-couples the relay to matching semantics.

### 4. A store is required: `Injected` is deleted
`CacheOwner` keeps only the store-backed variant; `Context::accept` always hands events to an `Events` cache. The no-store `Injected` configuration existed to keep direct delivery meaningful without a store — with no direct delivery, a relay without a store would receive events and drop them on the floor. *Alternative rejected:* keeping `Injected` as a firehose sink — it would silently discard every event it is given.

### 5. Search delivery by provenance, not by content matching
On forward, the pipeline attaches the provenance "this event answered a NIP-50 search for `text` on relay R"; `fava-events` records it per event. A search returns a live value over the recorded set for `(R, text)` — no local text matching. This keeps the existing guarantee that relay-ranked results a local match would not select are still delivered, while every delivered event still came from the cache. *Alternative rejected:* keeping search streams direct — a direct consumer path, rejected by the directive. *Alternative rejected:* storing search results with a synthetic marker in the event — mutates stored data for transport reasons.

### 6. EOSE ordering moves from "offered before yielded" to "forwarded before EOSE"
Same guarantee, one layer down: the pipeline forwards an event before the REQ's EOSE is yielded, so cache watchers see each event no later than the EOSE. Cache-side idempotency (its decision) makes relay re-sends after reconnect harmless — no seen-set revival is needed at the REQ level.

## Risks / Trade-offs

- [Test/example churn: `fava/src/lib.rs:564` and other `relay.req()` event readers must migrate to cache reads] → mechanical migration, one task dedicated to it; conformance tests in tasks 4.x pin the new behavior.
- [Two pending changes now overlap (`relay-subscription-sharing` keeps per-subscription delivery and kept events)] → explicit revision task (5.1) must land before either applies; both proposals cross-reference each other.
- [Search provenance grows with distinct (relay, text) pairs] → bounded like relay occurrences today; provenance lives beside occurrences in the store's per-event bookkeeping, dropped when the event is dropped.
- [Deleting `deliver` removes the relay's only fan-out; a future consumer that wants per-relay streams reads the store's per-relay occurrence data instead] → occurrence queries already exist in fava-events; if a need appears, it becomes a store feature, not a relay one.