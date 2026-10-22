# Architecture overview

**Implementation snapshot, replaced ingestion description (2026-10-20).** The inline producer
and observation-visibility timing described below reflects current Rust. The target moves
processing into fava-events' own worker, removes the broad facts/global mutation-lock path, and applies
live changes directly to held observations without deletion-triggered refill. The authoritative
target is [fava-events](../specs/events.md), [fava-event-store](../specs/event-store.md) and
[fava-observations](../specs/observations.md), with target crate READMEs. This walkthrough is not a
promise that returning from `publish` means a view has consumed its record. Physical implementation
remains separate from the scoped query correction: equivalent source `query(filters)` operations,
coherent fava-events results, cache-owned stored merging and explicit cache-fact failure are now
implemented while `CacheRead` and `EventFacts` remain.

fava2 is a Nostr client library an app embeds. The app supplies two different kinds of thing:
runtime inputs — account keys and their signers, a transport — and the stores that carry data across
a restart: a publication store, and a required event cache. There is no cache-less path; an app
with no need for durable history passes the bounded in-memory LRU adapter instead of a physical
backend such as SQLite. fava2 supplies the owners that turn an app call into relay traffic and relay
traffic back into state the app can watch.

The design rests on four mechanisms:

- **One scope per operation.** An app resolves a scope once and gets a handle; signing, publishing,
  queries, counts and live reads are all methods on that handle, and each one takes its account and
  its relays from the scope rather than from the call.
- **One event level, two owners.** Every read of every shape resolves against the same selection.
  `fava-events` settles replacement, deletion and expiry and returns coherent query results;
  `fava-observations` owns scoped admission and live results. Both call one pure model selector.
- **One synchronous callback.** Everything that produces events — a relay connection receiving an
  `EVENT`, a publication being accepted — calls one shared, synchronous callback that `fava` builds
  at assembly time and hands to both. The call runs `FavaEvents::accept` inline, on the producer's own
  call stack; there is no queue and nothing to drain.
- **One way to observe a value.** A subscription's results, a connection's state, a route's
  destinations: each is a live value read with the same two calls, `snapshot()` for the current
  value and `changed()` to wait for the next wake. A publication's facts are the one exception —
  a copied one-shot snapshot today, not a live value (§5).

This is the crate-level map: which owner holds what, how one operation crosses from crate to crate,
how a change propagates, and what starting and stopping do. A single crate's own internals — a
storage backend's schema, a store's file layout, WebSocket framing — are out of scope. §9 lists the
parts of this design that master does not build yet.

## 1. The owners

| Crate | Owns | Built on |
|---|---|---|
| `fava-live` | one current value per producer; views and derived values over it | — |
| `fava-event-model` | the `Event` and `EventRecord` shapes, and the shared Nostr rules as pure functions: matching, replacement, deletion, expiry | — |
| `fava-scope` | `Scope`/`Sources`, and the resolved context derived from them | — |
| `fava-events` | event replacement/deletion/expiry decisions and coherent queries over ordinary source records. Submits each arrival contribution to the cache and emits event changes | fava-event-model, the cache boundary |
| `fava-observations` | live filtered views: final selection, relay admission, ordering, limits, and the records each observation holds. Seeds from fava-events; does not route or retain REQs | fava-event-model, fava-event-store, fava-live |
| `fava-event-store` (with an adapter such as `fava-event-store-sqlite` or the bounded in-memory `fava-event-store-memory`) | the required logical event cache — matching reads over received records regardless of physical write timing — and the physical backend contract its adapters implement | fava-event-model |
| `fava-accounts` | known accounts, the current account, attached signers, and signing — the one signing door, for publications and relay AUTH events alike | fava-live |
| `fava-routing` | which relays answer a read or a publish | fava-event-model, fava-live |
| `fava-subscriptions` | routing and relay demand for an observation's live filters: the REQs it acquires, their progress, and the read's lifetime. Event matching and result membership belong to fava-observations | fava-live, fava-relay, fava-routing, fava-scope |
| `fava-publications` | durable publish intent, its destinations, and each destination's answer | fava-accounts, fava-event-model, fava-relay, fava-routing, fava-scope |
| `fava-relay` | one connection: its wire traffic, its REQs and their progress, its sends, its AUTH, its NIP-11 document, its connected state | fava-event-model, fava-live |
| the relay registry | creation and lifetime of the set of relays an app holds | — |
| `fava` | assembly and its lifecycle: it builds each owner once — fava-events, fava-observations, fava-subscriptions, fava-publications and the rest — holds the one synchronous record callback, the relay map and the configured defaults, and forwards every call. No domain state | all of the above |
| `fava-router-outbox` | outbox relay selection, built from ordinary scoped subscriptions | `fava` |
| `fava-router-fallback` | fallback relay selection | `fava-routing` |
| `fava-follows` | follow-set resolution | `fava` |

The registry and each connection split one job. The registry creates relays and bounds their
lifetime; connection *demand* — who needs this relay connected right now — lives on
each relay. In the finished design the registry is its own crate; today it is a map inside `fava`'s
assembly code (§9).

Protocol crates such as `fava-follows` sit above the `fava` surface and consume it the way an app
does. Routers are consumers too, at whichever level they need: `fava-router-outbox` is built on the
full `fava` surface, using the same scoped subscriptions an app would; `fava-router-fallback` needs
only the routing engine.

### Which way knowledge flows

```
fava-follows, fava-router-outbox  ──►  fava
fava-router-fallback              ──►  fava-routing

                            fava
                              │
                              ▼
   fava-accounts · fava-events · fava-observations · fava-routing
   fava-subscriptions · fava-publications · fava-relay (+ relay registry)
                              │
                              ▼
   fava-event-model · fava-live · fava-scope · fava-event-store     (leaves — anything above may
                                                                      know these)
```

Dependencies point down. `fava-events`' own dependencies are fava-event-model and the cache boundary
(`fava-event-store`); `fava-observations` depends on fava-event-model, the cache boundary and fava-live, but
not on `fava-events` itself. `fava` is the only crate that connects the two: it builds fava-events with
fava-observations' callback as its output, and hands fava-observations a seed function that closes over
fava-events — no owner imports the other. fava-relay, fava-routing, fava-subscriptions and fava-publications all sit beside
this pair rather than beneath it.

### What `Fava::new` does, in order

1. Build `FavaObservations`, empty.
2. Open `FavaPublications` from its store silently, then build `FavaEvents` over that instance
   and the app's required event cache, with its change output wired straight to
   fava-observations' change callback.
3. Obtain `FavaEvents::event_callback` and attach it through `FavaPublications::on_event`.
   Every producer shares this callback, which retains only the processing state. Processing runs
   inline, on the producer's call stack; there is no input channel or processing thread.
4. Build `FavaAccounts` and `FavaRouting`, both empty: accounts and routers are added afterwards.
5. Build the relay registry — a map keyed by `(relay URL, required account)` — and a closure that
   creates a `Relay` on first use and hands it that same callback.
6. Build `FavaSubscriptions` with fava-routing and that relay-creating closure. fava-subscriptions never touches
   fava-events or a record; it only ever sees filters and routes.
7. Call `FavaPublications::start_delivery` with fava-accounts, fava-routing and the relay factory.
   It resumes missing work without replaying loaded records.

The app then installs its routers on `fava.routing()` and starts operating.

## 2. A scope is one operation's context

A scope resolves two things: which account acts, and whether relay work happens and on which
relays. Every read always consults the app's one required event cache; there is no per-operation
switch to skip it. An app resolves a scope once with `scoped` and then calls operations on the
handle it gets back.

```rust
let bob_on_relay1 = fava.scoped(Scope {
    account: Update::set(Some(bob)),
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay1])),
        ..Default::default()
    },
});

let reactions = bob_on_relay1.subscribe(request);   // reads as Bob, on relay1 plus whatever the
                                                    // routers add; the returned Subscription is
                                                    // what holds the read open
```

`fava.default()` returns a handle over the scope the app configured as its defaults, so
`fava.default().publish(event)` and `fava.scoped(scope).publish(event)` run the same code — a
default is a scope the app did not have to spell out again. A publish takes the event and nothing
else; the signing account and the destinations come from the scope.

| Field | Selects | Also true |
|---|---|---|
| `account` | who signs, publishes, and answers a relay's AUTH challenge for this operation | the *current* account is a separate fact; a scoped account never changes it |
| `relays` | whether the operation does any relay work at all | — |
| `on_relays` | relays to use in addition to whatever the routers discover | additive |
| `exclusive_relays` | the entire network work set for this operation, with routers off | read admission is this set together with `on_relays` |

An exclusive set means two different things by direction. For a publish it is the complete
destination list. For a read it is the complete *network demand* — the relays this read will ask.

Admission is a separate set: which already-known records may appear in the result. For a read it is
the exclusive set together with `on_relays`, because a read can admit a record it already holds
locally without having asked a relay for it.

There is no scope field that turns the cache off. Every read consults it; `use_relays: false` only
removes the network side of a read, never the locally known one.

### A scope reaches the reads an operation causes

A read a helper opens while fulfilling an operation runs under that operation's scope — the same
account, the same relays — rather than the app's defaults. A subscribe for Bob's reactions filtered
by Bob's follow list is one operation, and the follow-list lookup inside it is part of it.

The mechanism is a parameter. A helper that needs to read takes the caller's scoped handle and opens
its own read on it, which is exactly what `fava-follows` does:

```text
fn follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) -> Live<BTreeSet<PublicKey>>
```

A `Live` value the app built independently and passed in as a filter input keeps the scope that
created it; the operation does not rebind it.

## 3. Reading events

### What crosses which crate

A live read crosses the most crates. Following one subscribe from the call to the first event
reaching the app:

```
app: scoped.subscribe(request)
  │
  ├─ fava-observations → FavaObservations::observe(request, seed, admitted relays)
  │      supplied closure calls fava-events' query, which combines matching records;
  │      fava-observations applies scoped admission and selection and
  │      keeps that view live
  │
  └─ fava-subscriptions → FavaSubscriptions::subscribe(the observation's own filters, scope)
         relay demand for those same filters. When the scope leaves routers on, this calls
         FavaRouting::route(read request) for its destinations — answered from memory, growing
         later as routers learn more
              │
              ▼  for each relay in the scope's work set and each routed destination:
         fava-relay → Relay::request(filters)
              a REQ demand on that one connection, plus a live progress value
                │
                ▼  connection up: the REQ is written; the relay replays its backlog
                │
           EOSE ──► that REQ's progress gains eose = true   (this request, this relay)
                │
           EVENT ─► the signature is verified here, at this edge, and nowhere else
                │
                ▼  record: the event plus { this relay URL: observed-at }
            the connection calls the shared synchronous callback
                │
                ▼
    fava-events → FavaEvents::accept(record)    (inline, same call, no queue or thread)
                │
         arrival contribution submitted, stored merge owned by cache, cache input made readable,
         a physical cache write queued (asynchronous, on the cache's own worker)
                │
                ▼
    fava-events' output calls fava-observations' change callback, in that same call
                │
                ▼
         every observation matching the record, or already holding an affected id,
         re-selects and wakes
                │
                ▼
app: let mut records = subscription.events();   bind the view once, then
         records.snapshot()                       read the current value
         records.changed().await                  wait for the next wake on this view
```

An event arriving from a relay is verified on the connection that received it, before it reaches
anything else, and nothing downstream checks it again.

### One selection, two owners

A one-shot `query` or `count` and a live `subscribe` both go through `fava-observations`, which
owns the complete admission model: NIP-01 matching, final relay admission, ordering and limits.
`fava-events` sits beneath it and combines coherent query records, interpreting
replaceable/addressable replacement, NIP-09 deletion and NIP-40 expiry. The cache and held views
each merge their own same-ID data; fava-events submits incoming contributions without first
loading stored event/relay history. A live `subscribe` additionally asks `fava-subscriptions` for the
read's relay demand, its progress and its lifetime — a parallel concern, not a step this selection
passes through.

```
one-shot (query / count)          live (subscribe)
        │                                │
        └──────────────┬─────────────────┘
                       ▼
     supplied closure calls FavaEvents::query(filters):
       · EventCache::query(filters) supplies stored records
       · installed FavaPublications supplies all unfinished records
       · fava-events resolves a coherent combined event result and facts
                       │
                       ▼
       fava-observations applies the same pure selector to these records
                       │
                       ▼
       admit by the record's relay map, against the resolved scope
                       │
                       ▼
       apply each filter's limit   (a count drops the limits)
                       │
                       ▼
       (subscribe only) fava-subscriptions: relay demand + progress,
       for the observation's own live filters
```

| Rule | Owner |
|---|---|
| stored same-ID merging, provenance accumulation | fava-event-store |
| coherent combined event query | fava-events, using the pure fava-event-model selector |
| replaceable/addressable replacement, NIP-09 deletion, NIP-40 expiry (which version is current) | fava-events |
| NIP-01 matching and record selection | shared pure fava-event-model helper, called by fava-events and fava-observations |
| relay admission, driven by the resolved scope | fava-observations |
| counts | fava-observations — the same selection, limits removed |
| a live read's demand, progress and lifetime | fava-subscriptions |

An observation whose filter names an id directly keeps that exact version once a newer one
replaces it elsewhere — replacement only ever removes a prior version from a filter that is
tracking the current one. Deletion and expiry are not exempted this way: an explicitly named id
still leaves such a view once it is deleted or expires.

NIP-40 expiry does not wait for new input. fava-events runs its own background worker that evicts an
expired record and notifies holders on its own deadline, so an open view can lose a record with no
new incoming event. fava-accounts runs a comparable scheduler for signing waits that have not resolved.
The synchronous callback (§5) has no thread of its own — that is specific to handing one record to
fava-events, not a claim that nothing in fava runs in the background.

### Where a record came from

An event record is an event plus one map of intended and observed relays, and that map is the whole provenance
vocabulary. Admission — fava-observations' decision, against the resolved scope — is an intersection
against it.

| Relay entry | Meaning | Ordinary read | Exclusive read naming that relay |
|---|---|---|---|
| absent | this record knows nothing about that relay | admitted (no restriction) | not admitted |
| present, no timestamp | intended — something meant to send it there | admitted | admitted |
| present, with a timestamp | observed — the event arrived from that relay, or that relay answered `OK` true for it | admitted | admitted |

A publication's intended destination and a relay's confirmed delivery are therefore admitted by the
same rule.

### One id, three arrivals

An event waiting for its signature is an ordinary `Event` whose `sig` field is `None`. Watching one
id move through the level:

1. **Published offline.** The record enters with no signature. Every matching read sees it, author
   and content included.
2. **Signed.** The same id, now with a signature, replaces the event in place. Matching reads see an
   ordinary update.
3. **Observed at a relay.** That relay answers `OK` true for the send, or the event turns up in a
   REQ result from it. Either way that relay's entry moves from intended to observed, stamped with
   the time, and the event does not change.

An intention never erases an observation, and a newer event never discards relay information it does not
contradict. The combination only adds information.

### Ephemeral events

Ephemeral events (NIP-01's 20000–29999 range) use the ordinary retained level, queries, counts and
record snapshots, the same way any other kind does, as direct input. Same-id records merge and
wakes may coalesce, so a reader catches up by reading the latest snapshot. Relay admission,
deletion and expiry apply to them in the same way. None is ever sourced from the cache: the cache
excludes every ephemeral write before it is enqueued, so it never holds one to read back.

The shared cache runtime excludes them before enqueueing: `EventStore::write` drops any record
whose kind is ephemeral before it reaches the pending queue or a backend. Neither backend — SQLite
or the bounded in-memory LRU — ever sees an ephemeral record or carries its own exclusion logic.
Every submitted retirement still runs unchanged, including when the batch contains only ephemeral
records.

### The cache as a required contributor

fava-events installs the cache and fava-publications once. It calls the cache's `query(filters)`
and `FavaPublications::query(&[Filter::new()])`, so every unfinished publication participates in
deletion and replacement resolution before caller filtering. Both return `Vec<EventRecord>`.

The cache's `read_facts` supplies stored deletions and coordinate winners. `Some(facts)` indicates
success, even when empty; `None` indicates failure. If a fact lookup fails, fava-events discards
the call's entire cache contribution and still evaluates additional records (§7). It then returns
coherent records with retained `EventFacts` in `CacheRead`. The existing pure model selector
performs same-ID merging, Nostr filtering, replacement/deletion/expiry handling, ordering and
limits; fava-observations uses it too, with its scope admission and live state.

## 4. Observing a value

One producer holds one current immutable value. Any number of views observe it. A wake carries no
payload: it says only "read again". A value derived from other live values — a subscription's
results, a follow set, a route's destinations, a REQ's progress — is itself a live value, read with
the same two calls. No owner needs a notification type of its own, and no owner tracks who is
listening. (A publication's facts are not a live value today — see the table below and §5.)

```
producer transition (locked, serialized)
        │
        ▼
  new value installed
        │
   transition finishes, lock released
        │
        ▼
      notify
        │
   ┌────┴────┬──────────┐
   ▼         ▼          ▼
view A     view B     view C      (each has its own cursor)
   │         │          │
 reads     reads      reads       (on the same thread that woke them, if they want)
```

A view is also a cursor, which is why a reader binds one and keeps it. `snapshot()` reads the
current value and consumes no wake; `changed()` advances that view's own cursor. Creating a view, or
a bare `Changes` cursor from it, starts from the value current at creation, so asking an owner for a
fresh view each time — `subscription.events().changed()` in a loop — arms a new cursor each round
and can step over a wake that landed in between. Bind the view once, then alternate `snapshot()` and
`changed()` on it.

A producer finishes its transition and releases its lock before any wake or any retired value's
destructor runs, so code woken about a value can turn around and read it without deadlocking.

Keeping the underlying work alive is a separate, opt-in thing rather than a property of every live
value. A view can carry a registration on the work that feeds it, and the views an app gets from a
subscription do: `records()` and `requests()` hand back views holding the subscription's own
registration, so a live read result — and the relay demand behind it — stays alive after the code
that opened it goes out of scope. A plain view over a producer carries no such registration: drop
the producer and the view closes, with its last value still readable.

A derived value computes when something reads it, and re-checks that none of its inputs moved while
it computed — so reading "Alice's follows minus Alice's mutes" during an account switch cannot
return a value that is half Alice's and half Bob's.

Wakes coalesce. Several changes landing before a reader arrives produce one wake, and the read that
follows returns the current value rather than a backlog. A wake is advisory: it says the value may
have moved, so the snapshot that follows can compare equal to the one before it. A producer that
closes wakes nobody further — a waiting `changed()` ends once no further wake can come — and the
last value it held stays readable through `snapshot()`.

| What changes | What a change means |
|---|---|
| a subscription's results | the matching event set changed |
| a relay's connection state | it connected, disconnected, or reconnected |
| a REQ's progress | pending, active or closed, and whether it has EOSEd |
| a route's destinations | a router learned a relay, or finished discovering |
| the current account, or an account's signer availability | the account picture changed |

A publication's facts are deliberately absent from this table: `Scoped::publication(id)` gives a
copied one-shot snapshot, not a live value with a wake (§5).

Ephemeral records (§3) use that same current-state observation.

This is what makes a filter reactive. A subscription whose filter is built from a live input — the
current account, a follow list — tracks that input: when Alice follows Dave, the subscription starts
receiving Dave's events with the app re-issuing nothing, and when she unfollows Eve, Eve's events
leave the same way. A changed filter changes the existing read's observation and demand rather than
opening a second read.

## 5. Publishing

A publish hands over one thing, the event. The account that signs it and the relays it goes to come
from the scope. What the call produces is an **accepted intent**: a durable record holding the
event, the destinations it is meant for, and each destination's answer so far. Acceptance involves
no network operation, and it means neither signed nor sent nor confirmed. A publish is refused
before it gets that far in two cases: the scope offers no delivery path at all, or the publication
store fails to write the record.

From acceptance, three things proceed independently and in whatever order the world allows.

```
accept                   durable record; the scope's relays stamped as intentions; no network yet
  │
  ├─ calls the shared synchronous callback  ──►  reaches fava-events on that same call  ──►  visible to
  │                                              every matching read, unsigned if that is what it is
  │
  ├─ ask fava-accounts for a signature, and wait if no signer is available
  │        │
  │        ▼
  │   signature arrives  ──►  event replaced in place, same id  ──►  re-emitted, re-visible
  │
  └─ ask fava-routing; destinations grow as routers learn more
           │
           ▼
     a destination is written to once it is committed and the event is signed
           │
           ▼
     the relay's own OK settles that one destination:  Accepted{message} | Refused{message}
```

Discovering one recipient's relays never holds up sending to another's. Waiting for a signer is the
ordinary state, not a failure.

### Signing

A signer is asked for a signature over an already-fixed payload and returns a signature string,
which fava-accounts attaches to the event as it stands. A locally produced signature is not verified;
verification happens on a relay connection, over events arriving from that relay (§3).

`FavaAccounts::wait_and_sign` exposes the attempt's outcome as `Live<Option<Result<Event, SignError>>>`
— a live value any caller could watch. fava-publications is today's one consumer, for its own delivery,
and it does not keep an `Err`: its signing step discards it and that delivery run ends, leaving the
publication waiting exactly as if no attempt had happened. There is no retry policy, and, today, no
signing-failure fact at all. The required outcome is a runtime fact — visible apart from the
durable intent and from any relay answer, not itself durable — and that is a settled requirement,
not a built one (§9).

| State | Meaning | What an app sees |
|---|---|---|
| not yet asked | the publication has not needed a signature yet (unusual — acceptance asks immediately) | an unsigned event, visible |
| asked, waiting | the attached signer is not available right now | an unsigned event, visible, no error |
| asked, answered with an error | the signer declined, or a remote signer could not be reached | discarded today; the publication is left waiting as if nothing had happened (§9) |
| stopped, cancelling delivery | the app called `FavaPublications::stop` — no `Scoped`/`Fava` facade exposes this yet (§9) | waiting signing ends and destinations stop growing, but a relay answer already in flight can still land and update its destination: stop does not freeze every answer |
| signed, then refused | the event has a signature and one relay said no | that one destination's answer is `Refused{message}` |

An app reads a publication's current facts with `Scoped::publication(id)`, a copied one-shot
snapshot of its targets, each destination's `RelayAnswer`, `routing_finished` and `stopped`. There
is no live, wake-driven view over a publication the way §4 describes for reads; seeing a later
state means calling `publication(id)` again.

### What counts as delivery

Two facts, both from the relay itself:

- the relay's own `OK` answering `true` for that event, or
- the event arriving back from that relay.

Either one makes that relay observed on the record, stamped with the time it happened (§3): an `OK`
true settles the destination's answer and stamps the record's relay map in the same step. A refusal
is equally a fact; it is just not success. None of these is evidence of delivery: the
event's id, an intended destination, a committed destination that has not been written to, or a
REQ's `EOSE`. `EOSE` says one relay finished replaying its backlog for one request.

A publication's per-destination answers and the event record's relay observations are two kinds of
fact that usually agree. The publication knows what it asked and what came back for that ask; the
record knows everything anyone has observed about that event, including from relays no publication
of this app's ever targeted.

### One callback, two producers

Relay connections and fava-publications both reach fava-events only through the one shared callback, by
calling it with a full record. A connection calls it with a verified inbound event; fava-publications
calls it on acceptance and again on every later change — a signature arriving, a destination's
answer landing. Each call runs `FavaEvents::accept` inline, on the producer's own call stack; there is
no queue and nothing drains it.

That hand-off is synchronous: by the time `publish` returns, or a relay connection's `EVENT`
handling moves on, fava-events — and every observation already matching — has seen the record. What
stays asynchronous is physical persistence: the cache backend's own write queue (§7), which fava-events
hands work to without waiting on or calling back into.

## 6. Reaching relays

Three owners stand between an operation and a socket.

### fava-routing answers from memory

fava-routing runs the app's installed routers, in install order, in one pass, entirely from memory. It
waits on neither the network nor the disk. The answer grows: a router adds a destination later as it
learns more — a relay list arrives, a referenced event turns up — and anything holding that route
sees the addition without asking again. A read or a send uses an unfinished route the moment it has
anything in it.

```rust
let outbox = Outbox::new(&fava, [indexer_relay], OutboxConfig::default());
fava.routing().install(Routers::new().with(outbox).with(fallback));
```

`Outbox` is built from two ordinary scoped subscriptions of its own: one with relay work off,
watching relay lists already in the cache, and one with relay work on, against fixed indexer relays,
for authors it has not resolved. Neither may trigger routing, which keeps router → subscription →
routing acyclic.

One route, two passes, with a slow lookup in between:

```
pass 1 (from memory, when the route opens):
    fava-router-outbox   → B1  (bob's relay list is already cached)
    fava-router-fallback → F   (alice is uncovered so far)
    route: {B1, F}                    — usable now; a read places its demands

... alice's relay list arrives ...

pass 2 (the route wakes):
    fava-router-outbox   → A1 {alice}, B1 {bob}
    fava-router-fallback → nothing left uncovered
    route: {A1, B1, F}                — A1 added; B1 and F stay
```

That is one route growing within one read. A changed filter or a changed account starts a different
read with its own demands, and the old demands are released only once the new ones are held.

### A connection is a URL and a required account

A connection's identity is its URL plus the account its AUTH must answer as, if any. Those two
things are the whole key; an event's author plays no part in which connection carries it.

| Scope | Connection | Demands it holds |
|---|---|---|
| no account named | `wss://relay.example`, with no required account | REQs and sends that ask for it with no account |
| `account: alice` | `wss://relay.example` as Alice | Alice's REQs and sends |
| `account: bob` | `wss://relay.example` as Bob | Bob's REQs and sends |

Those are three connections to one URL, each with its own demand. Demand reaching zero closes that
connection's transport session, not the `Relay` object itself: today's registry map holds every
`Relay` it has created for fava's own lifetime, ready to reconnect on the next demand. The object
with that identity owns everything about that one connection: wire traffic, REQs and their
progress, sends, its NIP-11 document, its connected state.

A connection with no required account can still end up authenticated: when it is challenged, the
policy may authenticate it as an account of its own choosing. A required account constrains *which*
account a connection can authenticate as; whether it authenticates at all is the policy's decision
(see Authentication below).

Observing a connection is passive. Reading its connected state or its NIP-11 document places no
demand and opens no connection. And `connected` reflects whether an acquired session is still in
use rather than the start of an attempt: it stays true across a failed write, a stall or a read
failure, turning false as soon as that attempt ends.

Creation and lifetime of the whole set of relays is the registry's concern (§1).

### Requests shared on one connection

Two reads that want exactly the same filters on the same relay share one wire request: the second
reuses the first's subscription id, both are updated to the same facts together while each keeps its
own progress value to read, and the request closes when the last of them releases it.

A sent wire request is never rewritten in place to carry new demand. When one reader's filters
change, that reader moves to a new or another already-matching request — acquired before it releases
the old one — so a reader still relying on the old request is undisturbed, and that request stays
open until nothing references it.

The finished design goes further: a short debounce window combines new, not-necessarily-identical
requests into one union before anything is sent, and an already-sent broader request silently covers
a new narrower one instead of producing a new request. Exact-match sharing and the never-rewritten
rule are built; union, debounce and coverage across non-identical requests are not (§9).

### Authentication

Answering a relay's challenge is the receiving connection's own work. The app's contribution is
policy: which account to answer as, or whether to answer at all.

Signer availability does not gate whether the policy runs: a connection with no required account
asks it even when no signer is attached. The policy's own past answer on that connection does change
things — once it has declined a challenge on a connection with no required account, it is not asked
again there until that connection reconnects. What it may decide depends on which connection asked:
a connection that requires a specific account can be authenticated as that account or not at all,
while a connection with no required account lets the policy choose any account.

The design calls for an ordered chain of policies, asked in turn and asynchronously. Two outcomes
are different things. A policy that reaches no decision falls through, and the next policy is asked.
A policy that decides — authenticate as this account, or decline — ends the chain, and a decline is
as final there as an authentication. An app can close the chain with an explicit fallback so some
decision is always reached. Master builds none of this today (§9).

```
challenge arrives on a connection
        │
        ▼
policy 1 asked (async) ─ no decision ─► policy 2 asked ─ decides ─► done
        │                                   (authenticate or decline; an explicit fallback can
        │                                    close the chain so a decision is always reached)
   meanwhile: reads and writes on this connection are unaffected
        │
        ▼
on a decision to authenticate: the connection builds its AUTH event, fava-accounts signs it for the
account the policy named — on a connection that requires an account, only that account — and the
connection writes it
        │
        ▼
the relay's answer settles it. On success, every open REQ on that connection is written again under
its own id, and the sends that were waiting are written again too. On failure, the requests and
sends that were waiting on *this* challenge end with the relay's message; anything else open on
the connection is untouched.
```

| Question | Owner |
|---|---|
| which relays? | fava-routing |
| one connection's wire traffic and demands | that `Relay` |
| the set of relays an app holds | the relay registry |
| whether to authenticate, and as whom | the app's policy, run inside the connection |

## 7. Offline

Being offline is an ordinary state. An app with no network and a signer that is attached but
unavailable can publish: the intent is durable from acceptance, the event reaches the read level
unsigned through the same synchronous callback as any other event, and delivery continues when the
world allows it. Nothing in that path is a retry by the caller — each owner resumes when the input
it was waiting on changes.

Three limits follow from the same mechanics.

**A read's own rules still apply.** An offline-accepted event has to match the filter and satisfy
admission like anything else. An exclusive read admits it once one of the relays that read named is
among the event's own intended or observed relays; a publication with no destination yet has not
earned a place in that read.

**Confirmation comes from the relay.** `OK` true, or the event observed back from that relay (§5).

**A cache is one source of history, and it is never absent.** What it contributes depends on the
backend: a durable store such as SQLite keeps matching history across a restart; the bounded
in-memory LRU keeps none beyond the running process — the same gap an absent cache would have left.
Restored publications (§8) answer the same regardless of which backend is in use.

Reading the cache and writing to it fail independently. A cache query normally contributes two
things to a selection: event records, and supporting facts about the records the selection is
already working with — which of them a stored deletion covers, and which stored version of a
replaceable event is the newest. If a supporting `read_facts` returns `None`, the whole cache
contribution is dropped, including records already obtained. `Some(empty)` remains a successful
fact lookup. A failed record query returns an empty vector; a subsequent successful fact lookup
can still supply facts relevant to additional records. The caller sees no error, and the cache
owner counts the failure. A failed write is counted the same
way, and each later read still succeeds or fails on its own terms.

What a queued cache write does guarantee, within a running process: fava-events hands the adapter exactly
the records and retirements it decided to keep, in the order it decided them, and that handoff
neither blocks fava-events nor calls back into it. The write happens later, on its own worker, strictly
in submission order, and a failed write is recorded locally while the worker continues with later
submissions. That is a guarantee about ordering and loss inside a live process — not about the
adapter's write atomicity, and not about surviving a crash. The durable publication store is a
different owner with a different contract: its write failure is reported to the caller at the moment
of publishing (§5).

A full offline-to-delivered walkthrough:

```
airplane mode, signer attached but unavailable
  → publish("gm")                     accepted; enters the read level, unsigned
  → app process restarts              (still no network)
  → fava-publications reloads its store silently; reads query its unchanged records directly
  → signer becomes available          signature arrives; same id, now signed; re-emitted
  → network returns                   connections come up
  → routing finishes discovering      destinations committed
  → sends go out                      each relay's own answer settles its destination
```

| Observed | Supports | Does not support |
|---|---|---|
| `publish` returned | the intent is durable and survives a restart | that it reached any relay |
| the event is visible in a read | it exists, with whatever author, content and signature it has now | that it was delivered anywhere |
| the event is signed | a signer answered successfully | that any relay has seen it |
| a destination is committed | routing or the scope chose that relay | that the send started or finished |
| a relay answered `Accepted` | that one relay has it | that any other relay does |
| a relay's `EOSE` arrived | that relay finished replaying its backlog for that request | that the request found everything that exists, or that a publication reached that relay |

## 8. Starting and restoring

fava2 persists nothing of its own. What comes back after a restart comes from the app: its accounts
and signers, its required event-cache backend (SQLite for durable history, or the bounded in-memory
LRU for none beyond the running process), a publication store, and its routers. Building `Fava`
again assembles fresh owners exactly as in §1 — restart is the start path.

**Accounts come from the app.** fava-accounts remembers nothing between runs; an app that wants the same
accounts back adds each key and attaches each signer again, with the calls it used the first time.

**Publication state comes from its store.** fava-publications is built during `Fava::new`, and it loads every
record its adapter kept and calls the shared synchronous callback with each one, in order, right
there during construction. Each call reaches fava-events inline, the same as any other record, so a
restored publication is visible through the ordinary read path before `Fava::new` returns. The
facts those records carry — destinations already committed, answers already received — are real
facts and are not redone. What resumes is the work still outstanding: a signature not yet obtained
is asked for again, a route not yet finished keeps discovering, a send with no answer is retried.
Nothing replays an exchange that already happened, and nothing fabricates an answer never received.
Which records a store keeps at all — whether it prunes a finished publication — is that adapter's
retention policy.

```
app supplies: accounts/signers, a required event-cache backend, publication store, routers
        │
        ▼
Fava::new                                                                    (§1)
   │  owners and the one synchronous callback are built
   │  fava-publications loads every retained record and calls the callback with each one, in order
   ▼
reads already see restored publications the ordinary way, before Fava::new returns
   │
   ▼
only the work still outstanding resumes: signing / routing / sending
```

fava-accounts and signers, subscriptions, routes and relay connections do not exist once a process ends,
and are asked for again on the next one. Whether the cache's contents survive a crash is the
backend's question: the SQLite adapter's do, the bounded in-memory LRU's never do. Durable
publication intent is the one thing restart is built around.

## 9. Implementation status

**Settled design, not built yet:**

- **The relay registry as its own crate (§1, §6).** Creation and lifetime of the relay set belong
  there, separate from the connection owner and from the assembly. Today the registry is a map
  inside `fava`'s assembly code.
- **One asynchronous, scope-respecting signing door for app operations.** A signer can take real
  time or be temporarily unavailable, and an app operation should be able to wait for one. Today
  `Scoped::sign` fails immediately when no signer is available. The waiting mechanism itself already
  exists and is public — `FavaAccounts::wait_and_sign` — with fava-publications as its one current consumer,
  for its own delivery; what is missing is a scope-respecting operation on `Scoped` built on it.
- **The ordered, asynchronous AUTH policy chain (§6).** Master has no authentication handling at
  all: no challenge handling, no policy, nothing for it in the wire protocol.
- **Debounce, union and coverage across non-identical requests on one relay (§6).** Identical
  requests already share one wire request and its progress; combining different-but-overlapping
  requests before sending, and letting an already-sent broader request cover a narrower one, are not
  built.
- **A signing-failure fact, a live view over publication facts, and a stop facade (§5).**
  `signed_event` discards a signing `Err` outright today, so there is no internal fact to expose,
  let alone a surface for one. The required fact is a runtime one — distinct from the durable
  intent and from any relay answer, not itself a persistence guarantee. `Scoped::publication(id)`
  already gives a one-shot snapshot of targets, answers, `routing_finished` and `stopped`; a live,
  wake-driven view over the same facts has not landed, and neither has an app-facing door for
  `FavaPublications::stop`.

**Undecided:**

- `Fava::relay(url, required_account)` is today's getter for a single `Relay` (§6). Whether that
  call, or a different one, survives once the registry moves to its own crate is unsettled; the
  ownership split itself is settled.
- The shape of a batch of events arriving together at fava-events' admission boundary (§3, §5), and how a
  non-validation error in such a batch is reported.
