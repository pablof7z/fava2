# Architecture overview

fava2 is a Nostr client library an app embeds. The app supplies two different kinds of thing: the
runtime pieces fava2 does not own — accounts and their signers, a transport — and the stores that
carry data across a restart, a publication store and an event cache if the app wants local history.
fava2 supplies the owners that turn an app call into relay traffic and relay traffic back into state
the app can watch.

The design rests on four mechanisms:

- **One scope per operation.** An app resolves a scope once and gets a handle; signing, publishing,
  queries, counts and live reads are all methods on that handle, and each one takes its account and
  its relays from the scope rather than from the call.
- **One event level.** Every read of every shape resolves against the same selection, and
  `fava-events` is the only owner that decides what is in it.
- **One record sink.** Everything that produces events — a relay connection receiving an `EVENT`, a
  publication being accepted — hands a full event record to one shared sink that `fava` builds at
  assembly time. A single drain feeds those records into Events, one at a time, in arrival order.
- **One way to observe a value.** A subscription's results, a connection's state, a route's
  destinations, a publication's answers: each is a live value read with the same two calls,
  `snapshot()` for the current value and `changed()` to wait for the next wake.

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
| `fava-events` | the event level: selection, replacement, deletion, expiry, counts, and relay admission. Its only notion of a relay is a URL in a record's relay map | event-model, live, the cache boundary |
| `fava-event-store` (with an adapter such as `fava-event-store-sqlite`) | physical persistence of the records Events decided to keep | event-model |
| `fava-accounts` | known accounts, the current account, attached signers, and signing — the one signing door, for publications and relay AUTH events alike | live |
| `fava-routing` | which relays answer a read or a publish | event-model, live |
| `fava-subscriptions` | a live read's relay demand, that demand's progress, and the read's lifetime | events, event-model, relay, routing, scope, live |
| `fava-publications` | durable publish intent, its destinations, and each destination's answer | accounts, event-model, relay, routing, scope |
| `fava-relay` | one connection: its wire traffic, its REQs and their progress, its sends, its AUTH, its NIP-11 document, its connected state | event-model, live |
| the relay registry | creation and lifetime of the set of relays an app holds | — |
| `fava` | assembly and its lifecycle: it builds each owner once, holds the record sink, the relay map, the configured defaults and the shutdown state, and forwards every call. No domain state | all of the above |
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
    ┌────┬────┼────┬──────┬────────┬───────────┐
    ▼    ▼    ▼    ▼      ▼        ▼           ▼
accounts events routing subscriptions publications relay (+ relay registry)
    │    │    │    │      │        │           │
    └────┴────┴────┴──────┴────────┴───────────┘
                      │
                      ▼
   fava-event-model · fava-live · fava-scope     (leaves — anything above may know these)
```

Dependencies point down. `fava-events`' own dependencies are event-model, live and the cache
boundary; relay, routing and publications sit beside it rather than beneath it.

### What `Fava::new` does, in order

1. Create one unbounded channel and one sink function over it — the single path any producer uses to
   hand a full event record to Events.
2. Build `Events` over the optional cache the app supplied.
3. Build `Accounts` and `Routing`, both empty: accounts and routers are added afterwards.
4. Build the relay registry — a map keyed by `(relay URL, required account)` — and a closure that
   creates a `Relay` on first use and hands it that same sink.
5. Build `Subscriptions` with Events, Routing and that relay-creating closure.
6. Build `Publications` with Accounts, Routing, the same relay-creating closure, and the same sink.
7. Start one background thread that drains the channel into `Events::update`, one record at a time,
   in arrival order.

The app then installs its routers on `fava.routing()` and starts operating.

## 2. A scope is one operation's context

A scope resolves three things: which account acts, whether relay work happens and on which relays,
and whether a read takes a cache snapshot. An app resolves it once with `scoped` and then calls
operations on the handle it gets back.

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
| `cache` | whether a read takes a cache snapshot | relay deliveries are written to the cache regardless |

An exclusive set means two different things by direction. For a publish it is the complete
destination list. For a read it is the complete *network demand* — the relays this read will ask.

Admission is a separate set: which already-known records may appear in the result. For a read it is
the exclusive set together with `on_relays`, because a read can admit a record it already holds
locally without having asked a relay for it.

`cache: false` removes one contributor from one read, its own cache snapshot. Direct records and
every attached source still answer, under the same admission rule as always.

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
app: scoped.subscribe(filters)
  │
  ├─ fava-subscriptions → Events::observe(filters, cache, admitted relays)
  │      a retained observation; one cache snapshot is taken now, for this read
  │
  ├─ fava-subscriptions → Routing::route(read request)        (when the scope leaves routers on)
  │      destinations, answered from memory, growing later as routers learn more
  │
  └─ for each relay in the scope's work set and each routed destination:
         fava-relay → Relay::request(filters)
              a REQ demand on that one connection, plus a live progress value
                │
                ▼  connection up: the REQ is written; the relay replays its backlog
                │
           EOSE ──► that REQ's progress gains eose = true   (this request, this relay)
                │
           EVENT ─► the signature is verified here, at this edge, and nowhere else
                │
                ▼  record: the event body plus { this relay URL: observed-at }
            one shared record sink
                │
                ▼
    fava's drain thread → Events::update(record)
                │
         body merged by id, relay facts accumulated, a cache write queued
                │
                ▼
         every matching observation re-reduces and wakes
                │
                ▼
app: let mut records = subscription.records();   bind the view once, then
         records.snapshot()                       read the current value
         records.changed().await                  wait for the next wake on this view
```

An event arriving from a relay is verified on the connection that received it, before it reaches
anything else, and nothing downstream checks it again.

### One selection, one owner

`fava-events` owns the complete admission model: NIP-01 matching, replaceable and addressable
replacement, NIP-09 deletion, NIP-40 expiry, and — counting being matching without returning the
matches — counts. A one-shot `query` or `count` goes straight to Events; a live `subscribe` goes
through Subscriptions, which owns the demand, its progress and the read's lifetime. Both arrive at
the same selection.

```
one-shot (query / count)          live (subscribe)
        │                                │
        ▼                                ▼
  straight to Events          Subscriptions: relay demand + progress
        │                                │
        └──────────────┬─────────────────┘
                       ▼
     Events: one combined selection over
       · direct records (relay input and publications, already merged)
       · every attached read-only source
       · this call's own one-time cache snapshot
                       │
                       ▼
       reduce once: replace / delete / expire
                       │
                       ▼
       admit by the record's relay-fact map
                       │
                       ▼
       apply each filter's limit   (a count drops the limits)
```

| Rule | Owner |
|---|---|
| NIP-01 matching | Events |
| replaceable/addressable replacement | Events |
| NIP-09 deletion | Events |
| NIP-40 expiry | Events |
| counts | Events — the same selection, limits removed |
| relay admission | Events, driven by the resolved scope |
| a live read's demand, progress and lifetime | Subscriptions |

### Where a record came from

An event record is a body plus one map of relay facts, and that map is the whole provenance
vocabulary. Admission is an intersection against it.

| Relay fact | Meaning | Ordinary read | Exclusive read naming that relay |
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
2. **Signed.** The same id, now with a signature, replaces the body in place. Matching reads see an
   ordinary update.
3. **Observed at a relay.** That relay answers `OK` true for the send, or the event turns up in a
   REQ result from it. Either way that relay's fact moves from intended to observed, stamped with
   the time, and the body does not change.

An intention never erases an observation, and a newer body never discards a relay fact it does not
contradict. The combination only adds information.

### Ephemeral events

Ephemeral events (NIP-01's 20000–29999 range) never enter the retained level. They are not returned
by a later `query`, not counted, and not written to the cache. Each one is delivered once, through a
per-read occurrence queue.

The difference for a reader is catching up. A retained value has a current state: re-reading its
snapshot gives the latest result however many wakes were missed. An occurrence has no current state,
so each one is drained from the queue individually. Queuing and wake delivery are separate, so the
queue holds everything that arrived until it is drained — a coalesced wake means several occurrences
are waiting, never that one was dropped.

### The cache as one contributor

The cache sits behind the selection and is optional. An app that supplies none gets the full read
model and loses one thing: records that the cache retained from before this process started.
Restored publications (§8) come from the publication store, and any other attached source answers
from its own knowledge, so both answer identically with or without a cache.

One cache read contributes candidate records and supporting facts about the records in hand —
stored deletions, and the newest stored version of a replaceable event. If any part of that read
fails, the whole contribution is dropped and the selection proceeds without it (§7).

## 4. Observing a value

One producer holds one current immutable value. Any number of views observe it. A wake carries no
payload: it says only "read again". A value derived from other live values — a subscription's
results, a follow set, a route's destinations, a REQ's progress, a publication's facts — is itself a
live value, read with the same two calls. No owner needs a notification type of its own, and no
owner tracks who is listening.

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
fresh view each time — `subscription.records().changed()` in a loop — arms a new cursor each round
and can step over a wake that landed in between. Bind the view once, then alternate `snapshot()` and
`changed()` on it.

A producer finishes its transition and releases its lock before any wake or any retired value's
destructor runs, so code woken about a value can turn around and read it without deadlocking.

Keeping the underlying work alive is a separate, opt-in thing rather than a property of every live
value. A view can carry a registration on the work that feeds it, and the views an app gets from a
subscription do: `records()` and `demands()` hand back views holding the subscription's own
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
| a publication's facts | its destinations or one destination's answer changed |

Ephemeral occurrences (§3) are read differently: the wake is the same, but what is read is a queue
to drain rather than a coalesced current state.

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
before it gets that far in three cases: the scope offers no delivery path at all, the publication
store fails to write the record, or the assembly has already shut down (§8).

From acceptance, three things proceed independently and in whatever order the world allows.

```
accept                   durable record; the scope's relays stamped as intentions; no network yet
  │
  ├─ emitted on the record sink  ──►  reaches Events through the ordinary drain  ──►  visible to
  │                                   every matching read, unsigned if that is what it is
  │
  ├─ ask Accounts for a signature, and wait if no signer is available
  │        │
  │        ▼
  │   signature arrives  ──►  body replaced in place, same id  ──►  re-emitted, re-visible
  │
  └─ ask Routing; destinations grow as routers learn more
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
which Accounts attaches to the event as it stands. A locally produced signature is not verified;
verification happens on a relay connection, over events arriving from that relay (§3).

A signing attempt that returns an error — a signer that declined, or a remote signer that could not
be reached — is a runtime fact about that one attempt. It changes neither the durable intent nor any
destination's answer, and it never occupies an answer slot. No retry policy follows from it.
Accounts and Publications track it apart from any relay's answer; the interface an app reads it
through has not landed (§9).

| State | Meaning | What an app sees |
|---|---|---|
| not yet asked | the publication has not needed a signature yet (unusual — acceptance asks immediately) | an unsigned event, visible |
| asked, waiting | the attached signer is not available right now | an unsigned event, visible, no error |
| asked, answered with an error | the signer declined, or a remote signer could not be reached | a distinct signing-failure fact, internal today (§9) |
| stopped or cancelled | the app ended the publication | that publication's destinations and answers stop changing, and what it had stays. The *event's* relay facts are separate (§3) and can still gain an observation — a relay delivering it after all, another subscription seeing it |
| signed, then refused | the event has a signature and one relay said no | that one destination's answer is `Refused{message}` |

Publication facts are observed through the same live mechanism as everything else (§4).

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

### One sink, two producers

Relay connections and Publications both reach Events only through the shared sink, by emitting a
full record on it. A connection emits a verified inbound event; Publications emits on acceptance and
again on every later change — a signature arriving, a destination's answer landing. One background
thread drains the sink into `Events::update`, one record at a time, in arrival order.

That hop is asynchronous, so an open observer has not necessarily seen the record the instant
`publish` returns. It will, shortly, through the ordinary update path.

## 6. Reaching relays

Three owners stand between an operation and a socket.

### Routing answers from memory

Routing runs the app's installed routers, in install order, in one pass, entirely from memory. It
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
    Outbox   → B1  (bob's relay list is already cached)
    Fallback → F   (alice is uncovered so far)
    route: {B1, F}                    — usable now; a read places its demands

... alice's relay list arrives ...

pass 2 (the route wakes):
    Outbox   → A1 {alice}, B1 {bob}
    Fallback → nothing left uncovered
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

Those are three connections to one URL, each with its own demand and its own lifetime, closing when
the last thing holding it releases. The object with that identity owns everything about that one
connection: wire traffic, REQs and their progress, sends, its NIP-11 document, its connected state.

A connection with no required account can still end up authenticated: when it is challenged, the
policy may authenticate it as an account of its own choosing. A required account constrains *which*
account a connection can authenticate as; whether it authenticates at all is the policy's decision
(see Authentication below).

Observing a connection is passive. Reading its connected state or its NIP-11 document places no
demand and opens no connection. And `connected` tracks physical completion rather than the start of
an attempt: it stays true across a failed write, a stall or a read failure until that attempt has
actually finished.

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
   meanwhile: reads, writes and shutdown on this connection are unaffected
        │
        ▼
on a decision to authenticate: the connection builds its AUTH event, Accounts signs it for the
account the policy named — on a connection that requires an account, only that account — and the
connection writes it
        │
        ▼
the relay's answer settles it. On success, every open REQ on that connection is written again under
its own id, and the counts and sends that were waiting are written again too. On failure, the
requests, counts and sends that were waiting on *this* challenge end with the relay's message;
anything else open on the connection is untouched.
```

| Question | Owner |
|---|---|
| which relays? | Routing |
| one connection's wire traffic and demands | that `Relay` |
| the set of relays an app holds | the relay registry |
| whether to authenticate, and as whom | the app's policy, run inside the connection |

## 7. Offline

Being offline is an ordinary state. An app with no network and a signer that is attached but
unavailable can publish: the intent is durable from acceptance, the event reaches the read level
unsigned through the same asynchronous sink as any other event, and delivery continues when the
world allows it. Nothing in that path is a retry by the caller — each owner resumes when the input
it was waiting on changes.

Three limits follow from the same mechanics.

**A read's own rules still apply.** An offline-accepted event has to match the filter and satisfy
admission like anything else. An exclusive read admits it once one of the relays that read named is
among the event's own intended or observed relays; a publication with no destination yet has not
earned a place in that read.

**Confirmation takes a relay fact.** `OK` true, or the event observed back from that relay (§5).

**A cache is one source of history.** Without one, a read loses what the cache would have
contributed: records from before this process's own memory. Restored publications (§8) and other
attached sources answer the same either way.

Reading the cache and writing to it fail independently. A cache read normally contributes two
things to a selection: candidate records, and supporting facts about the records the selection is
already working with — which of them a stored deletion covers, and which stored version of a
replaceable event is the newest. A failed read contributes neither of those. It is all or nothing,
including when part of the read had already succeeded: if the candidate records came back and the
supporting read then failed, the whole contribution is dropped rather than passed on in part. The
caller sees no error, and the cache owner counts the failure. A failed write is counted the same
way, and each later read still succeeds or fails on its own terms.

What a queued cache write does guarantee, within a running process: Events hands the adapter exactly
the records and retirements it decided to keep, in the order it decided them, and that handoff
neither blocks Events nor calls back into it. The write happens later, on its own worker, strictly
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
  → Publications reloads its store; re-emits the record; reads see it again, unchanged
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

## 8. Starting, restoring, stopping

fava2 persists nothing of its own. What comes back after a restart comes from the app: its accounts
and signers, a cache adapter if it wants local history, a publication store, and its routers.
Building `Fava` again assembles fresh owners and a fresh drain exactly as in §1 — restart is the
start path.

**Accounts come from the app.** Accounts remembers nothing between runs; an app that wants the same
accounts back adds each key and attaches each signer again, with the calls it used the first time.

**Publications come from its store.** Publications is built during `Fava::new`, and it loads every
record its adapter kept and re-emits each one in full on the shared sink right there, before the
drain thread exists. The sink is unbounded, so those records wait in it in order and reach Events as
soon as the drain starts; a restored publication becomes visible through the ordinary read path. The
facts those records carry — destinations already committed, answers already received — are real
facts and are not redone. What resumes is the work still outstanding: a signature not yet obtained
is asked for again, a route not yet finished keeps discovering, a send with no answer is retried.
Nothing replays an exchange that already happened, and nothing fabricates an answer never received.
Which records a store keeps at all — whether it prunes a finished publication — is that adapter's
retention policy.

```
app supplies: accounts/signers, cache adapter (optional), publication store, routers
        │
        ▼
Fava::new                                                                    (§1)
   │  owners and the one record sink are built
   │  Publications loads every retained record and re-emits it on the sink
   │  the drain thread starts and takes those records in the order they were enqueued
   ▼
reads see restored publications the ordinary way
   │
   ▼
only the work still outstanding resumes: signing / routing / sending
```

**Shutdown is explicit, and it is one shared completion.** Calling it closes admission at once — no
further relay is created, no further publication accepted — and the future it returns resolves once
every owner has finished stopping. That result is retained, so calling shutdown twice, or awaiting
it from two places, gives every caller the same single completion rather than a second attempt. The
immediate cleanup — releasing retained demand handles, closing what can close right away — happens
as part of *calling* shutdown: a caller that drops the returned future leaves no cleanup undone and
only misses learning when the rest finished.

```
shutdown() called
        │
        ▼
admission closes at once (new work refused from here on)
        │
        ▼
stop and wait for: Publications → Subscriptions → every relay → Routing → Accounts
        │
        ▼
drain whatever is still in the record channel; stop that thread
        │
        ▼
close Events last — every other owner may have been handing it records until now
        │
        ▼
shutdown() resolves — every awaiter, present and future, sees this one completion
```

Events closes last because every other owner can hand it records right up until it stops. A relay
send that has not heard back when shutdown reaches it resolves with no answer, never a manufactured
refusal: a refusal is something a relay states.

Accounts and signers, subscriptions, routes and relay connections do not exist once a process ends,
and are asked for again on the next one. Whether the optional cache's contents survive a crash is
the adapter's question. Durable publication intent is the one thing restart is built around.

## 9. Implementation status

**Settled design, not built yet:**

- **The relay registry as its own crate (§1, §6).** Creation and lifetime of the relay set belong
  there, separate from the connection owner and from the assembly. Today the registry is a map
  inside `fava`'s assembly code.
- **One asynchronous, scope-respecting signing door for app operations.** A signer can take real
  time or be temporarily unavailable, and an app operation should be able to wait for one. Today the
  scoped handle's `sign` fails immediately when no signer is available; the waiting path exists but
  only inside Publications, for its own delivery.
- **The ordered, asynchronous AUTH policy chain (§6).** Master has no authentication handling at
  all: no challenge handling, no policy, nothing for it in the wire protocol.
- **Debounce, union and coverage across non-identical requests on one relay (§6).** Identical
  requests already share one wire request and its progress; combining different-but-overlapping
  requests before sending, and letting an already-sent broader request cover a narrower one, are not
  built.
- **The app-facing surface for publication facts (§5).** The facts are settled — durable intent,
  distinct per-destination answers, a signing failure as its own fact separate from waiting and from
  a relay's refusal — and the internal mechanism already keeps them apart. The interface an app
  reads them through has not landed.

**Undecided:**

- Which call an app uses to obtain a single `Relay` once the registry moves to its own crate (§1,
  §6). The ownership split is settled; this entry point is not.
- The shape of a batch of events arriving together at Events' admission boundary (§3, §5), and how a
  non-validation error in such a batch is reported.
