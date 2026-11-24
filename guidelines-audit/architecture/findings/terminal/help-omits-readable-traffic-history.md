# Help omits an available traffic-log field

**Reproduced in the terminal.** A native object can provide a field directly or expose it
through its default JSON rendering. The evaluator honors both ways. Help and completion
instead take field names from JSON rendering. `TrafficLog` deliberately prints a short count
but keeps its history available through `entries`. Help therefore reports only `count`, and the
completion source uses the same incomplete list. The same arrangement also makes discovery
construct the rendered values when it only needs names.
[Actual field lookup](../../../../examples/fava-repl/src/value.rs#L295-L333) ·
[Help lists rendered keys](../../../../examples/fava-repl/src/engine.rs#L974-L987) ·
[Help's field source](../../../../examples/fava-repl/src/engine.rs#L1603-L1609) ·
[Completion's field source](../../../../examples/fava-repl/src/complete.rs#L89-L120) ·
[Traffic log fields](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L537-L563)

With `-c /dev/null`, these commands printed `Fields: count` in help, then printed `[]`
as the entries. Creating the relay handle did not start work or connect it.

```text
run!("plain")
$r = $fava.pool().relay("ws://127.0.0.1:1")
$traffic = TrafficLog::new($r)
help!($traffic) // output=true
$traffic.entries // output=true
```

**Advice.** Give field lookup and field discovery one owner. Keep terse print output independent
of the fields a script can read. Preserve cheap discovery for a long log or a large feed.
