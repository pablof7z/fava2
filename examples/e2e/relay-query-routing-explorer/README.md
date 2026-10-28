# relay-query-routing-explorer

Reading, driven from a REPL. You read a relay's NIP-11 document and what the relay itself sends,
follow a live query whose authors change, and watch a read with no relay named go to the relays
the routers choose. The commands are the shared ones of
[`e2e-repl`](../../crates/e2e-repl/README.md), including `/scope`, `/subscribe`, `/wait` and
`/close`, plus `/relay`, `/query`, `/route` and `/seed`.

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
`/relay sent wss://relay.example.com --kind 1 --within-seconds 3600 --limit 20`; nothing is
published to it.

`/relay list` and `/relay show <url> [--account <pubkey>]` show the relay pool: which relays it
holds, whether each is connected, and the REQs on a relay's wire with their holders and EOSE.
`scripts/relays.txt` opens a `/subscribe`, shares its REQ with a second one (`holders` 2) and
closes both.

## A session

```text
> $me = /key generate
> /account add-signer $me.private_key
> $note = /event publish "hello" --kind 1 --as $me.public_key --relay $env.FAVA_E2E_RELAY_URL
> /relay sent $env.FAVA_E2E_RELAY_URL --id $note.event_id --limit 1
{"relay":"ws://127.0.0.1:…","events":[{"id":"…","created_at":…,"occurrences":["ws://127.0.0.1:…"]}]}
```

`occurrences` are the relays that accepted or showed the event, still available in the supplied cache; an empty
list does not exclude an event from the result. A live query keeps its notes right as
its authors change:

```text
> $q = /query open --relay $env.FAVA_E2E_RELAY_URL --direct $a.public_key --live $a.public_key --viewer $v.public_key
> /query wait $q.query --event $a_note.event_id --event $b_note.event_id    # $v follows $b
> /event publish "" --kind 3 --as $v.public_key --relay … --tags p $c.public_key   # replaces the list
> /query wait $q.query --event $a_note.event_id --event $c_note.event_id
> /query author $q.query $b.public_key                                  # the settable key
> /query wait $q.query --event $a_note.event_id --event $b_note.event_id --event $c_note.event_id
```

The routers start installed and empty, so the app starts with no environment. `/router list`
shows each router and its relays; `/router outbox add <relay>` gives fava-router-outbox an indexer
and `/router fallback add <relay>` gives fava-router-fallback a relay. Open routes gain what is
added. `scripts/routing.txt` adds the fixture relays first:

```text
> /router outbox add $env.FAVA_E2E_INDEXER_URL
> /router fallback add $env.FAVA_E2E_FALLBACK_URL
> /router list
[{"router":"outbox","relays":["<indexer>"]},{"router":"fallback","relays":["<fallback>"]}]
```

A routed read names no relay. fava-router-outbox looks the author's NIP-65 list up on the indexer and fava-router-fallback
covers the author meanwhile, so the route opens on the fallback alone and then grows to the
author's write relay; routes only grow:

```text
> $first = /route open $author.public_key
{"route":1,"asked":["<fallback>"]}
> /route wait $first.route --asked $env.FAVA_E2E_FALLBACK_URL --asked $env.FAVA_E2E_RELAY_URL --event $note.event_id
```

Scopes and subscriptions are objects you keep and read (`scripts/subscribe.txt`). A scope names
relays and an account; a subscription is a live `Scoped::subscribe` read whose `events`,
`event_count` and `eose` are current each time you read them:

```text
> $on_a = /scope new --exclusive-relay $env.FAVA_E2E_RELAY_URL
> $on_b = /scope new --exclusive-relay $env.FAVA_E2E_FALLBACK_URL
> $sub = /subscribe --scope $on_a {"authors":["${me.public_key}"],"kinds":[1]}
{"closed":false,"eose":false,"event_count":0,"events":[]}
> /wait $sub --event-count 1            # backfill: EOSE from every relay request, one event held
> /expect $sub.eose == true
> $sub_b = /subscribe --scope $on_b {"authors":["${me.public_key}"],"kinds":[1]}
> /wait $sub_b                          # the event was seen only on relay A
> /expect $sub_b.event_count == 0
> /event publish "" --kind 5 --as $me.public_key --relay … --tags e $note.event_id   # NIP-09
> /wait $sub --event-count 0            # the deletion removed it
> /close $sub
```

`/subscribe` without `--scope` uses the default scope, which `/scope apply` changes.
`eose` is true when the subscription has relay requests and every one has received EOSE; one with
no relay request reads false. The script covers the backfill of an event another client
published earlier (`/seed`), a live arrival pushed by the relay, EOSE flipping true, a scope
exclusive to relay B not admitting an event seen only on relay A (the check follows `/wait`,
so the relay had finished answering), a NIP-09 deletion removing a held event, `limit` as
backfill only, and `/close`. Not covered: NIP-40 expiry, and `ids` keeping a replaced event.

`/seed` puts an event on a relay through a second `Fava` that shares no cache with the session.
The session's `Fava` saves what it publishes, and fava-router-outbox reads relay lists from that cache, so a
routing case starts from data the session never saw.

## The Rust behind it

A live query's authors are one `Live` set built from three branches, and the filter takes it:

```rust
let scope = fava.scoped(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::new()),
        exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
        ..Sources::default()
    },
    ..Scope::default()
});
let followed = follows(&scope, Live::fixed(BTreeSet::from([viewer])));
let author = Value::new(live_author);                    // /query author sets it
let authors = Live::fixed(BTreeSet::from([direct]))
    .zip(&author.live())
    .zip(&followed)
    .map(|(chosen, followed)| { /* fixed ∪ live ∪ followed */ });
let (subscription, mut records) = collect_events(&scope, live_author_filters(Kind::TextNote, authors));
let records = wait_for_events(&subscription, &mut records, |records, _demands| {
    /* every current demand reached EOSE and these events are expected */
}).await?;
```

The REPL's collector applies subscription change items to an ID map for these complete-set checks.
`Subscription::requests` exposes the current relay demands. `/event publish` and `/seed`
wait for the relay's acceptance in their publication records. Read commands fulfill event membership;
their occurrence fields show whatever observed associations the supplied `EventCache` retains.
EOSE is relay progress, not an event completion boundary. fava-routing is installed once when the session's `Fava` is built
(`Commands::configure`):

```rust
let outbox = Outbox::new(&fava, OutboxConfig::default());
let fallback = Fallback::new();
fava.routing().install(Routers::new().with(outbox.clone()).with(fallback.clone()));
outbox.add(indexer);      // from `/router outbox add`
fallback.add(relay);      // from `/router fallback add`
```

(shared `e2e-repl` does this in `install_routers` and `/router`.)

Public surface exercised includes `Fava::{new, relays, routing, scoped, default, apply}`, `FavaRelayPools::relay`, `Scoped::{sign,
publish, subscribe}`, `Scope`, `Sources`, `Update`, `Filter` builders, `EventCache`, `EventStore`, `SqliteStoreBackend`,
`Routers::{new, with}`, `Outbox::{new, add, relays}`, `Fallback::{new, add, relays}`, `Relay::nip11`, `Relay::subscriptions`,
`FavaRelayPools::relays`, `fava_follows::follows`,
`Live::{fixed, zip, map}`, `Value::{new, live, set}`, `Subscription::requests`, `ObservationChange`,
`RelayRequest::progress`, and `EventWithRelays::{event, relays}`.
