# Terminal bindings narrow two native counts

**Reproduced for feed paging.** The Rust feed takes a `usize` count and the outbox router
setter takes an optional `usize`. Their terminal bindings both go through a `u32` conversion
before calling the owner. On the audited 64-bit build, that rejects a number the advertised
parameter type represents. The filter limit converter already translates to `usize` directly.
[Feed binding](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L71-L85) ·
[Native feed API](../../../../crates/fava-feed/src/lib.rs#L284-L297) ·
[Outbox binding](../../../../examples/fava-repl/modules/fava_router_outbox/mod.rs#L39-L53) ·
[Native outbox setter](../../../../crates/routers/outbox/src/lib.rs#L93-L113) ·
[Number and limit conversions](../../../../examples/fava-repl/src/convert.rs#L77-L89) ·
[Filter limit](../../../../examples/fava-repl/src/convert.rs#L304-L308)

With `-c /dev/null`, the built terminal accepted `$feed = Feed::new([])`. The next line,
`$feed.load_older(4294967296)`, exited 1 with
`` argument `count: usize`: 4294967296 does not fit a u32 ``. The empty feed kept the probe offline.

**Advice.** Use one REPL converter for native-sized counts. Let the destination API decide
semantic limits. Retain the `u32` converter for parameters that really take that type.
