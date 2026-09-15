## Why

Pablo's rules for relay REQs, Sep 14:
- *"I don't want REQ merging after they've been executed!!!! They only get into a single REQ when they are accumulating before they get executed (a few millisecond debounce)"*
- *"Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!!"*
- *"the way to know if the new sub needs to be sent is by comparing its values with the compatible existing subscriptions in the relay ... b,c - a,b = [c] ... it executes as [c] and refcount++ the a,b subscription"*
- A REQ yields no events. Every event reaches consumers only through `fava-events`.
- One way per thing: one kind of REQ, and no search beside it.
- This is `fava-relay`'s own work, separate from `fava-events` and the store.

At `ef6e1f5`, `crates/fava-relay/src/relay.rs` breaks each rule and has more defects:
- **Post-EOSE merge.** `Shared::eose` calls `Shared::merge` (`:739`, `:742-792`). Once REQs of one shape have all sent EOSE, `merge` closes them and sends one REQ for all their values, with `since` set to local now (`:771-774`). Sent REQs get replaced, and backdated or late events are never asked for. The spec requires it: "The number of REQs open on a connection SHALL NOT grow with the number of such changes" (`openspec/specs/relay-access/spec.md:59`).
- **No debounce.** `open_merged_wire` queues the REQ frame the moment a reader is added (`:581-584`). `git grep -n -i debounce -- crates/fava-relay/src` → exit 1.
- **Growing covers only a strict superset of one REQ.** `add_reader` joins a wire whose `asked` equals the new filters, or one it grows in a single field (`:610-635`, `added` at `:501-522`). Otherwise it sends every value again. Sent `{a,b}` and `{c}` plus a new `{b,c,d}` sends `{b,c,d}`.
- **Stale replies after reconnect.** An EOSE or CLOSED still queued behind a slow accept is applied after the connection dropped. `disconnect` resets `eosed` and `eose_sent` (`:1000-1006`), but `PipelineItem` carries no connection number (`:121-125`, `:896-897`). Research probe P6: new REQ written at 118 ms, accept done at 419 ms, and the reader got `[Event, Eose]` before the new connection answered.
- **A REQ yields events.** `ReqItem::Event` (`:34`) is a second way events reach consumers beside `fava-events`. `Shared::deliver` checks every reader on the relay for each wire carrying the event (`:707-719`), so an event on one REQ reaches readers of other REQs, and search readers get events their search never asked for (probes P1, P2). Every reader pays a channel send, a `seen` entry and a filter check per event, even fava-subscriptions, which drops them (`crates/fava-subscriptions/src/lib.rs:985`).
- **Joiners replay from the store.** `Relay::req` reads `context.seen_on` (`:322-326`). The store applies a local NIP-50 text match, so a second identical search loses what the relay ranked, and the relay reads the store it should not depend on.
- **Search is a second door.** `Relay::search` (`:336-338`) is `req` with search text on each filter.

`save-before-delivery` changes only `context.rs` in this crate. `event-ingest-matching` handed its relay REQ pieces to this change; with a REQ yielding no events, replies-only REQs, per-subscription delivery and kept events are not built.

## What Changes

- **Relay subscriptions and references.** A REQ fava writes under one subscription id is a *relay subscription*, a name that keeps it apart from `fava_subscriptions::Subscription`. Every `Req` holds references to the relay subscriptions that cover its filters. A relay subscription is CLOSEd when its last reference goes, and one never sent is dropped without being written.
- **Compare with open relay subscriptions (rule 3).** A new REQ sends only the part of its filters that the relay's open relay subscriptions do not cover. The difference is taken in one set field, and every other field must be equal. The REQ holds a reference to each relay subscription that covers part of its filters. If everything is covered, nothing is written. The rule is defined in `specs/relay-access`.
- **Combine only while pending (rule 1).** Each relay has one deadline, 5 ms (`REQ_DEBOUNCE`) after its first pending REQ. Pending relay subscriptions are written once the connection is ready and that deadline has passed. While waiting, a pending relay subscription absorbs a new filter that equals it except for one set field's values. Its pipeline starts at flush, with its final filters.
- **Never replace a sent subscription (rule 2).** `Shared::merge`, `open_merged_wire`, `Wire::asked`, `growable`, `added` and `same_field` are deleted. Reconnect and AUTH re-send each relay subscription exactly as it was sent.
- **Stale replies dropped.** Each pipeline item carries the connection attempt it arrived on. EOSE and CLOSED apply only while that connection is still the ready one.
- **BREAKING: a REQ yields no events.** `ReqItem` becomes `Eose` and `Closed(String)`. Each event the relay sends on a relay subscription, if it matches the filters that relay subscription was written with, is offered to the event cache once, and `Eose` comes only after every event before it was offered. `fava-relay` does not check signatures. `Shared::deliver`, `Reader::seen`, `seen_on`, `finish_replay`, `Reader::replaying` and `Reader::held` are deleted, so `fava-relay` no longer reads the store.
- **BREAKING: `Relay::search` is removed.** A REQ with search text on its filters does the same.
- **Tests and apps.** `fifty_additions_leave_one_req_per_shape_after_eose` (`crates/fava-relay/src/tests.rs:532`) and the merge assertions in `crates/fava/tests/resource_demand.rs:395-421` are rewritten to the new rules. Tests that read events from a REQ assert the event cache instead. The five e2e apps that read `ReqItem::Event` read through `fava.subscribe`.

## Cross-reference (added at store-only-delivery apply time)

The delivery split named in this proposal's "What Changes" resolved as follows: the never-replace, sharing-by-reference, pending-debounce, and stale-reply sections landed here; the events-go-to-the-cache half (per-subscription delivery removed, REQs replies-only, joiners reading the store) landed as `store-only-delivery`'s realization, applied Sep 15 on top of this change. `save-before-delivery` (archived) carried the `Events` rewrite both changes depend on.

## Name

`relay-subscription-sharing`. What it builds is REQs on one relay sharing the subscriptions fava has sent, by reference, with no rewriting. "Subscription" is NIP-01's own word for a REQ's id, and the word Pablo used ("compatible existing subscriptions in the relay"). Rejected names:
- `relay-req-merging` names what is being deleted.
- `relay-req-grouping` was the superseded queue item (pad `fava2/loose-ends`, `notes-client-capabilities.md:1370`), and grouping is only the debounce part.
- `relay-req-coverage` leaves out references.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `relay-access`:
  - a REQ yields only EOSE and CLOSED, and each event is offered to the event cache once per relay subscription;
  - a REQ asks only for what the relay's open subscriptions do not cover;
  - REQs combine only while pending;
  - a sent subscription is never replaced;
  - references decide CLOSE, EOSE and CLOSED;
  - stale replies are dropped;
  - the growing-REQ and search requirements are removed.
- `event-subscriptions`: "Search is answered by relays, not by subscriptions" only refuses subscribing with search text.

## Impact

- **`crates/fava-relay`:**
  - `relay.rs` gets the subscription model, debounce and the attempt check, and loses `ReqItem::Event`, `Relay::search`, `deliver`, `seen` and the store replay;
  - `context.rs` loses `seen_on` from `Cache`, from `Events`' impl and from `ContextInner`;
  - `tests.rs` gets the new tests, and its event-reading tests assert the event cache.
- **Callers:** `crates/fava-subscriptions/src/lib.rs` loses its `ReqItem::Event(_) => {}` arm (`:985`).
- **Tests elsewhere:** `crates/fava/tests/resource_demand.rs`, `crates/fava/tests/autonomous_relay.rs:115`, `crates/fava/tests/shutdown_release.rs:239`, plus any test that expects one REQ frame per subscription made in the same instant.
- **e2e apps:** `publish-as-account`, `reactive-feed`, `relay-auth`, `relay-query-routing-explorer` and `simple-groups` read what the relay sent through `fava.subscribe`.
- **Docs:** `docs/architecture/relays.md` "REQ" (`:27-44`), "Sharing REQs" and "Search"; `docs/architecture/API.md:208`, `:215`, `:220-221`; `docs/architecture/resource-demand.md` "a growing request"; `docs/architecture/subscriptions.md:145-146`; `crates/fava-relay/README.md:8-21`, `:32-38`.
- **Public API:**
  - removed: `ReqItem::Event`, `Relay::search`;
  - added: nothing;
  - unchanged: `Req`, `Relay::req`, `ReqItem::{Eose, Closed}`.
- **Not touched:** `fava-events`, `fava-event-store`, the stores, `fava-publications`.
- **Landing order:**
  - full order: `event-cache-stores` → `relay-subscription-sharing` → `save-before-delivery` → `event-ingest-matching` → `scoped-operations`;
  - before `save-before-delivery`, which then only changes how `context.rs` accepts events and never touches `seen_on`;
  - before the revised `event-ingest-matching`, which builds on a REQ yielding no events;
  - before `relay-subscription-limit`, which queues pending subscriptions that do not fit.
