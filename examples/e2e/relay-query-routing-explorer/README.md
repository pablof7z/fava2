# relay-query-routing-explorer

Reading, driven from a REPL. You read a relay's NIP-11 document and what the relay itself sends,
follow a live query whose authors change, and watch a read with no relay named go to the relays
the routers choose. A session is fava's own API, as an app would write it, evaluated at a prompt
or from a script: the language is the one of [`e2e-repl`](../../crates/e2e-repl/README.md),
and this app adds one module of its own, `relay_query_routing_explorer`: `seed`, `sent`,
`occurrences`, `query`, `outbox` and `fallback`.

```sh
tools/cargow run -p fava2-relay-query-routing-explorer                                  # no local relays
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable
python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava2-relay-query-routing-explorer                                # a person types
python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava2-relay-query-routing-explorer < examples/e2e/relay-query-routing-explorer/scripts/query.txt
```

The same launcher line replays `routing.txt`, `subscribe.txt` and `relays.txt`. The launcher
(profile `ordinary`) starts three local relays and gives their addresses to the REPL:
`$env.FAVA_E2E_RELAY_URL` (an ordinary relay), `_INDEXER_URL` (where relay lists are looked up) and
`_FALLBACK_URL` (the fallback router's relay). To read a relay on the internet, type
`sent("wss://relay.example.com", {"kinds": [1], "limit": 20})`; nothing is published to it.

## A session

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder
use relay_query_routing_explorer::sent

> $me_signer = LocalSigner::generate()
> $me = $me_signer.public_key()
> $as_me = $fava.scoped(Scope::new().with_signer($me_signer).with_exclusive_relays([$env.FAVA_E2E_RELAY_URL]))
> $note = $as_me.sign(EventBuilder::new().kind(1).content("hello").finalize($me))
> $published = $as_me.publish($note)
> wait!($as_me.publication($published).snapshot().record.is_terminal() == true)
true
> sent($env.FAVA_E2E_RELAY_URL, {"ids": [$note.id]})
[{"created_at":…,"id":"…","occurrences":["ws://127.0.0.1:…"]}]
```

`occurrences` are the relays that accepted or showed the event, still available in the supplied
cache; an empty list does not exclude an event from the result. `occurrences($id)` reads the
same fact for any event. `wait!` evaluates its comparison again each time a live value it read
changes (a `Live` such as `publication(..)`, `eose()`, `requests()` or a subscription's
`events`), and fails at the 30 second deadline showing the last value it found.

A live query keeps its notes right as its authors change. `query` takes the relay, a fixed
author, a settable author and a viewer whose kind-3 follow list names more authors; `set_author`
changes the settable one. Events read newest first:

```text
> $q = query($env.FAVA_E2E_RELAY_URL, $direct, $direct, $viewer)
> wait!($q.event_count == 2)           # $viewer follows $old: $direct's note and $old's
> $as_viewer.publish($new_list)        # replaces the follow list
> wait!($q.events.0.id == $new_note.id)
> $q.set_author($old)                  # the settable key
> wait!($q.event_count == 3)
```

The routers start installed and empty, so the app starts with no environment. `outbox()` and
`fallback()` are the handles of the two routers; `outbox().add(<relay>)` gives fava-router-outbox
an indexer and `fallback().add(<relay>)` gives fava-router-fallback a relay, and
`outbox().relays()` reads them. Open reads gain what is added. `scripts/routing.txt` adds the
fixture relays first:

```text
> outbox().add($env.FAVA_E2E_INDEXER_URL)
> fallback().add($env.FAVA_E2E_FALLBACK_URL)
> outbox().relays()
["<indexer>"]
```

A routed read names no relay. fava-router-outbox looks the author's NIP-65 list up on the indexer
and fava-router-fallback covers the author meanwhile, so the read opens on the fallback alone and
then grows to the author's write relay; reads only grow. `requests()` is the relay demand:

```text
> $first = $fava.default().subscribe({"authors": [$ordinary], "kinds": [1]})
> $first.requests().count
1
> wait!($first.requests().count == 2)
> wait!($first.event_count == 1)
```

Scopes and subscriptions are values you keep and read (`scripts/subscribe.txt`). A scope names
relays and an account; a subscription is a live `Scoped::subscribe` read whose `events`,
`event_count` and `eose()` are current each time you read them. `$sub.close()` releases its relay
REQs at once (held `requests()` and `eose()` values read empty and `Waiting`), `$sub.stop()` also stops
delivery, and `drop($sub)` ends it once nothing taken from it is still held:

```text
> $on_a = Scope::new().with_exclusive_relays([$env.FAVA_E2E_RELAY_URL])
> $on_b = Scope::new().with_exclusive_relays([$env.FAVA_E2E_FALLBACK_URL])
> $sub = $fava.scoped($on_a).subscribe({"authors": [$author], "kinds": [1]})
> wait!($sub.eose() == "Received")      # every relay request has received EOSE
> wait!($sub.event_count == 1)          # backfill: one event held
> $sub_b = $fava.scoped($on_b).subscribe({"authors": [$author], "kinds": [1]})
> wait!($sub_b.eose() == "Received")    # the event was seen only on relay A
> assert_eq!($sub_b.event_count, 0)
> $held = $sub.requests()
> $sub.close()                          # the REQ leaves relay A
> assert_eq!($held, [])
> $sub.stop()                           # later matching events no longer reach $sub
> drop($sub)
```

`$fava.default().subscribe(..)` uses the default scope, which `$fava.apply(..)` changes.
`eose()` is `Waiting` until the subscription has relay requests and every one has received EOSE
(and while it has none), `Received` then, and `{"Closed": {"relay": .., "message": ..}}` once a
relay closes its request. The script covers the backfill of an event another client published
earlier (`seed`), a live arrival pushed by the relay, EOSE, a scope exclusive to relay B not
admitting an event seen only on relay A (the check follows `wait!`, so the relay had finished
answering), a NIP-09 deletion removing a held event, `close()` (an event published through this
session still arrives), `stop()` (it no longer does), `limit` as backfill only, and `drop`. Not
covered: NIP-40 expiry, and `ids` keeping a replaced event.

`$fava.relays().relays()` is the relay pool: which relays it holds, whether each is connected,
and the REQs on a relay's wire with their holders and progress. `scripts/relays.txt` opens a
subscription, shares its REQ with a second one (`holders` 2) and drops both. Reading the pool
creates and connects nothing.

At a terminal the pool is a live card, and `o` on a relay's row opens that relay's own card with
its NIP-11 document and REQs (`e2e-repl`'s README shows both). With no environment:

```text
cargo run -p fava2-relay-query-routing-explorer
use fava::Scope
$pool = $fava.relays().relays()
$sub = $fava.scoped(Scope::new().with_exclusive_relays(["wss://relay.damus.io"])).subscribe({"kinds": [1], "limit": 5})
$damus = $fava.relays().relay("wss://relay.damus.io", null)
```

`tests/pty.rs` drives both cards through a pseudo-terminal against an ordinary relay of its own and
a port nothing listens on.

`seed(signer, relay, draft)` signs a draft as `signer` and puts the event on a relay through a
second `Fava` that shares no cache with the session, and returns the signed event once the relay
accepted it. The session's `Fava` saves what it publishes, and fava-router-outbox reads relay lists
from that cache, so a routing case starts from data the session never saw.

## The Rust behind it

A live query's authors are one `Live` set built from three branches, and the filter takes it:

```rust
let scope = fava.scoped(Scope::new().with_exclusive_relays([relay]));
let followed = follows(&scope, Live::fixed(BTreeSet::from([viewer])));
let author = Value::new(live_author);                    // query(..).set_author sets it
let authors = Live::fixed(BTreeSet::from([direct]))
    .zip(&author.live())
    .zip(&followed)
    .map(|(chosen, followed)| { /* fixed ∪ live ∪ followed */ });
let (subscription, events) = collect_events(&scope, live_author_filters(Kind::TextNote, authors));
```

The REPL's collector applies subscription change items to an ID map, so a subscription's
`events` are the complete current set. `Subscription::requests` exposes the current relay
demands and `Subscription::eose` whether they have caught up. EOSE is relay progress, not an
event completion boundary. fava-routing is installed once when the session's `Fava` is built
(`App::configure`):

```rust
let outbox = Outbox::new(&fava, OutboxConfig::default());
let fallback = Fallback::new();
fava.routing().install(Routers::new().with(outbox.clone()).with(fallback.clone()));
```

`configure` keeps the two handles with `state.set(..)`; `outbox()` and `fallback()` return them
from `call.state()`.

Public surface exercised includes `Fava::{new, relays, routing, scoped, default, apply}`,
`FavaRelayPools::{relay, relays}`, `Scoped::{sign, publish, publication, subscribe}`,
`Scope::{new, with_signer, with_exclusive_relays, signer, on_relays, exclusive_relays, use_relays}`,
`Filter` builders, `EventCache`, `EventStore`, `SqliteStoreBackend`, `Routers::{new, with}`,
`Outbox::{new, add, relays}`, `Fallback::{new, add, relays}`, `Relay::{nip11, connected, subscriptions}`,
`fava_follows::follows`, `Live::{fixed, zip, map, snapshot}`, `Value::{new, live, set}`,
`Subscription::{requests, eose}`, `PublicationRecord::{is_terminal, accepted_relays}` and
`RelayRequest::progress`.
