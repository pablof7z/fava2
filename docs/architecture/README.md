# Fava architecture

Fava is built from separate owners. Each owns one piece of mutable state,
shows its current state and a change signal, and uses only the public state of
other owners. Shared values use `fava-live`: `snapshot()` reads the current
value, `changes()` wakes when it may have changed, and derived values
(`map`, `zip`, `all`) are computed when read.

The `fava` crate assembles the owners. It creates them, wires them together,
keeps them alive and gives the app one entry point. It holds no domain state
and makes no cross-owner decision.

Code in these documents shows what an app can express. `SPEC.md` supplies
requirements and examples; any deliberate disagreement is named in the
relevant document.


## Local transition loop
Every owner follows the same loop:
```text
input
  │
  ▼
local state transition
  │
  ▼
new current state ── change signal
  │                         │
  ▼                         ▼
required effects       dependants read
  │                     the current state again
  ▼
outside result
  │
  └── returns as another input
```
A signal only wakes a dependant. The dependant reads the current state again
and makes its own transition. Network and signing work run concurrently; each
owner serializes only its own transitions.


## Ownership
| Owner | Mutable state | Document |
|---|---|---|
| Accounts | Known accounts, the current account, signers and whether they are available | [accounts](accounts.md) |
| Events | Verified accepted events, the relays that sent them, replaceable winners, deletions, expiry, and accepted-owner watches | [events](events.md) |
| Publications | Durable app intentions, each one's retained Event, its destinations and each relay's answer | [publications](publications.md) |
| Routing | The installed routers, and each request's route | [routing](routing.md) |
| Relays | One relay per `(URL, required read account)`: connection demand, shared REQs, sends, counts, AUTH, NIP-11 | [relays](relays.md) |
| Subscriptions | The one event level over Events and Publications; each retained request, results, route and REQs | [subscriptions](subscriptions.md) |

[Authentication](authentication.md) covers NIP-42: the relay runs it, and one
app policy decides each challenge. A required-account relay answers only as
that account; otherwise a pending sender still provides ordinary send-only
AUTH. Storage sits behind its owner: Events needs
one `EventStore`, Publications one `PublicationStore`
([persistence](persistence.md)). [Resource demand](resource-demand.md) explains
how connection-using operations such as a REQ or send keep a connection open.
[NIP-29 simple groups](nip29.md) builds groups from these parts without adding
state of its own. [Local-first operation](local-first.md) describes how local
work shows at once and later reaches relays. The [provisional API](API.md)
lists the public Rust shapes.

Fava2 has no external consumers, so this repository keeps no compatibility
path or legacy adapter.


## Composition
Owners compose through:
- a read-only view of current state;
- a change signal;
- operations that request a transition;
- effect results returned as inputs.

There is no global event bus and no shared mutable state. Internal code uses
the same public operations an app could use; it gets no private door.

- A subscription reduces accepted Events and every retained Publication Event
  into one current event level, and holds REQs on the relays its route picks.
- A publication holds an Accounts signing request, a route, and one send per
  destination.
- A router holds what its lookups need, such as a relay-free Fava watch or REQs on
  indexers. Routing runs the routers and keeps each route.


## Local consistency
Every invariant fits inside one owner. Admitting a publication fixes and stores
its Event, including its final id, in one Publications transition. Accepting an
event, recording where it came from and choosing a replaceable winner is one
Events transition.

Owners never commit together. A subscription reads both Publications and
Events into one level of `EventRecord` values. Every retained Publication Event
contributes `Source::Local` from admission onward. If Events also retains the
same id, its verified Event body wins and the sources unite in that one record.
Signing can change an all-zero signature to a real signature, but acceptance,
failure, terminal delivery and stop never create or remove another event level.

If correctness needs two owners to commit together, the boundary is wrong and
the state moves to the owner that can keep the invariant alone.


## Derived state
Values derived from current state never become competing truth.
```text
Accounts.live()
      │ map: current account as a set
      ▼
follows(fava, me)            subscription to kind 3, flat_map to followed keys
      │
      ▼
reactions subscription       live authors = the followed keys
```
When the current account changes, the derived values change and the reactions
subscription follows. Neither Accounts nor Events knows that follows or
reactions exist. A derived value is computed when read and never combines an
old input with a new one.

A relay event is accepted into Events before any subscription sees it. The REQ
that brought it in does not own it: every subscription whose filters match
sees it.


## Effects
Each owner performs only its own effects:
- Accounts attaches signers, tracks their availability and signs;
- Events stores accepted events and queues changes on watches;
- Publications holds signing requests, routes and sends, and records their
  results;
- Subscriptions holds REQs for its routed relays;
- Routing holds router work and keeps each route;
- a relay connects while held, writes REQs, sends and counts, authenticates
  through the app's policy, and fetches its NIP-11 document.

Effect results return through the public state of the owner that performed
them. Timers exist for deadlines, protocol timeouts and backoff. A timer never
exists only to read another owner's state again.


## Growth rule
A new requirement must fit one form:
1. new mutable state gets one owner and explicit transitions;
2. a value computed from existing state becomes a derived value;
3. outside work becomes an effect owned by the owner that needs its result;
4. protocol meaning becomes a builder, a decoder, or a function that builds
   live values from subscriptions;
5. a new implementation satisfies an existing boundary.

A feature that needs another owner's internals, a synchronized copy, or a
root-level decision shows a missing primitive or a wrong boundary.


## Crates
```text
fava                         assembly and app entry point
fava-accounts                accounts and the current account
fava-live                    shared values, change signals, derived values
fava-event-model             shared event-level values: VerifiedEvent, Retention, Source, EventRecord, Clock
fava-event-store             EventStore trait and conformance suite
fava-event-store-sqlite      SQLite EventStore implementation
fava-events                  verified accepted events over one EventStore; owner watches
fava-publications            durable intentions over one PublicationStore
fava-publications-redb       durable PublicationStore
fava-routing                 the router contract and the ordered pass
fava-router-app              relays always included in routes
fava-router-hints            relay hints and where referenced events were seen
fava-router-outbox           NIP-65 relay lists and indexer lookups
fava-router-fallback         relays for pubkeys no earlier router covers
fava-relay                   one relay: connection, REQ, COUNT, EVENT, NOTICE, AUTH, NIP-11
fava-relay-pools             one relay per (URL, required read account)
fava-subscriptions           one Event level over Events and Publications, plus relay execution
fava-transport-websocket     WebSocket and NIP-11 HTTP adapter
fava-signer-local            local-key signer
fava-follows                 NIP-02 follow lists as live values
fava-simple-groups           NIP-29 groups as live values, and builders
```
A crate is justified when its owner stands alone, the app imports it
separately, another implementation exists, or platform dependencies must be
isolated. `fava` may not absorb ownership because several parts need
assembly. Protocol crates such as `fava-follows` and `fava-simple-groups` use
`fava` like an app does.


## App entry point
```rust
let fava = Fava::new(accounts, events, publications)
    .routers(|fava| Routers::new().with(Outbox::new(fava, [indexer])));
fava.log_in(signer)?;
let notes = fava.subscribe(Filter::new().kind(Kind::TextNote).author(bob))?;
let publication = fava.publish(EventBuilder::text_note("gm"))?;
let relay = fava.relays().relay(url);
```
Each method delegates to its owner. `Fava` adds no second path, hidden state
or policy.
