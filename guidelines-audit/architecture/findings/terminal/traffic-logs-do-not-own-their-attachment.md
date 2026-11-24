# One traffic log can detach another log

**Reproduced on a local relay.** A transport connection owns one optional traffic callback. Each new
`fava-repl` log replaces that slot and remembers the connection. If two logs are opened for the
same connected relay, the second takes over. Stopping the first then clears the slot that the
second is using. Dropping a log without stopping it only aborts its reconnect follower. The
connection's callback still owns the transcript and can keep appending until the connection
closes or someone replaces the callback.
[Transport contract](../../../../crates/fava-relay/src/transport.rs#L68-L91) ·
[WebSocket callback switch](../../../../crates/fava-transport-websocket/src/connection.rs#L132-L166) ·
[Log start, explicit stop, and drop](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L582-L655)

`fava-repl` should own the history. The connection should control who can detach its observer.
The existing reconnect test exercises one log and explicitly stops it. It does not cover
replacement, stale stop, or plain drop.
[History and stop design](../../../../docs/specs/e2e-apps.md#L1894-L1917) ·
[One-log test](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L832-L878)

The built launcher ran this script with `-c /dev/null`, reading standard input. It printed
`2` before the first log stopped and `2` after the new request reached end of stored history
(EOSE). The observation about dropping without stopping follows from source inspection.

```text
$relay_ttl = 20
$local = run!("relays/ordinary")
$relay = $local.address
run!("plain")
$bootstrap = $fava.subscribe({ kinds: 0 }).only_on_relays([$relay]).start()
wait!($bootstrap.heard.eose == [$relay])
$r = $fava.pool().relay($relay)
$first = TrafficLog::new($r)
$second = TrafficLog::new($r)
$before = $fava.subscribe({ kinds: 1 }).only_on_relays([$relay]).start()
wait!($before.heard.eose == [$relay])
$second.count // output=true
$first.stop()
$after = $fava.subscribe({ kinds: 3 }).only_on_relays([$relay]).start()
wait!($after.heard.eose == [$relay])
$second.count // output=true
```

**Advice.** Decide whether a connection admits one or many observers. In either case, a
registration must be removable by its owner without clearing another registration. Also end
recording when the last owning log goes away. Keep history and widget navigation in the app.
