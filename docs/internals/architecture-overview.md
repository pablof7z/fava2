# Architecture overview

This guide answers one question: for someone working across fava2's crates, which owner is
responsible for what, and how does one app operation actually move between them? It describes the
finished design — what fava2 will be — at the depth an overview needs: responsibilities,
cross-crate dependencies, the flows an app causes, offline behavior, and lifecycle. It does not
cover how any one crate does its own job internally: no SQLite schema, no JSON file layout, no
WebSocket framing. Deeper guides, listed at the end, own that depth.

A small number of pieces described here as settled design are not built yet. Each is called out
where it comes up, and gathered again in §9.

## 1. How fava2 is assembled

fava2 is a set of owners that each hold exactly one fact and never ask each other about state they
don't own. An owner publishes its current value and reacts to changes in the values it depends on;
nothing polls. The point of this shape is containment: a part that turns out wrong can be rewritten
without dragging the rest of the system with it, and a caller never has to understand *why* its
work isn't finished — only that it isn't yet. `publish` is the clearest example: it knows it wants
one event on one relay, and nothing about whether a signer exists, whether the connection is up, or
whether the relay demanded authentication. When each of those resolves, the work resumes on its own.

`fava` itself is the assembly, not another owner. It builds every owner once, wires them together,
and forwards each call to whichever owner answers it. It holds no domain state of its own. Protocol
crates (`fava-follows`, and future ones for other kinds) sit *above* this surface and consume it
exactly the way an app does. Router crates are consumers too, but not uniformly through the same
door: `fava-router-outbox` is built on the full `fava` surface, the same scoped reads an app would
use; `fava-router-fallback` needs nothing but the lower-level routing engine (`fava-routing`) and
only touches `fava` at all in its own tests. Either way the dependency points down, never back.

### Ownership map

| Owner | Holds | Depends on | Never does |
|---|---|---|---|
| `fava-live` | one current value per producer, and views over it | nothing in fava2 | know what it's a value *of* |
| `fava-event-model` | the `Event`/`EventRecord` shapes and the shared Nostr rules (replacement, deletion, expiry) | nothing in fava2 | run anything — it's types and pure functions |
| `fava-scope` | the shape of an operation's context (`Scope`/`Sources`) | nothing in fava2 | run anything; it owns no runtime |
| `fava-events` | which events are useful: matching, replacement, deletion, expiry, counts — the one event level | event-model, the optional cache boundary, live | validate an event, or know about a relay as anything more than a plain URL in a record's relay map — no connection, no socket, no routing or publications knowledge |
| the event cache boundary (`fava-event-store`, with an adapter such as `fava-event-store-sqlite`) | physical persistence of records Events has already decided to keep | event-model | decide what's useful, or let a physical failure reach a reader |
| `fava-accounts` | known accounts, the current account, attached signers, signing | live | persist anything across a restart |
| `fava-routing` | which relays answer a read or a publish, as a generic engine | event-model, live | touch the network or the disk itself |
| `fava-subscriptions` | read *demand*, its progress, and its lifetime | events, event-model, relay, routing, scope, live | decide what matches — that's Events' |
| `fava-publications` | durable publish intent, destinations, and each destination's answer | accounts, event-model, relay, routing, scope | call Events directly, or become a source Events reads from |
| `fava-relay` | one connection's wire traffic, its REQs and their progress, its AUTH, its NIP-11 document | event-model, live | know Events, routing, or publications exist |
| the relay-pool concern | registry, creation, and lifetime of the set of relays an app holds | — | hold a connection or place demand on one — that's each relay's job |
| `fava` | assembly only: builds every owner above once and forwards calls | all of the above | hold domain state |
| router crates (`fava-router-outbox`, `fava-router-fallback`) | one router's own relay-selection logic | `fava` (Outbox) *or* `fava-routing` alone (Fallback) — not uniformly the same door | require `fava-routing` or any sibling crate to know they exist |
| `fava-follows` (and future protocol crates) | one protocol's own logic, built from the surface above | `fava` | require any sibling crate to know it exists |

Two things in that table are worth being explicit about because the written design and what's built
today disagree:

- **The relay-pool concern is its own crate in the design.** Registry, creation, and lifetime of
  the set of relays an app holds belong there, not inside `fava` and not inside `fava-relay`. Today
  that registry lives inside `fava`'s own assembly code — workable, but not where it's supposed to
  end up. It is still true, in both the current and the target shape, that connection *demand* (who
  needs this relay connected right now) belongs to each relay, not to the registry.
- One placement question is still open: once the registry moves to its own crate, which call an
  app actually uses to get a `Relay` for a given URL and account is not decided. That's narrower
  than it sounds — the ownership split above it is settled; only that one entry point isn't.

### Which way knowledge flows

```
fava-follows, fava-router-outbox  ──►  fava
fava-router-fallback              ──►  fava-routing      (fava itself only in its own tests)

             fava
    ┌────┬────┼────┬──────┬────────┬───────────┐
    ▼    ▼    ▼    ▼      ▼        ▼           ▼
accounts events routing subscriptions publications relay (+ relay pool)
    │    │    │    │      │        │           │
    └────┴────┴────┴──────┴────────┴───────────┘
                      │
                      ▼
   fava-event-model · fava-live · fava-scope     (leaves — everything above may know these)
```

Nothing below `fava` imports anything above it. `fava-events`, in particular, does not depend on
relay, routing, or publications — it only knows event-model and the optional cache boundary. Not
every router needs the full assembly either: `fava-router-fallback` is built directly on the
routing engine and brings in `fava` only for its own tests, so "routers consume `fava`" is true of
`fava-router-outbox` but not a blanket rule.

### What `Fava::new` actually does, in order

1. Create one unbounded channel and one sink function over it — the single path any producer uses
   to hand a full event record to Events.
2. Build `Events`, over the optional cache the app supplied.
3. Build `Accounts` and `Routing` (both start empty — accounts and routers are added after).
4. Build the relay registry: an empty map keyed by `(relay URL, required account)`, plus a closure
   that creates a `Relay` on first use and hands it that same sink.
5. Build `Subscriptions`, giving it Events, Routing, and that relay-creating closure.
6. Build `Publications`, giving it Accounts, Routing, the same relay-creating closure, and the same
   sink Events will be fed through.
7. Start one background thread that drains the channel into `Events`' update call, one record at a
   time, in the order records arrived.

An app then installs its routers on `fava.routing()`, and is ready to operate.

## 2. One operation's context: the scope and the scoped handle

Every app operation — signing, publishing, a one-shot read, a count, a live read — carries a
resolved *scope*: which account acts, whether relay work happens at all and on which relays, and
whether reads consult the cache. There is exactly one way to supply that context. An app applies a
`Scope` and gets back a handle that carries it; every operation is a method on that handle. There
is no per-call relay argument, no account parameter, no "restricted sources" flag, and no separate
door for any one kind of read.

```rust
// Illustrative; the Scope shape and the call below it are real.
let bob_on_relay1 = fava.scoped(Scope {
    account: Update::set(Some(bob)),
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay1])),
        ..Default::default()
    },
});

let reactions = bob_on_relay1.subscribe(request);   // Subscription, returned directly — reads
                                                     // with Bob's account, relay1 plus whatever
                                                     // routers add. Binding it matters: dropping
                                                     // it immediately would release the read.
```

Publishing through this same handle is conceptual here rather than shown as a literal call: today's
`publish` takes a fully admitted `EventRecord`, the internal shape Events already understands, not
a plain builder — and this guide does not promise that staying the app-facing shape either. What's
settled is only the trace: *apply a scope once, then publish through the handle it returns, and the
account and relays it signs and sends with come from that scope, never from the call itself.*

`fava.default()` returns a handle over whatever scope the app has configured as its defaults, so
`fava.default().publish(...)` and a freshly scoped `fava.scoped(scope).publish(...)` run through
the exact same code — a default is just a scope an app didn't have to spell out again.

### What each field means

| Field | Decides | Does not decide |
|---|---|---|
| `account` | who signs, publishes, and answers a relay's AUTH challenge for this operation | which account is *current* — a scoped account never changes it |
| `relays` (on/off) | whether the operation does any relay work at all | which relays, if it's on |
| `on_relays` | relays to use in addition to whatever routers discover | — it's additive, never exclusive |
| `exclusive_relays` | the *entire* network work set for this operation; supplying it turns routers off | admission on its own — see below |
| `cache` | whether a *read* consults stored history | writes: a successful relay delivery is cached regardless of this flag |

Two of those rows deserve a sentence more. `cache` is a read-only switch — turning it off for one
operation removes exactly one contributor to that operation's result (its own cache snapshot);
direct records and relay-sourced events still take part, under the same admission rule as always.
And `exclusive_relays` controls two different things depending on direction: for a *publish* it is
the complete destination set, full stop. For a *read* it's the network demand, but *admission* —
which already-known records are allowed to show up — is the union of the exclusive set and
`on_relays`, because a read can admit something it already has locally without having asked a relay
for it.

### A scope reaches the reads it causes, including inside a helper

If an operation's scope is `{account: bob, relays: [relay1, relay2]}` and that operation internally
needs another read — a protocol helper resolving a follow list, say — that inner read runs under
the *same* scope, not under the app's shared defaults. This is deliberate, not incidental: a
subscribe that asks for Bob's reactions, filtered by Bob's follow list, is one operation, and an app
should not have to separately scope the follow-list lookup hiding inside it.

The mechanism is unglamorous and already in use: a helper that needs to read takes the caller's
scoped handle as a parameter, and opens its own read on it.

```text
fn follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) -> Live<BTreeSet<PublicKey>>
```

That's `fava-follows`' real signature, not an illustration — the point to notice is the first
parameter: it takes the caller's scoped handle and opens its own subscription through it, not
through `&Fava` or a separate default.

That's the whole requirement: an operation's scope reaches the reads *it* causes while fulfilling
itself. It is not a claim that some other, independently created live value gets retroactively
rebound to a different scope later — a `Live` set built once and simply handed in as a filter input
keeps whatever scope created it.

### What is deliberately not a parameter

- A relay argument on `query`, `count`, `subscribe`, or `publish` — relays are scope, not a call
  argument.
- An account argument on any operation — same reason.
- A separate `watch` call with its own code path. If a name like that exists at all, it can only be
  sugar that sets `relays: false` on an otherwise ordinary read; there is exactly one read path,
  with or without relay work.
- A "restricted sources" flag distinct from scope — asking to read only from certain relays is what
  `exclusive_relays` already is.

## 3. The read: one event level, one matching owner

Every read, of every shape, resolves against one level of events, and exactly one owner decides
what's in it. `fava-events` owns the complete set of Nostr admission rules: NIP-01 matching,
replaceable/addressable replacement, NIP-09 deletion, NIP-40 expiry — and, because counting is just
matching without returning the matches, counts as well. Nothing downstream of Events re-derives any
of those rules, and nothing upstream of it decides them either: whichever edge receives an event
(today, a relay connection) is the one place that checks it before it enters, and after that no
layer checks it again. A relay connection admits an inbound event only once its signature verifies;
that is the one check, at the one edge, and it's the reason nothing later re-verifies anything.

An event record is a body plus one map of relay facts, and that map is the entire vocabulary
anything needs for "where did this come from": a relay absent from the map is simply unknown to
this record; a relay present with no time attached is *intended* (someone meant to publish there);
a relay present with a time is *observed* (it actually came back from there). Read admission is
just an intersection against that one map — which is why a publication's intended destination and a
relay's confirmed delivery are admitted by the same rule rather than two different ones.

| Relay fact | What it means | Admits under an ordinary read | Admits under an exclusive read naming that relay |
|---|---|---|---|
| absent | unknown to this record | yes (no restriction) | no |
| present, no time | intended — someone meant to send it there | yes | yes |
| present, with a time | observed — it actually arrived from there | yes | yes |

### How a read is served

```
app  →  scoped handle
            │
   one-shot (query / count)              live (subscribe)
            │                                   │
            ▼                                   ▼
      straight to Events                 Subscriptions: places relay
                                          demand, tracks its progress
            │                                   │
            └───────────────┬───────────────────┘
                             ▼
      Events: one combined selection over
        · direct records (local/relay input already merged)
        · every attached read-only source
        · the optional cache's one-time snapshot for this call
                             │
                             ▼
              reduce once (replace / delete / expire)
                             │
                             ▼
               admit by the relay-fact map above
                             │
                             ▼
                      apply each filter's limit
```

Both entry shapes — a one-shot `query`/`count` and a live `subscribe` — meet at exactly the same
selection. `fava-subscriptions` does not own matching; it owns the *demand* a live read places on
relays, that demand's progress, and the read's lifetime. Deciding what's in the result is Events',
full stop.

An event waiting for its signature is stored as an ordinary event whose signature field happens to
be absent — not a different type, not a placeholder value. Watching one id arrive three times makes
this concrete:

1. An app publishes offline. The record enters the level with no signature. Every matching read
   sees it, author and content included, signature absent.
2. A signer becomes available and signs it. The same id, now with a signature, replaces the body in
   place — matching reads see an ordinary update, exactly as they would for any edited record.
3. A relay accepts it and later a REQ turns up the same event again. The relay fact for that URL
   moves from intended to observed. Nothing about the body changes.

At every step, an intention never erases an observation, and a newer body never discards an older
relay fact it doesn't contradict — the combination only ever adds information.

Ephemeral events (NIP-01's 20000–29999 range) are the one deliberate exception to all of this: they
never enter the retained level at all, so they never show up in a later `query`, are never counted,
and are never written to the physical cache. Each one is delivered exactly once, through a separate
per-read occurrence queue rather than the retained "current state" a matching read otherwise
maintains. What's different from a retained record is how a reader catches up: re-reading a
retained value's current snapshot shows the latest state regardless of how many wakes were missed
in between, while an occurrence has no "current state" to re-read — each one has to be drained from
the queue individually. The queue itself keeps everything that arrived until it's drained; missing
a wake does not drop anything from it, since wake delivery and queuing are separate.

The physical cache sits behind this selection, not inside it, and it's optional. An app that
supplies none still gets the full read model; it only loses what *the cache specifically* would
have contributed — records retained by that cache from before this process started. Restored
publications (§8) and anything any other attached source already knows are unaffected: they answer
the same way with or without a cache. Turning the cache off for one operation (`cache: false`) removes
exactly one contributor to that operation's result — its own cache snapshot. Direct records and any
other attached source still answer, under the same admission rule as any other read. Turning the
cache off is never a write choice: a successful relay delivery is still cached, whatever that
operation's own read scope said.

**Who owns which rule**, for reference by the deeper guides:

| Rule | Owner |
|---|---|
| NIP-01 matching | Events |
| replaceable/addressable replacement | Events |
| NIP-09 deletion | Events |
| NIP-40 expiry | Events |
| counts | Events (same selection, limits removed) |
| relay admission (the fact-map intersection) | Events, driven by the resolved scope |
| read demand, progress, lifetime | Subscriptions |

## 4. The one way state is observed

Every changing value in fava2 is published the same way. One producer holds one current immutable
value; any number of views can observe it; and a wake carries no payload at all — it says only
"something may have changed, read again." A value derived from other live values (a subscription's
results, a follow set, a route's destinations, a connection's progress, a publication's facts) is
itself just another live value, read with the same two calls as everything else: `snapshot()` for
the current value, and `changed()` to wait for the next wake. This uniformity is why no owner needs
a bespoke notification type, and why no owner needs to track who's listening.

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
 reads     reads      reads      (back in on the same thread that woke them, if they want)
```

Two guarantees matter here: a producer finishes its own transition — the lock is released — *before*
any wake or any retired value's destructor runs, so a waker is free to turn around and read the
value it was just woken about without deadlocking. And a view can retain the work that feeds it
independent of whatever handle opened it, which is how a live read result stays alive after the code
that started it has gone out of scope — the value itself, not the caller, is what keeps the
underlying subscription open.

A derived value only does work when something actually reads it, and it re-checks that none of its
inputs moved while it was computing — so reading "Alice's follows minus Alice's mutes" during an
account switch can never produce a value that's half Alice's and half Bob's.

Wakes coalesce rather than queue: several changes landing before a reader gets around to it produce
exactly one wake, and reading after it always returns the current value, never a backlog of every
value in between. A producer that closes stops waking anyone further — a waiting `changed()` call
ends once no further wake can come — but the last value it ever held stays readable through
`snapshot()`, closed or not.

**Everything observed the same way:**

| What changes | What a change means |
|---|---|
| a subscription's results | the matching event set changed |
| a relay's connection state | it connected, disconnected, or reconnected |
| a REQ's progress | pending, active, or closed, plus whether it's EOSEd |
| a route's destinations | a router learned a new relay, or finished discovering |
| the current account, or any account's signer availability | the account picture changed |
| a publication's facts | its destinations or an answer changed |

No DTO or method name is promised by this table — only that each of these is observed through the
same mechanism, not six different ones. Ephemeral occurrences (§3) are the exception worth flagging
here: a wake still says "come read," but what's read is a queue to drain one event at a time, not a
coalesced current state. Occurrences stay queued until drained regardless of how many wakes were
missed — a missed wake loses nothing; it just means several occurrences are waiting the next time
the queue is drained.

The *capability* this enables is firm and shows up everywhere: a subscription whose filter is built
from a live input (the current account, a follow list) automatically tracks that input. When Alice
follows Dave, a subscription built on her follow list starts receiving Dave's events without the
app re-issuing anything; when she unfollows Eve, Eve's events are removed the same way. The exact
type used to express "this filter's author set is live" is an implementation detail; the behavior
is not.

## 5. Publishing: an accepted intent, then signing, then delivery

A publish call hands over one thing — the event — and nothing else. The account that signs it and
the relays it's for both come from the operation's scope, not from the call. What publishing
produces immediately is an **accepted intent**: a durable record holding the event, the
destinations it's meant for, and each destination's answer so far. "Accepted" is the word to hold
onto — it does not mean signed, sent, or confirmed, and producing it involves no network operation
at all. From the moment of acceptance, three things proceed independently, in whatever order the
world allows:

- The record enters the read level immediately, so the event is locally visible like any other
  event — unsigned, if that's what it is.
- Accounts is asked for a signature, and simply *waits* if no signer is available right now. Waiting
  is the ordinary state here, not a failure.
- Routing grows the set of destinations, and each destination is sent to as soon as the event
  carries a signature and that destination is committed — discovery of one recipient's relays never
  holds up sending to another's.

Delivery is only ever established by an actual fact from a relay. Nothing else — not the event's id,
not the fact that it was accepted, not a relay subscription's EOSE — stands in for that.

```
accept                         (durable record; destinations stamped as intentions; no network yet)
  │
  ├─ emitted on the record sink  ───────────────────────────────►  visible to every matching read
  │
  ├─ ask Accounts for a signature; wait if unavailable
  │        │
  │        ▼
  │   signature arrives  ──► body replaced in place, same id  ──►  re-emitted, re-visible
  │
  └─ ask Routing; destinations grow as routers learn more
           │
           ▼
     once a destination is committed *and* the event is signed:
           │
           ▼
      send to that relay  ──►  relay's own OK settles that one destination
                                  (Accepted{message} or Refused{message})
```

### Signing

Signing goes through Accounts, and only Accounts, for every publication and for a relay's AUTH
event alike. A signer is asked for a signature over an already-fixed payload and returns only a
signature string; Accounts attaches it, and nothing downstream — not Publications, not Events —
re-verifies that signature or compares the signer's returned body against what was asked for. This
is deliberate: the system checks a signature exactly once, at the edge where an event first enters,
and never again, including never again for a signature its own signer just produced.

A signing attempt that actually comes back with an error — including a remote signer that was asked
and could not be reached — is a distinct, momentary fact about that one attempt, not a durable state
written into the publication. It never gets recorded as if a relay had refused the event, because
only a relay's own answer can occupy a destination's answer, and it does not rewrite the publication
into some terminal "rejected by signing" state. This guide does not promise any particular retry
behavior, automatic or otherwise, after a signing error — only that the error itself is not confused
with a refusal, and does not foreclose the publication. Internally that distinction already holds:
asking for a signature and getting nothing back is handled as its own case, separate from a relay's
answer. Exposing it to an app as an observable, in-the-moment fact — rather than something only
visible by its absence — is the part that has not landed; see §9. Waiting for a signer that simply
isn't available yet is not a failure at all; a relay declining the event once it is signed, and an
app explicitly stopping the publication, are two more states that are easy to mix up with a signing
failure and are not one.

### Delivery facts

Only two things count as evidence about a destination, and both come from the relay itself:

- the relay's own `OK` answering `true` for that event, or
- the event actually observed coming back from that relay (a relay fact on the combined record,
  distinct from — but consistent with — the per-destination answer).

A relay's refusal is equally a fact; it's just not success. None of the following are evidence of
anything on their own: the event's id, an intended destination that hasn't been confirmed, a
committed-but-unsent destination, or a REQ's `EOSE`. A publication's own per-destination answers and
the combined record's relay observations are tracked as two distinct kinds of fact that happen to
usually agree — the publication knows what it asked and what came back for that ask; the event
record knows everything anyone has ever observed about that event, including from relays no
publication of this app's ever targeted.

### One sink, both producers

Relay connections and Publications are the two things in fava2 that hand events to Events, and they
both do it the same way: by emitting a full record onto the one shared, asynchronous sink `fava`
built at assembly time. There is no direct call from a relay connection into Events, and Publications
never becomes a source Events reads from — it emits on admission and again on every later change
(a signature arriving, a destination's answer landing), and a single background thread drains that
sink into Events, one record at a time, in arrival order. Because that hop is asynchronous, nothing
in this guide promises that the instant `publish` returns, every open observer has already seen the
new record — only that it will, shortly, through the ordinary update path like any other event.

### What an app can distinguish about signing, over time

| State | What it means | What an app sees |
|---|---|---|
| not yet asked | the publication hasn't needed a signature yet (unusual — admission asks right away) | unsigned event, visible |
| asked, waiting | the attached signer isn't available right now | unsigned event, visible, no error |
| asked, answered with an error | the signer was reached and declined, or a remote signer couldn't be reached | a distinct signing-failure fact, internally — not yet exposed as something an app observes directly (§9) |
| stopped or cancelled | the app ended the publication | that publication's own destinations and answers stop changing; what it had stays. The *event's* combined relay facts are a separate thing (§3) and can still gain an observation from elsewhere — a relay delivering it after all, or another subscription seeing it — even after this publication has stopped watching |
| signed, then refused by a relay | the event has a signature; one relay said no | that one destination's answer is `Refused{message}` |

### Publication facts, without naming an interface

Publication facts — the durable intent, and each destination's answer — are observed through the
same live mechanism as everything else in §4. An actual signing failure is a different, narrower
fact than those, for the reasons above. A reviewed direction for exposing this exists but has not
landed yet, so this guide deliberately names no specific type or method for it: doing so here would
commit to an interface the design doesn't need this guide to commit to. What's settled is the shape
of the facts; what's open is only their exact spelling.

## 6. Reaching relays: routing, connections, and authentication

Three separate owners stand between an operation and a socket, and none of them knows the others'
business.

**Routing** answers "which relays?" by running the app's installed routers, in the order the app
installed them, in one pass, entirely from memory — it never waits on the network or the disk to
produce an answer. That answer only grows: a router can add a destination later as it learns more
(a relay list arrives, a referenced event turns up), and anything already holding that route sees
the addition without asking again. A read or a send never waits for every router to finish; an
unfinished routing result is still usable the moment it has anything in it.

```rust
// crates/fava-router-outbox, real shape.
let outbox = Outbox::new(&fava, [indexer_relay], OutboxConfig::default());
fava.routing().install(Routers::new().with(outbox).with(fallback));
```

`Outbox` is a clean example of the "routers are consumers too" rule: it's built entirely out of two
ordinary scoped subscriptions of its own — one with relay work off, just watching selected relay
lists already in the cache; one with relay work on, against a fixed set of indexer relays, for
authors it hasn't resolved yet. Neither of those subscriptions is allowed to trigger routing itself,
which is what keeps router → subscription → routing from becoming a cycle.

A worked routing pass, three relays known over time, one slow lookup:

```
pass 1 (from memory, at route-open time):
    Outbox   → B1  (covers bob, whose list is already cached)
    Fallback → F   (covers alice, uncovered so far)
    route so far: {B1, F}             — already usable; a read places demands now

... Alice's relay list arrives ...

pass 2 (Outbox's `changes()` fires):
    Outbox   → A1 {alice}, B1 {bob}
    Fallback → nothing left uncovered
    route now: {A1, B1, F}            — A1 added; B1 and F were never removed
```

"Nothing is removed" describes *this* scenario — one route growing as routers learn more. It is not
a standing promise that a route never shrinks under any circumstance: if the operation's own filters
or account change, that's a different read with its own demands, and the old ones are released only
after the new ones are in place.

**A relay connection** is identified by exactly one thing: its URL plus the account its AUTH must
answer as, if any. The object with that identity owns everything about that one connection — its
wire traffic, its REQs and their progress, its sends, its NIP-11 document, its connected state. It
needs no knowledge that Events, routing, or publications exist at all. There are no per-event-author
sockets: a publication's author never, by itself, opens a connection.

| Scope | Connection | Demands it holds |
|---|---|---|
| no account named | `wss://relay.example`, unauthenticated | whatever REQs/sends ask for it with no account |
| `account: alice` | `wss://relay.example` as Alice | Alice's REQs and sends |
| `account: bob` | `wss://relay.example` as Bob | Bob's REQs and sends |

Those are three separate connections to the same URL, each with its own demand and its own
lifetime — closing when the last thing holding it releases. Merely observing a connection — reading
its connected state, or its NIP-11 document — is passive: it places no demand and opens no
connection of its own. And "connected" tracks actual physical completion, not the start of an
attempt: it stays true across a failed write, a stall, or a read failure until that one attempt has
actually finished, not from the first sign of trouble.

**Registry, creation, and lifetime** of that set of relays is a separate concern from any one
relay's own work, and belongs in its own crate rather than inside the connection owner or inside the
assembly (see §1's caveat about where it lives today).

**Request sharing, in part.** Two reads that end up wanting *exactly* the same filters on the same
relay already share one wire request today: the second one reuses the first's subscription id, and
the two are kept in sync — each still has its own `Value` to read progress from, but both are
updated to the same facts together — and the request only closes once the last of them releases it.
Once written, a wire request is never rewritten in place to take on new demand: if one reader's
filters change, that reader moves onto a new or another already-matching wire request, acquired
before it lets go of the old one, so any other reader still relying on the old request is
undisturbed by the change and the old request stays open until nothing references it anymore. What
the settled design also calls for, and what the current slice does not yet do, is the broader form:
debouncing a short window of new, not-necessarily-identical requests into one union before anything
is sent, and letting an already-sent *broader* request silently cover a new, *narrower* one instead
of writing anything new for it. Exact-match sharing and the never-rewritten rule are built; union,
debounce and coverage across non-identical requests are not yet.

**Authentication** is not a fourth owner crate — the wire mechanics of answering a challenge live
with the relay connection that received it, and the app's only contribution is policy. Signer
availability doesn't gate whether the policy runs at all: a connection with no required account asks
it even when the app has no signer attached. What does change its behavior is its own past answer
on that same connection: once it has declined a challenge with no required account, it isn't asked
again there until the connection reconnects — every challenge before that point reaches it, not
every challenge forever. What it can decide also depends on which connection asked: a connection
that requires a specific account can only be authenticated as that one account, or declined — the
policy has no freedom to pick someone else for it — while a connection with no required account lets
the policy choose any account it likes.

The design calls for an ordered chain of policies: each is asked in turn, asynchronously, and may
answer with a decision or decline to answer at all, in which case the next policy in the chain is
tried; the first real decision wins, and an app can end the chain with an explicit fallback. A
policy that's still thinking blocks nothing — the connection keeps reading and writing while it
waits, and shutdown proceeds regardless. **This chain is settled design that master does not build
at all today** — there is currently no authentication handling in the wire protocol or the
connection owner.

```
challenge arrives on a connection
        │
        ▼
policy 1 asked (async) ─ declines to answer ─► policy 2 asked ─ decides ─► done (or an explicit
        │                                                                   fallback ends the chain)
   (meanwhile: reads, writes, and shutdown on this connection are unaffected)
        │
        ▼
on a decision to authenticate: the relay builds its AUTH event, Accounts signs it for the
required account, the relay writes it
        │
        ▼
relay's own answer settles it: on success, every open request on that connection is written again;
on failure, only the requests, counts and sends that were actually waiting on *this* challenge end
with the relay's message — anything else still open on the connection is untouched
```

**Who owns what, reaching a relay:**

| Question | Owner |
|---|---|
| which relays? | Routing |
| this one connection's wire traffic and demands | that `Relay` |
| the set of relays an app holds | the relay-pool concern |
| whether to authenticate, and as whom | the app's policy, run inside the connection |

## 7. Offline-first: what holds without a network, and where the limits really are

fava2 treats being offline as an ordinary state, not an error path. An app can publish with no
network at all and a signer that's attached but temporarily unavailable — offline, say; the event
becomes visible, unsigned until that signer answers, in whatever reads it actually matches; and
publishing simply continues once the world allows it.
Entry into the read level happens through the same asynchronous record sink as any other event
(§5), and once there, the event still has to satisfy each read's own filter and relay admission like
anything else (§3) — a read with no interest in this author, or an exclusive read naming other
relays, simply won't show it; the rest of this section doesn't repeat that qualifier every time.
This follows directly from three things already described: intent is durable from the moment it's
accepted (§5), an unsigned event is an ordinary event that reads already know how to show (§3), and
resuming stalled work is an owner reacting to a changed input rather than a caller retrying anything
(§8).

The limits matter just as much, and they aren't separate rules either — they follow from the same
sections.

**Local acceptance is not confirmation.** Accepting a publish, and even delivering it to the read
level, establishes nothing about whether any relay has it. Confirmation needs an actual fact from a
relay: its own `OK` true, or the event genuinely observed back from it. A refusal is a fact too, and
it's a fact that isn't success. None of an id, a locally retained intention, or an `EOSE` establishes
anything on their own.

**Visibility still obeys the read's own admission rule.** An exclusive read — one that names
specific relays and wants nothing else — only admits a locally accepted event if one of *its*
intended or observed relays is among the ones the read named. Publishing something with no
destination yet, under an exclusive read somewhere else that doesn't name any relay this event is
headed for, does not make that event appear there. Bare local acceptance, on its own, is not a
reason for an exclusive read to admit anything.

**A cache is one source of history, not the only one.** Without one, a read loses exactly what a
cache would have contributed: older records from before this process's own memory. It does not lose
restored publications (§8 — those come back from the publication store, not the cache) or anything
any other attached source already knows; those keep answering under the same admission rule as
always. A cache is one way a process recovers plain relay-sourced history from before it started;
it is not the only way a process knows about anything old.

**Two independent failure stories, not one causal chain.** Reading the cache and writing to it fail
independently, and one does not cause the other's symptom. A read that fails contributes nothing to
*that* selection — an empty candidate set, exactly as if the cache had nothing, with no error
surfaced to the caller. A write that fails is counted at the cache owner, as its own separate
tally, and otherwise simply means that particular update didn't make it to disk this time; it does
not make any concurrent or later read return empty, and a later read failing is its own read's
problem, not evidence that an earlier write failed.

What an accepted submission *is* guaranteed, within a running process: Events hands the cache
exactly the records and retirements it already decided to keep, in the order it decided them, and
that queuing never blocks Events or calls back into it — the write happens later, on its own
worker, strictly in the order submissions arrived. None of that is a guarantee of physical
persistence or of surviving a crash, which this guide does not make either way; it only means that,
with the process alive, nothing queued is skipped or reordered, and a write that fails is recorded
as a failure locally, with the worker continuing to attempt later submissions in order — not a
guarantee that the backend itself stays atomic or immune to corruption. This is also not
the same story as the *durable publication store* (§5, §8), a different owner entirely, whose write
failure is reported straight back to the caller at the moment of publishing, not hidden as a silent
counter.

A full walkthrough, crossing nearly every section above:

```
airplane mode, signer attached but unavailable
  → publish("gm")                         accepted; enters the read level, unsigned
  → app process restarts                  (no network either way)
  → Publications reloads its store; re-emits the record; reads see it again, unchanged
  → signer becomes available              signature arrives; same id, now signed; re-emitted
  → network returns                       relay connections come up
  → routing finishes discovering          destinations committed
  → sends go out                          each relay's own answer settles its destination
```

| You observed… | You may conclude | You may not conclude |
|---|---|---|
| `publish` returned | the intent is durable and will survive a restart | it reached any relay |
| the event is visible in a read | it exists, with whatever author/content/signature it currently has | it's been delivered anywhere |
| the event is signed | a signer answered successfully | any relay has seen it |
| a destination is committed | routing (or an explicit scope) chose that relay | the send has started, or finished |
| a relay answered `Accepted` | that one relay has it | any other relay does |
| a relay's `EOSE` arrived | that relay finished replaying its backlog for that request | the request found everything that exists, or that any publication reached it |

## 8. Starting, restoring, and stopping

fava2 keeps no persistence of its own. Everything that comes back after a restart comes from the
app: its accounts and their signers, a cache adapter if it wants local history, a publication store,
and its routers. Building `Fava` again assembles fresh owners and a fresh drain exactly as in §1 —
restart is not a different code path from start.

**Accounts restore from the app.** Accounts remembers nothing between runs; an app that wants the
same accounts back adds each key and re-attaches each signer itself, the same calls it used the
first time.

**Publications restores from its own store.** On open, Publications loads every record its
adapter kept and re-emits each one, in full, on the same sink everything else uses — which is why a
restored publication becomes visible to reads through the perfectly ordinary read path, with no
restoration-specific read needed anywhere. The facts those records already carry — destinations
already committed, answers already received from a relay — are real facts and are not redone. What
resumes is only the work that's genuinely still outstanding: a signature not yet obtained is asked
for again; a route not yet finished keeps discovering; a send with no answer yet is retried. Nothing
here replays a network exchange that already happened, and nothing fabricates an answer that was
never actually received. Which records a store chooses to keep at all — whether it prunes a
finished, terminal publication, say — is that adapter's own retention policy, not a rule this guide
states.

```
app supplies: accounts/signers, cache adapter (optional), publication store, routers
        │
        ▼
Fava::new assembles owners + the one record sink + its drain thread      (§1)
        │
        ▼
Publications loads every retained record, re-emits each one on the sink
        │
        ▼
reads see restored publications the ordinary way — no special-case read
        │
        ▼
outstanding work resumes by asking again: signing / routing / sending
```

**Shutdown is explicit, and it's a single, shared completion.** Calling it closes admission
immediately — no further relay can be created, no further publication accepted — and the future it
returns only resolves once every owner has actually finished stopping. That result is retained, so
if shutdown is called more than once, or awaited from more than one place, every caller observes the
same single completion rather than racing a second attempt. The immediate cleanup — releasing
retained demand handles, closing what can close right away — happens as part of *calling* shutdown,
not as part of awaiting it: a caller that drops the returned future without awaiting it does not
leave that cleanup undone, only misses finding out when the rest has finished.

```
shutdown() called
        │
        ▼
admission closes at once (new work refused from here on)
        │
        ▼
stop, and wait for: Publications → Subscriptions → every relay → Routing → Accounts
        │
        ▼
drain whatever is still in the record channel; stop that thread
        │
        ▼
close Events last — every other owner may still have been handing it records until this point
        │
        ▼
shutdown() resolves — every awaiter, present and future, sees this one completion
```

Events closes last on purpose: every other owner can still be handing it records right up until it
stops, so it has to be the one thing still listening when everything else goes quiet. An open relay
send that hasn't heard back by the time shutdown reaches it resolves with no answer at all, never a
manufactured refusal — a refusal is a fact a relay states, and nothing stands in for a relay that
was never asked.

**What fava2 does not persist, as a standing rule rather than a gap:** accounts and signers,
subscriptions, routes, and relay connections all simply don't exist once a process ends and have to
be asked for again on the next one. The optional cache's *contents* surviving a crash is a different
kind of statement — this guide makes no promise about it either way; durable publication intent is
the one thing restart is actually built around.

## 9. What's settled but unbuilt, and what's genuinely undecided

Two different kinds of status, kept separate: a requirement that's decided but not yet
implemented, and a question nobody has answered yet.

**Settled design, not yet built:**

- **The relay-pool concern living in its own crate (§1, §6).** Registry, creation, and lifetime of
  the set of relays an app holds are settled to belong there, separate from the connection owner and
  from the assembly. Today that registry lives inside `fava`'s own assembly code instead.
- **One asynchronous, scope-respecting signing door for apps in general.** Signing is required to
  be asynchronous — a signer can take real time, or be temporarily unavailable, and an app operation
  should be able to wait for it rather than fail outright. Today's scoped-handle `sign` does the
  opposite: it fails immediately if no signer is attached or available right now. The wait-for-a-
  signer path exists, but only internally, used by Publications for its own delivery — it is not
  exposed as something any app operation can do. This is a requirement to build, not an open
  question about how many signing calls to have.
- **The ordered, asynchronous AUTH policy chain (§6).** Master has no authentication handling at
  all today — no challenge handling, no policy trait, nothing in the wire protocol for it.
- **Debounce, union, and coverage across non-identical requests on one relay (§6).** Requests that
  ask for exactly the same thing already share one wire request and its progress today; what's
  missing is combining different-but-overlapping requests before sending, and letting an
  already-sent broader request cover a new, narrower one.
- **The precise app-facing surface for publication facts (§5).** The facts themselves (durable
  intent, distinct per-destination answers, an actual signing failure as a fact in its own right,
  separate from waiting or a relay's refusal) are settled, and the internal mechanism already keeps
  them apart. The exact interface for an app to read them hasn't landed.

**Genuinely undecided:**

- Which call an app uses to obtain a single `Relay`, once the pool registry moves to its own crate
  (§1, §6). The ownership split itself is settled; only this one entry point isn't.
- The exact shape of a batch of events arriving together at Events' admission boundary (§3, §5) —
  what such a batch looks like, and how a non-validation error in it is reported, is still being
  worked out.

One naming question is explicitly not treated as open here: the scoped handle's exact public name
is a documentation choice for this guide, not a product decision this section tracks.

## Guides that go deeper

This overview hands off depth to guides of their own: Offline-first; Event lifecycle; Queries and
subscriptions; Live state and notifications; Scopes and request context; Routing; Accounts and
signing; Publishing and delivery; Relay connections and shared requests; Relay authentication; Local
data and persistence; Startup and shutdown; Building features from the core.
