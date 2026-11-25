---
audit_concern: Contract
audit_crates:
  - fava-repl
audit_subsystem: App Assembly & Bindings
audit_violation: contract-mismatch
audit_summary: "The terminal narrows two native-sized arguments to 32 bits before passing them to Rust."
audit_severity: Low
---

# Terminal bindings narrow two native counts

`fava-repl` converts both feed page count and optional outbox size through `u32` before calling
`usize` APIs. On the 64-bit build, `$feed.load_older(4294967296)` against an empty feed exited 1
because it did not fit a `u32`. Only the feed path was reproduced.

Use the native-sized converter, as filter limits already do. Let each owner apply its semantic
limits.

[Feed binding](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L71-L85) ·
[Native feed API](../../../../crates/fava-feed/src/lib.rs#L284-L297) ·
[Outbox binding](../../../../examples/fava-repl/modules/fava_router_outbox/mod.rs#L39-L53) ·
[Native outbox setter](../../../../crates/routers/outbox/src/lib.rs#L93-L113) ·
[Number and limit conversions](../../../../examples/fava-repl/src/convert.rs#L77-L89) ·
[Filter limit](../../../../examples/fava-repl/src/convert.rs#L304-L308)
