> Reconciled with `separate-relay-event-ownership`: its `Delivery`, generic-error,
> relay `Cache`, and `EventAcceptor` shapes are superseded. Completed implementation
> history below remains evidence; unfinished benchmarks and cleanup run against the
> non-generic `Events::accept(events, source)` API and verify every attributable copy.

## Why

The performance that matters most is multiplexing. The user: "The main performance measure im interested in is the multiplexing of incoming events from different su subscriptions to different observers", "meaning, how events coming from subscription1 are multiplexed to all relevant observers" (Sep 14). Events arrive on many relay REQs, often the same event from several relays. Each should be verified once, matched, and delivered to many subscriptions and their observers. Fan-in, fan-out, per-observer latency and isolation under load are the headline numbers; store speed and single-filter matching are secondary.

`save-before-delivery` gives the store `has_event_id` and a `save` that says whether each event is held afterwards, with the rules inside the store. `fava-events` keeps no snapshot, rules or lock: a copy of a held event goes to the store and is delivered nowhere, and a new event is verified, saved, and delivered if held. It leaves the multiplexing work to this change (its non-goals). After it, at `ef6e1f5` for the code it does not rewrite:
- Delivering an event checks every watch's filters: O(W·F) per event (`crates/fava-events/src/lib.rs:872-895`, `:1037-1050`).
- It accepts one event per call, so a relay burst makes one save and one delivery per event.
- A watch queues each change until drained, with no bound (`:813-817`, `:915-916`).

The subscription side:
- `Core::sync` rebuilds its overlay on every wake, O(R log R + U) (`crates/fava-subscriptions/src/lib.rs:521-571`, `:647-694`), materializes every live set (`:81-100`), and clones all results on every read (`:573-581`).
- Every `sync` appends to every reader's queue with no bound (`:463`, `:567-568`), so a reader that stops reading keeps every change in memory.
- Identical subscriptions each build their own watch, `Core` and network task (`:367-435`).
- Each subscription's REQ forwarding task wakes its network loop for every event (`:919-920`), and the loop ignores it (`:985`).
- A refilter queries the whole new filters, and with a `limit` it can remove matches that growing a live set must keep.
- `sync` applies a changed request when results are read (`:524-536`), but relay replies are reset only when the network loop's next pass reopens REQs (`:945-966`). Until then `Results::relays` shows the previous request's EOSE beside the new request's matches, so an app waiting on that level stops early; `examples/e2e/relay-query-routing-explorer/src/main.rs:304-335` works around it. A reader created after a relay answered never yields that EOSE (`crates/fava-subscriptions/src/lib.rs:583-592`).

The facade lets app code forge sources. `Fava::accept(event, Option<RelayUrl>)` (`crates/fava/src/lib.rs:187-193`) and `Fava::events()` (`:175`) record relays that never sent an event, as `events-lifecycle` does (`examples/e2e/events-lifecycle/src/main.rs:102`, `:112`, `:130`, `:145`, `:166`), and RelayHints routes to them (`crates/fava-router-hints/src/lib.rs:72-77`).

Relay-side problems found by the same research (a second matcher over every REQ reader, unread lookup channels, a joiner replay that loses search results) belong to `relay-subscription-sharing`.

## What Changes

- **BREAKING** `Events::accept(&[Delivery]) -> Vec<Result<(), AcceptError<S::Error>>>` replaces `save-before-delivery`'s one-event `accept(event, source)`. It runs that change's accept path for a whole batch with one `save`, and delivers each held new event after it. Relays pass at most `MAX_BATCH = 64` events per call, so a batch's first event is never held behind a long burst.
- **Indexed matcher** in place of checking every watch: filters equal but for `limit`, `since` and `until` share one entry, filed under one anchor field, and candidates are checked once with nostr's `Filter::match_event` and a tag set built once per event.
- **BREAKING** watches keep what they hold. `Watch::current()` returns an `imbl::OrdMap<EventId, EventRecord>`, and `Watch::drain()` returns `Drained { changes, current }` from one acquisition of the watch's lock. A watch's queue is net per event since its last drain. A watch's records keep the sources they had when reported.
- `Watch::refilter` queries only the values a set field gained, keeping `limit`, and removes only held events the new filters no longer match. A refilter that only narrows makes no store query.
- **Pending:** how a watch removes events that are replaced, deleted or expired is still being decided with the user, so this change does not yet specify it (design decision 3).
- **BREAKING** the acceptor relays call: `fava-relay`'s `EventAcceptor` becomes `accept(&[Delivery]) -> Vec<EventAcceptance>`, implemented for `Events` in `context.rs`, and the relay pipeline passes the events queued on a subscription in one call.
- **Subscriptions:**
  - a changed request is refiltered, numbered and its relay replies reset in one hold of the `Core` lock;
  - relay replies follow the applied request: a request number checked where replies are stored, and a token per REQ;
  - a reader created after a relay answered starts with that reply; a reader keeps at most one unread item per event, in a slab queue;
  - `sync` applies only what changed; **BREAKING** `Results::events` becomes `imbl::OrdMap` (7.0.2);
  - identical subscriptions share one `Core`, found by a private `RequestKey`; `fava-live` gains `Live::ptr_eq`;
  - subscriptions and Outbox's lookups open replies-only REQs through `relay-subscription-sharing`'s API.
- **BREAKING** the facade:
  - `Fava::accept(event) -> Result<(), AcceptError<S::Error>>` takes no source and records `Source::Local`;
  - `Fava::events()` is removed; `Fava::watch`, `Fava::query` and `Fava::count` call the `Events` methods of the same names;
  - Outbox watches through `fava.watch`; RelayHints keeps one watch from `fava.watch` and refilters it as routes open and close.
- **Examples:** `events-lifecycle` proves sources through two relays on `ChannelTransport` instead of forged ones; examples read through `fava.query` and `fava.count`; the explorer waits on the `Results::relays` level instead of `Item::Eose`.
- **Tests and measurements**, multiplexing first:
  - `crates/fava/tests/multiplexing.rs`: `fan_in`, `fan_out`, `observer_latency`, `slow_observer` and `memory`, with "Before" recorded on `ef6e1f5` and again on master before this change, where `a₅₀` and `s₉₉` (the p50 and p99 of one accept with no watch open) are measured once;
  - thresholds re-derived for a store with no ingest lock: `fan_out` runs on the `Fava::accept` path, its shared 10 ms is never re-derived and its `s₉₉` limit is 225 µs, and its unshared ceiling is 136 ms; `observer_latency` gains a batch-head check held by `MAX_BATCH` and a ceiling for bursts; removal costs wait for the pending decision;
  - build-failing counts of `fava-events`' and `fava-subscriptions`' own work: one event from five relays delivered once to each watch; the batch head; k holders; k identical subscriptions; a stalled reader; matcher counts;
  - differential tests: matcher against a linear scan, refilter queries against a full requery, incremental sync against the full rebuild.

## Relationship to save-before-delivery

- **Inherited, not restated:** `has_event_id` and `save(&[Delivery]) -> Vec<bool>` (held afterwards, per delivery), with the rules in the stores; the accept path (a copy saved, with nothing delivered; a new event verified, saved and delivered if held; ephemeral events verified, deduplicated and delivered); `accept` returning `Result<(), AcceptError>`; watches that register, then query the store; the callers' mapping of `AcceptError`.
- **Added:** batch accept, the matcher, the watch's current map and net queue, refilter queries, the batch acceptor, subscription replies, readers, sharing and incremental sync, the facade, the multiplexing benchmarks.
- **Not yet decided:** how watches follow replacement, deletion and expiry. This change waits for that decision before specifying removals.
- **Spec deltas** modify `save-before-delivery`'s `event-ingest` requirement "Only a new event is verified" as it leaves it.

## Relationship to relay-subscription-sharing

That change lands after `save-before-delivery` and before this one, and owns all `fava-relay` REQ handling: combining REQs before sending, sending only the set difference against compatible sent subscriptions, never replacing a sent REQ, deleting `Shared::merge`, replies from a dropped connection, replies-only REQs, delivering to a sent subscription's readers, and replay for joiners. Task 1.4's red test is handed over to it.
- **Dependency:** `fava-subscriptions` and Outbox's lookups open replies-only REQs through that change's API, and receive only EOSE and CLOSED from them.
- **Dependency:** handing an event to a subscription held only by replies-only REQs costs no per-reader work; the frame-path numbers of `fan_in`, `observer_latency` and `slow_observer` assume it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-ingest` (added by `save-before-delivery`): an invalid event in a batch is refused alone; delivery reaches every holder once and waits on no observer; events accepted together are saved in order, and early events are delivered before the rest of a burst is saved; the facade accepts events only as the app's own.
- `event-subscriptions`: cached matches come before relay replies, and a late reader gets the replies already shown; a changed request shows each relay's EOSE and CLOSED only for its own REQs; growing a live set never removes a match; matching does not grow with unrelated observers; identical subscriptions share their work; a stalled reader affects no other reader; an update costs what changed.

## Impact

- **Crates:** `fava-events`, `fava-subscriptions`, `fava-live`, `fava`, `fava-publications`, `fava-router-outbox`, `fava-router-hints`; in `fava-relay`, only `EventAcceptor`, its `context.rs` implementation and `run_pipeline`'s call to it; the `fava-transport-websocket` test acceptor and `examples/crates/event-samples` (`fetch-events`). `fava-event-model`, `fava-event-store` and the three stores are not touched.
- **Dependencies:** `imbl = "=7.0.2"`, fetched once with network.
- **Examples:** `events-lifecycle`, `publish-as-account`, `replaceable-update`, `relay-query-routing-explorer`, with their READMEs.
- **Docs:** `docs/architecture/events.md`, `subscriptions.md`, `routing.md`, `API.md`; `docs/testing.md` (benchmarks).
- **Order:** `event-cache-stores` → `save-before-delivery` → `relay-subscription-sharing` → this change → `scoped-operations`. Tasks 1.1–1.3 are built on `ef6e1f5` in `.claude/worktrees/ingest-matching`; task 1.5 carries them onto master.
- **Other changes to revise, not edited here:**
  - `scoped-operations` plans against this change's earlier plan: `View::events() -> &Events<C>` with `accept(deliveries, cache)` and `update`, `cache()`, `cache_error()` (`openspec/changes/scoped-operations/design.md:109-113`, `:121-124`) and `fava_subscriptions::open` (`:191`);
  - `outbox-lookup-memory` stops if `SubscribeError::Store` is still reachable (`openspec/changes/outbox-lookup-memory/tasks.md:27`), and it stays reachable.

## Obsolete after this change

- **`fava-events`:** the one-event `accept(event, source)`, checking every watch on delivery, the `Vec<Weak<WatchShared>>` registry, and `reported`.
- **`fava-relay`:** the async per-event `EventAcceptor` and the private `Cache::accept`.
- **`fava-subscriptions`:** `stored` and the full `overlay` rebuild, kept only as a test oracle.
- **`fava`:** `Fava::events()` and `accept`'s source parameter.
- **The explorer:** `wait_for_ids`.
