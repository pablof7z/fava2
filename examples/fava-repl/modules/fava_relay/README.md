# fava_relay

REPL binding of [`fava-relay`](../../../../crates/fava-relay/README.md): `Relay`. It also holds the
cards of the pool, `FavaRelayPools` and its `RelayList`, whose binding is
[`../fava_relay_pools.rs`](../fava_relay_pools.rs) ([`fava-relay-pools`](../../../../crates/fava-relay-pools/README.md)).
The two cards share their state words and their links. Scripts that use it:
[`relays-liveness`](../../showcase/relays-liveness/), [`relays-pool`](../../showcase/relays-pool/),
[`relay-pool-states`](../../showcase/relay-pool-states/) and
[`relays-traffic-folding`](../../showcase/relays-traffic-folding/).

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
for relay in fava.pool().relays().snapshot().iter() {
    println!("{} {:?}", relay.url(), relay.connection().snapshot()); // Connection::Connected, ...
    for req in relay.subscriptions().snapshot().iter() {
        println!("  {} holders {}", req.id, req.holders);           // RelaySubscription
    }
}
let relay = fava.pool().relay(url, None);                             // creates it if the pool has none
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
let document = fava.pool().relay(url, None).nip11().snapshot(); // Option<Result<RelayDocument, String>>
```

## Watch raw traffic

`TrafficLog::new($relay)` captures the raw messages a relay sends and receives. Rust installs a
callback on a connection (`on_traffic`, below); the REPL has no callback to give, so `TrafficLog`
installs its own collector on the relay's current connection and again on each reconnect (a
reconnect is a different connection). One history spans them. A relay with no open connection
is captured from its next one, minus the frames written before the callback attaches. The
traffic card shows each message on one line, which makes REQ merging visible
([`relays-traffic-folding`](../../showcase/relays-traffic-folding/) walks through it). The
callback carries only text; the card parses each frame itself for display (received frames with
`fava_relay::decode`, sent REQ/CLOSE/EVENT as JSON), and `$traffic.entries` keeps the exact raw
text.

The log retains outgoing attempts, received messages and send-failure diagnostics. Successful
local write notifications add no history entry, capture number, row or count.

```text
$r = $fava.pool().relay($relay)
$traffic = TrafficLog::new($r)
/expand $traffic
$traffic.entries          # the complete ordered history, exact raw message strings
$traffic.stop()           # removes the callback, stops following; the card and history stay
```

```rust,ignore
use fava_relay::{Traffic, TrafficCallback};

if let Some(connection) = fava.pool().relay(url, None).transport() {
    let callback: TrafficCallback = Arc::new(|relay, traffic| match traffic {
        Traffic::Sending(text) => println!("{relay} sending {text}"),
        Traffic::Sent => {},                                          // local completion, no message
        Traffic::SendFailed(error) => println!("{relay} write failed: {error}"),
        Traffic::Received(text) => println!("{relay} received {text}"),  // before decoding
    });
    connection.on_traffic(Some(callback)).await?;                        // None removes it
}
```

Each observation has a capture number. A row reads `<number> <→|←> <command>`; one line per frame,
cut to the card's width with `…`. The relay is the same for every row, so the card header names it once
(`Traffic log · relay.primal.net · 9 frames`):

```text
0003 → relay.primal.net REQ fava-2 {"kinds":[1],"limit":10}
0004 ← relay.primal.net fava-2 EVENT kind:1 3f9a1c07 "gm nostr"
0005 ← relay.primal.net fava-2 EOSE
0006 ← relay.primal.net NOTICE rate limited
0007 → relay.primal.net CLOSE fava-2
0008 ← relay.primal.net OK 3f9a1c07 true
0009 ← relay.primal.net fava-2 CLOSED auth-required
```

`✕` marks a local send failure. A frame that does not parse shows its raw text. The transport
callback still reports local write completion; `TrafficLog` omits that notification.

The expanded card is always 12 frames tall plus a header with the count, the range on screen and
the page. Select the card and use PageUp/PageDown to change page, Home for the first frame and
End to follow arrivals. `/` starts a fuzzy filter (nucleo, as in fzf: `req fava-2` matches words
in any order) over each row's text and its raw text, live as you type; Enter keeps the filter,
Esc clears it, and Esc again returns to the prompt. Up from the chip selects a frame; Enter (or
`f`) prints that frame's exact text, as `$traffic.entries.N.raw` does. `/collapse $traffic`
collapses the card to its chip; `/hide $traffic` removes it from the bar.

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
