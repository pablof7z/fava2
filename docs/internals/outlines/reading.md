# Reading: queries and subscriptions — section plan

Plans `docs/internals/reading.md`. For each section: what it teaches, and the illustrations it
uses.

**Teaches:** `Scoped::query`/`subscribe` as the one real entry point into one combined
selection; `Filter` (every field plain or live) and `FilterInput`; what a scope's fields change about one read's
demand and admission; one relay demand per URL and what sharing is actually built at the relay;
what a subscription exposes to read and exactly what keeps it alive.
**Depth:** the two operations, request mechanics, scope-driven demand/admission, per-relay
demand and wire sharing, the real subscription readers, retention and release.
**Not covered:** ground [the architecture overview](../architecture-overview.md) and
[offline-first](../offline-first.md) already teach (the owners, the event-level relay
vocabulary, `Live` itself, cache-off/offline behavior, and REQ debounce/union/coverage's
built-vs-not-built split) — referenced, not repeated. A relay's own wire framing beyond what a
subscription's demand looks like from outside it.

**Opening.** Two calls read one combined selection: `Scoped::query` takes
filters, reads their current value and returns once; `Scoped::subscribe` takes a `FilterInput` and stays open, adding
relay demand only when the scope's `use_relays` field is on. With it off, `subscribe` is a purely
local, no-REQ read, fed by whatever other reads bring into that same selection.

---

## 1. Two operations

Teaches `Scoped::query` and `Scoped::subscribe` as the whole read surface:
`query` calls straight into `FavaEvents::query` under the scope's
`cache` flag and admitted-relays set and returns at once. `subscribe` is
the only one that can add relay demand, and only when the scope's `uses_relays()` is true and the
request's filters are non-empty.

- Real signatures: `Scoped::query(&self, filters: impl Into<FilterInput>) -> Vec<Arc<Event>>`,
  `subscribe(&self, filter_input: impl Into<FilterInput>) -> SubscribeBuilder`, whose
  `.start()` returns the `Subscription`.
- Table: the two calls against what they take, whether they can add relay demand, and lifetime.

## 2. Filter and FilterInput: every input is live

Teaches `Filter`, a shared handle whose every field holds a `Live` (a plain value is a `Live` that
never changes) and whose setters change it later, and `FilterInput`, the one input: a `Filter`,
`&Filter`, `Vec<Filter>` or filter array converts to it, and an input that can never change reads
closed, so `observe` spawns nothing for it. `FilterInput::live(filters)` wraps the *whole* filter list as one live value — a single `Live<Vec<FilterSnapshot>>` that replaces the
entire list at once when it changes, refiltering the same observation and relay demand in place
rather than opening a second one.

- Real example: `fava_follows::follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) ->
  Live<BTreeSet<PublicKey>>` maps the live author set into that whole `Live<Vec<FilterSnapshot>>` — one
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
demand and the whole read admission; setting it clears `on_relays`), `cache` (this read's own
cache contribution only — offline-first's table covers the rest, referenced not repeated).

A retained publication's record uses the target fava-events handoff; fava-events owns processing, not
fava. Unfinished fava-publications also supplies ordinary backfill candidates. The producer callback return
does not mean a view has consumed the record. Initial backfilling and refiltering use the cache and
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

Teaches the two independent outputs: the callback supplied to `subscribe` receives one
`ObservationChange` per store step, listing `added_or_updated: Items<Arc<Event>>` and
`removed: Items<EventId>`, while `requests()`
returns `Live<Arc<[RelayRequest]>>`. The whole initial backfill uses that callback as one change before `subscribe` returns;
later deliveries are serialized per observation. A consumer that needs a complete collection owns
its ID map and applies both lists. Each request's progress is captured through its own live
handle, independently of event delivery.

A `RelayRequest`'s progress, `Live<ReqProgress>` — `ReqProgress { state: ReqState, eose: bool }`
with `ReqState` `Pending`/`Active`/`Closed(String)` — reads straight from the relay's own `Req`.
EOSE only sets that flag; it never finishes, closes or gates the read.

- Worked example: a callback inserts or replaces an event by ID and removes an ID, while a
  separately bound `requests()` view reports relay progress.

## 6. Lifetime

Teaches that each `subscribe` call owns its own observation, route and demand map — two
subscriptions with identical requests are two independent registrations, not one shared core.
The `Subscription` and its `requests()` view retain the observation and relay demand. Keeping
either leaves its background refresh and held `Req`s running. Dropping the last such owner ends
the task, releases its held `Req` references, and closes the fava-observations registration. A released `Req`
then detaches its demand at the relay; the relay's own connection loop writes the actual CLOSE
later, only while a session happens to be open, not synchronously at that moment.

Separately, `refresh` attaches each `RelayRequest`'s own `Req` directly to its `progress` the same
way, so a caller who clones a `RelayRequest.progress` out and holds it on its own keeps exactly
that one relay demand open — independent of the `Subscription` it came from, and able to outlive
every other handle on that subscription.

- Table: handle kind (`Subscription` / a `requests()` view / a held
  `RelayRequest.progress`) against what it keeps alive.
