# relays

An app that shows its connections reads the relay pool: which relays fava holds, whether each is
connected, the REQs on each relay's wire with their holders and EOSE, and a relay's NIP-11
document. `modules/relays` binds `fava_relay_pools` (`FavaRelayPools`, `RelayMap`) and
`fava_relay` (`Relay`), and draws both as chips and live cards at a terminal.

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile ordinary --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- -c /dev/null --var relay={relay} --var cache=/tmp/relays.db \
  < examples/fava-repl/showcase/relays-pool/relays-pool.fava
```

## Read the pool

Nothing has used a relay at the start, and reading the pool creates and connects nothing:

```text
assert_eq!($fava.relays().relays(), [])
$id = $fava.publish($note).with_session($writer_signer).only_on_relays([$relay]).start()        # the relay: disconnected, no REQ
$first = $fava.subscribe({ authors: $writer, kinds: 1 }).only_on_relays([$relay]).start()
wait!($first.heard.eose == [$relay])
$one = $fava.relays().relays().snapshot()
assert_eq!($one.0.connection, "Connected")
assert_eq!($one.0.subscriptions.0.progress.eose, true)
```

One URL is one relay whichever account asks. A second read with equal filters
shares the REQ, so it has two holders; dropping one leaves one, and dropping the other removes
the REQ once its CLOSE is written:

```text
$second = $fava.subscribe({ authors: $writer, kinds: 1 }).only_on_relays([$relay]).start()
assert_eq!($fava.relays().relays().0.subscriptions.0.holders, 2)
drop($second)
wait!($fava.relays().relays().0.subscriptions.0.holders == 1)
drop($first)
wait!($fava.relays().relays().0.subscriptions.count == 0)
```

`$fava.relays().relay($relay).nip11()` is the relay's NIP-11 document: `null` until
fetched, then `{"Ok": document}` or `{"Err": reason}` (the removed `query.txt` script read it).

## Watch raw traffic and a growing filter

[`relays-traffic-folding`](../../showcase/relays-traffic-folding/) prepares a live traffic inspection
session. Supply an existing relay URL as `$relay` and run it at a terminal through the ordinary
init-file option:

```sh
tools/cargow run -p fava-repl -- -c examples/fava-repl/showcase/relays-traffic-folding/relays-traffic-folding.fava --var relay=ws://127.0.0.1:7777
```

The relay at that URL must already be running. The script leaves you at the prompt with the
traffic card open and capture active. Its comments give the next statements to enter. You can
also enter the setup statements in an open REPL after setting `$relay`.

The script stores notes by Alice, Bob and Carol, and configures a two-second REQ debounce.
A high-level kind-0 subscription opens the connection before capture is attached to that socket.
The script opens the traffic widget with the normal terminal instruction:

```text
/show $traffic
```

It then starts two compatible high-level subscriptions next to each other:

```text
$filter = Filter::new().kinds(1).authors([$alice])
$main = $fava.subscribe($filter).only_on_relays([$relay]).start()
$peer = $fava.subscribe({ kinds: 1, authors: [$bob] }).only_on_relays([$relay]).start()
```

The debounce merges them into one REQ for Alice and Bob. The traffic chip counts observations;
the card updates while you type. With both subscriptions still live, add Carol to the main
subscription's shared filter at the prompt:

```text
$filter.authors([$alice, $carol])
```

The subscription reacts automatically: watch a separate REQ backfill Carol's stored note and
receive EOSE. The base REQ still serves the peer's Bob filter, so consolidation waits. To see
it proceed, drop that peer:

```text
drop($peer)
```

Watch a fresh REQ for the main subscription's current Alice-and-Carol filter with `limit:1`,
its EOSE, and CLOSEs for both older REQs. The new REQ has a fresh ID. Bob leaves the wire
filter because only the main subscription remains.

Each observation has a capture number and relay URL, with the raw incoming text or outgoing
write attempt and its local completion or failure. Incoming text is captured before decoding.
The number orders this connection's local callback observations. `Sent` means local write
completion; relay acceptance arrives as its own message. The card wraps full messages. Select
the expanded traffic widget and use PageUp/PageDown to browse earlier observations, Home to
reach the beginning, and End to follow new arrivals again. The REPL retains every entry in the
same order while the display catches up.
`$traffic.entries` reads the complete history, including the exact raw message strings.

Collapse the card to its chip with `/hide $traffic`. Stop the callback while keeping the socket
and subscriptions open:

```text
$traffic.stop()
```

History inspection is optional:

```text
$traffic.entries
```

Callback installation is explicit and connection-scoped:

```text
$r = $fava.relays().relay($relay)
$connection = $r.transport()
$traffic = $connection.on_traffic()
```

`transport()` gives `null` when disconnected. `on_traffic()` supplies the REPL's collector where
Rust supplies a callback. One callback is installed on a connection; another installation
replaces it. Call `$traffic.stop()` explicitly to remove the current callback. Dropping a history
variable alone does not uninstall it; the connection retains the callback until removal,
replacement or disconnect. A reconnect creates a different connection to attach to.

The same `relays-traffic-folding` script is exercised at a terminal against the ordinary local
test fixture, including changing the filter while the card is visible.

## Relay cards

At a terminal each bound value is a chip on the status bar (the pool as `● 1 ✕ 1`, a relay as
`● relay.damus.io ⇄1`), `/show` or Enter expands it to a live card, and `o` on a pool row opens
that relay into `$relay_HOST` with its own chip and card ([`fava-repl`'s README](../../README.md)
shows both). The relay card opens on its Overview tab (connection and REQs); `Tab` on its chip
or a row switches to the NIP-11 tab, which shows the fetched document, and back. With no environment:

```text
tools/cargow run -p fava-repl
$pool = $fava.relays().relays()
$sub = $fava.subscribe({ kinds: 1, limit: 5 }).only_on_relays(["wss://relay.damus.io"]).start()
$damus = $fava.relays().relay("wss://relay.damus.io")
```

`tests/pty.rs` drives both cards through a pseudo-terminal against an ordinary relay of its own
and a port nothing listens on.
