# Reading: queries and subscriptions — section plan

Plans `docs/internals/reading.md`. For each section: what it teaches, and the illustrations it
uses.

**Teaches:** `Scoped::query`/`count`/`subscribe` as the one real entry point into one combined
selection; `Request` as fixed or live filters; what a scope's fields change about one read's
demand and admission; one relay demand per URL and what sharing is actually built at the relay;
what a subscription exposes to read and exactly what keeps it alive.
**Depth:** the three operations, request mechanics, scope-driven demand/admission, per-relay
demand and wire sharing, the four real subscription readers, retention and release.
**Not covered:** ground [the architecture overview](../architecture-overview.md) and
[offline-first](../offline-first.md) already teach (the owners, the event-level relay-fact
vocabulary, `Live` itself, cache-off/offline behavior, and REQ debounce/union/coverage's
built-vs-not-built split) — referenced, not repeated. A relay's own wire framing beyond what a
subscription's demand looks like from outside it.

**Opening.** Three calls, one path: `Scoped::query` and `Scoped::count` take fixed filters and
return once; `Scoped::subscribe` takes a `Request` and stays open. There is no fourth, separate
local-only call — that behavior is this same `subscribe` with the scope's `relays` field off. All
three read the same combined selection; only `subscribe` can add relay demand, and only when the
scope allows it.

---

## 1. Three operations

Teaches `Scoped::query`, `Scoped::count` and `Scoped::subscribe` as the whole read surface:
`query` and `count` both call straight into `Events::query`/`Events::count` under the scope's
`cache` flag and admitted-relays set and return at once; `count` strips each filter's `limit`
first and reports the size of the same combined selection `query` would return, not a separate
count path. `subscribe` is the only one that can add relay demand, and only when the scope's
`relays()` is true and the request's filters are non-empty — otherwise it is the local-only case:
no REQ, no route, still fed by whatever other reads bring into the same selection.

- Real signatures: `Scoped::query(&self, filters: &[Filter]) -> Vec<EventRecord>`,
  `count(&self, filters: &[Filter]) -> u64`, `subscribe(&self, request: impl Into<Request>) ->
  Subscription`.
- Table: the three calls against what they take, whether they can add relay demand, and lifetime.

## 2. Request: fixed or live

Teaches `Request::Fixed(Arc<[Filter]>)` and `Request::Live(Live<Vec<Filter>>)`: a bare `Filter`,
`Vec<Filter>` or filter array converts to `Fixed`; `Request::live(filters)` wraps a changing
`Live<Vec<Filter>>` instead. A live request's value changing refilters the same observation and
relay demand in place — it never opens a second one. There is no `LiveFilter`, no per-field live
set on a filter, and `Request` carries no NIP-19 event references.

- Real example: `fava_follows::follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) ->
  Live<BTreeSet<PublicKey>>` maps the live author set into a whole `Live<Vec<Filter>>` — one
  filter naming every author when the set is non-empty, an **empty filter vector** (not a
  wildcard filter) when it is empty — and subscribes with `Request::live(filters)`.
- Consequence to show explicitly: an empty filter vector asks for nothing — no observation match,
  no route, no relay demand, every held `Demand` released. The next author added produces a filter
  and, from it, demand again.

## 3. Scope: demand and admission

Teaches `ResolvedScope::account()` as a plain, fixed `Option<PublicKey>` — a scoped read does not
itself follow an account switch. An app that wants that builds its own live request off
`Accounts::live()`, the same way `follows` builds one off a live author set (§2); the scope is not
where that liveness comes from. The read-relevant fields: `relays` (off is §1's local-only case),
`on_relays` (adds demand), `exclusive_relays` (the whole network demand, and together with
`on_relays` the only provenance a read admits), `cache` (this read's own cache contribution only —
offline-first's table covers the rest, referenced not repeated).

- Field table: `relays` / `on_relays` / `exclusive_relays` / `cache`, each against what it changes
  for *this* read's demand and admission.
- Note on timing, not behavior: a retained publication's record is already inside the one
  selection `query`/`subscribe` reads by the time either runs — it reaches `Events` through
  `Fava::new`'s own ordered drain (one channel, one thread calling `Events::update` in arrival
  order), not through a second, subscription-level merge. Nothing guarantees it lands before the
  `publish` call returns or before a read opens. Separately, opening or refiltering an observation
  takes its cache snapshot first, then registers and makes its first selection under `Events`'
  one mutation lock, so an arrival landing between those two steps still lands in that first
  result — not a promise that every concurrent arrival does.

## 4. One demand per relay

Teaches a `subscribe`'s relay work as exactly one `Demand` per distinct relay URL wanted, never
one per (relay, filter): when more than one source names the same URL, that URL's one
`Demand.filters` is the union of every filter asked for there, each added once. A changed request
or route acquires every `Demand` it still wants before releasing what it no longer does, so a URL
is never briefly absent. Separately, at the relay itself, two subscriptions' demands share one
wire REQ only when their filter lists are exactly equal — `fava-relay` compares whole filter
lists, not individual fields or subsets — and a filter change moves a demand to a new or
already-matching wire request, acquired before the old one releases. The wire subscription id
this produces is the relay's own bookkeeping, not a `Subscription`'s identity.

- Real signature: `pub struct Demand { relay: RelayUrl, filters: Arc<[Filter]>, progress:
  Live<ReqProgress> }`.
- Worked example: two subscriptions, each scoped to the same relay with exactly equal filters,
  share one wire request and its progress while keeping separate `Demand.progress` handles; a
  third whose filters differ in one field gets its own wire request.
- Cross-reference, not repeated here: combining different-but-overlapping requests before
  sending, and letting an already-sent broader request cover a narrower one, are the architecture
  overview's named, user-required, not-yet-built gap (§6, §9) — this guide does not describe them
  as current behavior.

## 5. Reading a subscription

Teaches the four real readers on `Subscription`: `records()` (`Live<Arc<[EventRecord]>>`),
`occurrences()` (`Occurrences`, ephemeral matches drained once each), `demands()`
(`Live<Arc<[Demand]>>`), and `current()` — one coordinated snapshot of all three, taken under the
same lock the background refresh uses to publish a new demand set, so it cannot straddle a
transition the way three separate reads of `records()`/`demands()`/a `Demand`'s own `progress` can.
A `Demand`'s progress is `Live<ReqProgress>` — `ReqProgress { state: ReqState, eose: bool }` with
`ReqState` `Pending`/`Active`/`Closed(String)` — read straight from the relay's own `Req`. EOSE
only sets that flag; it never finishes, closes or gates the read. There is no `next()` item
stream, no aggregate `Results`/`RelayReply` type, and no invalid-event counter on a subscription.

- Real signatures: `records()`, `occurrences()`, `demands()`, and `current() ->
  (Level<Arc<[EventRecord]>>, Arc<[Demand]>, Vec<(Live<ReqProgress>, Level<ReqProgress>)>)`.
- Worked example: reading `records()` then `demands()` as two separate calls can catch a relay's
  `Req` mid-replacement next to records that already reflect the new filters; `current()` cannot.

## 6. Lifetime

Teaches that each `subscribe` call owns its own observation, route and demand map — two
subscriptions with identical requests are two independent registrations, not one shared core. What
keeps one alive: the `Subscription` value itself, or any `Live`/`Occurrences` taken from
`records()`, `demands()` or `occurrences()` — each of those, on creation, retains the
subscription's registration on its own, so dropping the `Subscription` value right after reading
one of them leaves the work running. A `Demand`'s own `progress` handle, taken out and held on its
own, retains only that one relay's `Req` — not the subscription, not its route. The last such
handle dropping ends the background refresh task (if any), drops every held `Req` (sending CLOSE
where connected), and closes the underlying `Events` observation — ordinary per-operation
disposal, all at that moment, with no application-exit step involved.

- Table: handle kind (`Subscription` / a `records()`/`demands()`/`occurrences()` view / a held
  `Demand.progress`) against what it keeps alive.
- Note: this is `fava-subscriptions`' own concrete retention rule for its registration, not a
  general property of `Live` — a plain `Live` view never retains its producer on its own.

## 7. Status

No internal-naming question remains open for this guide: no `Core` type exists to rename. An
explicit, scope-aware `follows` helper already exists (`fava_follows::follows(&Scoped, ..)`, §2)
— not an open gap. What is genuinely undecided: whether a request built from several helpers
should reach the outer scope without each one being passed it explicitly (no mechanism exists
either way, and none is proposed here); and whether a runtime, non-persisted explanation of why a
relay was picked (architecture overview §9) is worth building. A relay-selection explanation UI is
not a requirement this guide takes a position on.
