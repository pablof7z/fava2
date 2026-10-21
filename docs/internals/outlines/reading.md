# Reading: queries and subscriptions — section plan

Plans `docs/internals/reading.md`. For each section: what it teaches, and the illustrations it
uses.

**Teaches:** `Scoped::query`/`count`/`subscribe` as the one real entry point into one combined
selection; `FilterInput` as fixed or live filters; what a scope's fields change about one read's
demand and admission; one relay demand per URL and what sharing is actually built at the relay;
what a subscription exposes to read and exactly what keeps it alive.
**Depth:** the three operations, request mechanics, scope-driven demand/admission, per-relay
demand and wire sharing, the real subscription readers, retention and release.
**Not covered:** ground [the architecture overview](../architecture-overview.md) and
[offline-first](../offline-first.md) already teach (the owners, the event-level relay-fact
vocabulary, `Live` itself, cache-off/offline behavior, and REQ debounce/union/coverage's
built-vs-not-built split) — referenced, not repeated. A relay's own wire framing beyond what a
subscription's demand looks like from outside it.

**Opening.** Three calls read one combined selection: `Scoped::query` and `Scoped::count` take
fixed filters and return once; `Scoped::subscribe` takes a `FilterInput` and stays open, adding
relay demand only when the scope's `use_relays` field is on. With it off, `subscribe` is a purely
local, no-REQ read, fed by whatever other reads bring into that same selection.

---

## 1. Three operations

Teaches `Scoped::query`, `Scoped::count` and `Scoped::subscribe` as the whole read surface:
`query` and `count` both call straight into `FavaEvents::query`/`FavaEvents::count` under the scope's
`cache` flag and admitted-relays set and return at once; `count` strips each filter's `limit`
first and reports the size of the same combined selection `query` would return. `subscribe` is
the only one that can add relay demand, and only when the scope's `uses_relays()` is true and the
request's filters are non-empty.

- Real signatures: `Scoped::query(&self, filters: &[Filter]) -> Vec<EventRecord>`,
  `count(&self, filters: &[Filter]) -> u64`, `subscribe(&self, filter_input: impl
  Into<FilterInput>) -> Subscription`.
- Table: the three calls against what they take, whether they can add relay demand, and lifetime.

## 2. FilterInput: fixed or live

Teaches `FilterInput::Fixed(Arc<[Filter]>)` and `FilterInput::Live(Live<Vec<Filter>>)`: a bare
`Filter`, `Vec<Filter>` or filter array converts to `Fixed`; `FilterInput::live(filters)` instead
wraps the *whole* filter list as one live value — a single `Live<Vec<Filter>>` that replaces the
entire list at once when it changes, refiltering the same observation and relay demand in place
rather than opening a second one.

- Real example: `fava_follows::follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) ->
  Live<BTreeSet<PublicKey>>` maps the live author set into that whole `Live<Vec<Filter>>` — one
  filter naming every author when the set is non-empty, an **empty filter vector** (not a
  wildcard filter) when it is empty — and subscribes with `FilterInput::live(filters)`.
- Consequence to show explicitly: an empty filter vector asks for nothing — no observation match,
  no route, no relay demand, every held `RelayRequest` released. The next author added produces a
  filter and, from it, demand again.

## 3. Scope: demand and admission

Teaches `ResolvedScope::account()` as a plain, fixed `Option<PublicKey>` — a scoped read does not
itself follow an account switch. An app that wants that builds its own live request off
`FavaAccounts::live()`, the same way `follows` builds one off a live author set (§2); the scope itself
is not where that liveness comes from. The read-relevant fields: `use_relays` (off is the
opening's local-only case), `on_relays` (adds demand), `exclusive_relays` (the whole network
demand, and together with `on_relays` the only provenance a read admits), `cache` (this read's own
cache contribution only — offline-first's table covers the rest, referenced not repeated).

A retained publication's record uses the target fava-events handoff; fava-events owns processing, not
fava. Unfinished fava-publications also supplies ordinary seed candidates. The producer callback return
does not mean a view has consumed the record. Initial seeding and refiltering use the cache and
unfinished fava-publications, without a global fava-events mutation lock or an observation barrier. Live
changes update held records directly; deletion does not refill a limit. These are target owner
contracts, not evidence that current Rust already implements them; see the owning specs.

Passing a `Scoped` explicitly into a helper like `follows` already carries the outer scope into
its inner read (§2); what's still undecided is only whether a request built from several such
helpers could reach one outer scope without each helper being handed it by hand.

- Field table: `use_relays` / `on_relays` / `exclusive_relays` / `cache`, each against what it
  changes for *this* read's demand and admission.
- Worked pair: the same new event reaching a plain `subscribe` and an `exclusive_relays`
  `subscribe` on a different relay set — one admits it, the other does not, from the same arrival.

## 4. One demand per relay

Teaches a `subscribe`'s relay work as exactly one `RelayRequest` per distinct relay URL wanted,
never one per (relay, filter): when more than one source names the same URL, that URL's one
`RelayRequest.filters` is the union of every filter asked for there, each added once. A changed
request or route acquires every replacement `RelayRequest` it wants and publishes the whole new
demand map in one step before releasing what it no longer wants, so a reader of `requests()` never
sees a wanted URL without an entry for it — a guarantee about `RelayRequest` ownership and
publication order, not about wire order: the new REQ and the old CLOSE can still reach the relay
in either order. Separately, at the relay itself, two subscriptions' demands share one wire REQ
only when their filter lists are exactly equal — `fava-relay` compares whole filter lists, not
individual fields or subsets. The wire subscription id this produces is the relay's own
bookkeeping, not a `Subscription`'s identity.

- Real signature: `pub struct RelayRequest { relay: RelayUrl, filters: Arc<[Filter]>, progress:
  Live<ReqProgress> }`.
- Worked example: two subscriptions, each scoped to the same relay with exactly equal filters,
  share one wire request and its progress while keeping separate `RelayRequest.progress` handles;
  a third whose filters differ in one field gets its own wire request.
- Cross-reference, not repeated here: combining different-but-overlapping requests before
  sending, and letting an already-sent broader request cover a narrower one, are the architecture
  overview's named, user-required, not-yet-built gap (§6, §9).

## 5. Reading a subscription

Teaches the real readers on `Subscription`: `events()` (`Live<Arc<[Arc<Event>]>>`),
including ephemeral event bodies, `requests()`
(`Live<Arc<[RelayRequest]>>`), and `sample()` — one coordinated capture of the records capture,
the current request list, and each request's own progress as a (resample-able cursor, captured
value) pair, all under the same lock the background refresh takes to publish a transition. Each
progress cursor is armed — its `Live<ReqProgress>` handle taken — *before* its captured value is
read, so a caller that later waits on that cursor cannot miss a change that happened in between.
This keeps `sample()`'s three parts from straddling one of this subscription's own
refilter/demand-publication transitions; it says nothing about unrelated `FavaEvents` updates
elsewhere or any global relay state.

A `RelayRequest`'s progress, `Live<ReqProgress>` — `ReqProgress { state: ReqState, eose: bool }`
with `ReqState` `Pending`/`Active`/`Closed(String)` — reads straight from the relay's own `Req`.
EOSE only sets that flag; it never finishes, closes or gates the read.

- Real signatures: `records()`, `requests()`, and `sample() ->
  (Capture<Arc<[EventRecord]>>, Arc<[RelayRequest]>, Vec<(Live<ReqProgress>, Capture<ReqProgress>)>)`.
- Worked example: reading `records()` then `requests()` as two separate calls can catch a relay's
  `Req` mid-replacement next to records that already reflect the new filters; `sample()` cannot.

## 6. Lifetime

Teaches that each `subscribe` call owns its own observation, route and demand map — two
subscriptions with identical requests are two independent registrations, not one shared core.
`Live::keep_alive` is how a view holds extra state alive alongside its value: a `Live`
has no retention of its own by default, but `fava-subscriptions` attaches it explicitly in two
places. `records()` and `requests()` each attach the subscription's own
registration this way, so taking any one of them and dropping the `Subscription` value right
after leaves that registration's background refresh task, held `Req`s and `FavaEvents` observation
running until the last such view also drops — at which point the task ends, the subscription
releases its own held `Req` references, and the `FavaEvents` observation closes. A released `Req`
then detaches its demand at the relay; the relay's own connection loop writes the actual CLOSE
later, only while a session happens to be open, not synchronously at that moment.

Separately, `refresh` attaches each `RelayRequest`'s own `Req` directly to its `progress` the same
way, so a caller who clones a `RelayRequest.progress` out and holds it on its own keeps exactly
that one relay demand open — independent of the `Subscription` it came from, and able to outlive
every other handle on that subscription.

- Table: handle kind (`Subscription` / a `records()`/`requests()` view / a held
  `RelayRequest.progress`) against what it keeps alive.
