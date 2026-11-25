---
audit_concern: Duplicated policy
audit_crates:
  - fava-repl
audit_subsystem: Tooling & Examples
audit_violation: duplicated-policy
audit_summary: "Help and completion infer fields from the JSON summary and omit the readable traffic history."
audit_severity: Low
---

# Help omits an available traffic-log field

`TrafficLog.entries` is readable, but help and completion infer fields from its JSON summary, which
only includes `count`.

Have field discovery and access share the same field definitions. Keep print output independent.

```text
run!("plain")
$r = $fava.pool().relay("ws://127.0.0.1:1")
$traffic = TrafficLog::new($r)
help!($traffic) // output=true
$traffic.entries // output=true
```

[Actual field lookup](../../../../examples/fava-repl/src/value.rs#L295-L333) ·
[Help lists rendered keys](../../../../examples/fava-repl/src/engine.rs#L974-L987) ·
[Help's field source](../../../../examples/fava-repl/src/engine.rs#L1603-L1609) ·
[Completion's field source](../../../../examples/fava-repl/src/complete.rs#L89-L120) ·
[Traffic log fields](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L537-L563)
