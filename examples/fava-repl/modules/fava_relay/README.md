# fava_relay

REPL binding of [`fava-relay`](../../../../crates/fava-relay/README.md): `Relay`. It also holds the
cards of the pool, `FavaRelayPools` and its `RelayMap`, whose binding is
[`../fava_relay_pools.rs`](../fava_relay_pools.rs) ([`fava-relay-pools`](../../../../crates/fava-relay-pools/README.md)).
The two cards share their state words and their links. Scripts that use it:
[`relays-pool`](../../showcase/relays-pool/), [`relay-pool-states`](../../showcase/relay-pool-states/)
and [`relays-traffic-folding`](../../showcase/relays-traffic-folding/).

An app that shows its connections reads the relay pool: which relays fava holds, whether each is
connected, the REQs on each relay's wire with their holders and EOSE, and a relay's NIP-11
document.

## Read the pool

Nothing has used a relay at the start, and reading the pool creates and connects nothing. One URL
is one relay whichever account asks. A second read with equal filters shares the REQ, so it has two
holders; dropping one leaves one, and dropping the other removes the REQ once its `CLOSE` is written.

```text
assert_eq!($fava.pool().relays(), [])
$first = $fava.subscribe({ authors: $writer, kinds: 1 }).only_on_relays([$relay]).start()
wait!($first.heard.eose == [$relay])
$one = $fava.pool().relays().snapshot()
assert_eq!($one.0.connection, "Connected")
assert_eq!($one.0.subscriptions.0.progress.eose, true)

$second = $fava.subscribe({ authors: $writer, kinds: 1 }).only_on_relays([$relay]).start()
assert_eq!($fava.pool().relays().0.subscriptions.0.holders, 2)
drop($second)
wait!($fava.pool().relays().0.subscriptions.0.holders == 1)
```

```rust,ignore
for (url, relay) in fava.pool().relays().snapshot().iter() {
    println!("{url} {:?}", relay.connection().snapshot());          // Connection::Connected, ...
    for req in relay.subscriptions().snapshot().iter() {
        println!("  {} holders {}", req.id, req.holders);           // RelaySubscription
    }
}
let relay = fava.pool().relay(url);                                   // creates it if the pool has none
```

## The states of a connection

`Relay::connection()` is `Disconnected`, `Connecting`, `Connected` or `Retrying`, and
`connect_error()` keeps the last failure after the relay rests. A relay with no work left rests; one
asked again reconnects. [`relay-pool-states`](../../showcase/relay-pool-states/) walks through all
of them and the status bar chip that counts them (`● 3 ◌ 1 ✕ 1 ○ 2`).

```text
$pool = $fava.pool().relays()
$dead = $fava.subscribe({ kinds: 1 }).only_on_relays(["ws://127.0.0.1:9"]).start()
wait!($fava.pool().relay("ws://127.0.0.1:9").connection() == "Retrying")
$fava.pool().relay("ws://127.0.0.1:9").connect_error()
```

## NIP-11

`$fava.pool().relay($relay).nip11()` is the relay's NIP-11 document: `null` until fetched, then
`{"Ok": document}` or `{"Err": reason}`.

```rust,ignore
let document = fava.pool().relay(url).nip11().snapshot();   // Option<Result<RelayDocument, String>>
```

## Watch raw traffic

`TrafficLog::new($relay)` captures the raw messages a relay sends and receives. Rust installs a
callback on a connection (`on_traffic`, below); the REPL has no callback to give, so `TrafficLog`
installs its own collector on the relay's current connection and again on each reconnect (a
reconnect is a different connection). One history spans them. A relay with no open connection
is captured from its next one, minus the frames written before the callback attaches. The
traffic card shows each message as the relay saw it, which makes REQ merging visible
([`relays-traffic-folding`](../../showcase/relays-traffic-folding/) walks through it).

```text
$r = $fava.pool().relay($relay)
$traffic = TrafficLog::new($r)
/expand $traffic
$traffic.entries          # the complete ordered history, exact raw message strings
$traffic.stop()           # removes the callback, stops following; the card and history stay
```

```rust,ignore
use fava_relay::{Traffic, TrafficCallback};

if let Some(connection) = fava.pool().relay(url).transport() {
    let callback: TrafficCallback = Arc::new(|relay, traffic| match traffic {
        Traffic::Sending(text) => println!("{relay} sending {text}"),
        Traffic::Sent => println!("{relay} write completed"),            // not relay acceptance
        Traffic::SendFailed(error) => println!("{relay} write failed: {error}"),
        Traffic::Received(text) => println!("{relay} received {text}"),  // before decoding
    });
    connection.on_traffic(Some(callback)).await?;                        // None removes it
}
```

Each observation has a capture number and the relay URL. The card wraps full messages; select the
expanded card and use PageUp/PageDown to browse, Home to reach the beginning and End to follow
arrivals. `/collapse $traffic` collapses it to its chip; `/hide $traffic` removes it from the bar.

## The cards

At a terminal each bound value is a chip on the status bar (the pool as `● 1 ✕ 1`, a relay as
`● relay.damus.io ⇄1`); `/expand` or Enter expands it to a live card, and `o` on a pool row opens that
relay into `$relay_HOST` with its own chip and card. The relay card opens on its Overview tab
(connection and REQs); `Tab` switches to the NIP-11 tab and back.

```text
$pool = $fava.pool().relays()
$sub = $fava.subscribe({ kinds: 1, limit: 5 }).only_on_relays(["wss://relay.damus.io"]).start()
$damus = $fava.pool().relay("wss://relay.damus.io")
```

[`relay_cards.rs`](relay_cards.rs) draws both, [`requests.rs`](requests.rs) the relay's retained request,
[`traffic.rs`](traffic.rs) the `TrafficLog` collector. [`fava-repl`'s README](../../README.md#live-widgets) shows them.
