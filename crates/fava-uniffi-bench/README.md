# fava-uniffi-bench

What one Swift to Rust crossing costs, per kind of value: an object handle, a `u64`, a 280-byte
string, a hex key, a whole event as a UniFFI record, and lists of records, handles and numbers. It
backs the figures in [Swift bindings](../../docs/specs/swift-bindings.md) A3. Re-measure after a
change to `fava-uniffi`, its export attribute, or the UniFFI version, and on a device.

## Run

Always in release; debug numbers are meaningless. From the repository root:

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/crates/fava-uniffi-bench" --out "$PWD/crates/fava-uniffi-bench/build" --target aarch64-apple-darwin
swift run --package-path crates/fava-uniffi-bench -c release crossing-bench
```

The first command builds this crate's native library and writes the Swift package `build/`; the
second times the calls. Every Rust function it calls returns a value built once, so a row is its
crossing.

Rows: `object handle` is a call that returns an `Event` handle; `u64 field`, `280-byte content
string` and `public key object` are one read from that handle, and `public key from hex` parses
one; `whole event as a record` is the same event as a UniFFI record, which copies every field; the
`5,000` rows are one call returning a list. Each is the median of several runs, in ns per
operation.

The last rows are a Rust change reaching Swift: `Ticker.tick()` until every `Observed` has read
its new snapshot on the main actor, in µs. `wake latency` is one observer; `fan-out to N
observers` is one change reaching N `Observed` values on one live value (1, 100 and 1,000), with
the median, the p95 and the median per observer. Each round registers its observation tracking
before the clock starts.
