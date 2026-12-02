# network

The REPL's own module; it binds no fava crate. `Network` wraps any
[`fava_relay::Transport`](../../../../crates/fava-relay/src/transport.rs) in a switch, so a session can
play with fava's offline-first behavior: `offline()` closes every open connection and makes every new
connect fail with "offline", `online()` lets connects through again. Fava sees the network failing and
takes its ordinary code paths; nothing in fava2 knows about the switch. Script that uses it:
[`offline-first`](../../showcase/offline-first/). The default [`init.fava`](../../init.fava) builds
`$net` and gives it to the pool, so it is there in every session.

```text
$net = Network::new(WebSocketTransport::new())
$fava = Fava::builder(MemoryPublicationStore::new(), $event_cache, FavaRelayPools::builder($net)).routers([$app_router, $outbox_router]).build()
$net.offline()        # the pool's relays go to Retrying, "offline"
$net.online()         # they reconnect, rewrite their REQs and send what is still held
$net.online           # true or false
```

`$net` has a chip on the status bar, `● online` or `✕ offline`. Its card has one row; `g` runs the
other call.

## Reconnecting is the relay's, not the switch's

`online()` only stops refusing. A relay that failed to connect waits before it tries again: 200 ms,
doubling after each failed attempt, to 5 minutes
([`failed_attempt_wait`](../../../../crates/fava-relay/src/relay.rs)). Staying offline for a minute
leaves each relay a few seconds from its next attempt; staying offline for an hour leaves it up to
5 minutes. The wait is not cut short by `online()` or by new work.

An app that wants the same switch implements `Transport` by delegating to another one, keeps the
connections it opened and calls `close()` on each when it goes offline ([`switch.rs`](switch.rs)).
