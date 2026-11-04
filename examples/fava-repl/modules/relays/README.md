# relays

An app that shows its connections reads the relay pool: which relays fava holds, whether each is
connected, the REQs on each relay's wire with their holders and EOSE, and a relay's NIP-11
document. `modules/relays` binds `fava_relay_pools` (`FavaRelayPools`, `RelayMap`) and
`fava_relay` (`Relay`), and draws both as chips and live cards at a terminal.

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile ordinary --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- -c /dev/null --var relay={relay} --var cache=/tmp/relays.db \
  < examples/fava-repl/modules/relays/scripts/relays.txt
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
fetched, then `{"Ok": document}` or `{"Err": reason}` (`subscriptions/scripts/query.txt` reads it).

## Watch raw traffic and a growing filter

[`scripts/traffic-folding.txt`](scripts/traffic-folding.txt) is one complete REPL script: setup,
initial request, filter growth, and callback stop. Supply an existing relay URL as `$relay`.
From the repository root, run it through the REPL's ordinary stdin workflow:

```sh
tools/cargow run -p fava-repl -- -c /dev/null --var relay=ws://127.0.0.1:7777 < examples/fava-repl/modules/relays/scripts/traffic-folding.txt
```

The relay at that URL must already be running. To walk through it in an open REPL, first enter
`$relay = "ws://127.0.0.1:7777"`, then execute the file's numbered sections as ordinary statements.

The script creates two target events, A and B, and stored notes tagging each one. It connects,
attaches the traffic callback to that existing socket, and asks for `{ kinds:1, #e:[$a.id] }`.
Section 4 adds B to the same request:

```text
$req.set_filters([{ kinds: 1, #e: [$a.id, $b.id] }])
```

Watch a REQ backfill B's stored note, its EOSE,
a fresh REQ for A and B with `limit:1`,
its EOSE, and CLOSEs for both earlier REQs. The union has a new ID; neither earlier REQ is
rewritten. This changes the same public `Req` with `set_filters` and demonstrates grouping on
an ordinary array field.

Each printed row has a capture number, relay URL and a mark: `→` is a write attempt, `←` is
incoming text, `✓` is local write completion, and `✕` is write failure. Incoming text is captured
before decoding. The number records this connection's callback order; it is not a measurement
of physical packet order or proof of relay receipt. A slow terminal can lag, while the REPL
retains every entry in the same order. `$traffic.entries` reads the complete history, including
the exact raw message strings.

Stop the callback while keeping the socket and subscriptions open:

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

The same `scripts/traffic-folding.txt` runs against the ordinary local test fixture. Its check
reads the live raw messages and compares their printed sequence with the retained capture count.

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
