---
audit_concern: Lifetime and state
audit_crates:
  - fava-repl
  - fava-relay
audit_subsystem: Traffic Observer Lifetime
audit_violation: srp
audit_summary: "Stopping a replaced traffic log clears the newer log’s callback because attachment has no owning handle."
audit_severity: Medium
---

# One traffic log can detach another log

Each `fava-repl` log installs one connection callback. A second log replaces it, but stopping the
first clears the second's callback. With a local relay, the script below printed `2` before and
after a later request. Dropping a log stops the reconnect task while the connection can retain the
callback and history.

Let the connection remove a registration by its owner and stop recording when its log goes away.
Keep history in `fava-repl`.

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

[Transport contract](../../../../crates/fava-relay/src/transport.rs#L68-L91) ·
[WebSocket callback switch](../../../../crates/fava-transport-websocket/src/connection.rs#L132-L166) ·
[Log start, explicit stop, and drop](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L582-L655) ·
[History and stop design](../../../../docs/specs/e2e-apps.md#L1894-L1917) ·
[One-log test](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L832-L878)
