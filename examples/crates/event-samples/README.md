# event-samples

Generates and collects verified JSONL event samples for cache benchmarks: synthetic events with a
Zipf author distribution and resolvable references, or real events pulled from the network, each
one id- and signature-verified before it's written.

## Binaries

### `sign-events`

Signs a requested number of synthetic or real-template events and writes them as JSONL. Each event
has a valid id and Schnorr signature; `p`, `e` and `a` tags are rewritten to point to earlier
events in the same output, so every reference resolves inside the file. Authors are drawn from a
Zipf distribution (exponent 0.8) over at most 100,000 key pairs; with `--count 1000000` the output
has exactly 100,000 distinct authors. Timestamps are spread uniformly over the 30 days ending now,
with the first event pinned to the start of that window and the second to its end.

```sh
sign-events --count N --out FILE [--from REAL.jsonl]
```

`--from REAL.jsonl` uses the kind, content and tags of real events (one JSONL file, read
cyclically) as templates, re-signing with generated keys instead of the original author. Without
it, synthetic events covering a fixed mix of kinds are produced.

### `fetch-events`

Fetches real events from `wss://relay.damus.io` and `wss://relay.primal.net`, verifies each one
before writing, and stops at the limit or after a 15-minute timeout.

```sh
fetch-events --out FILE [--limit N]
```

`--limit N` defaults to 200,000. Run this by hand with network access; it is not part of the
automated test suite.

## Library

The two binaries are thin argument-parsing wrappers over this crate's public functions; a
benchmark harness that wants its own corpus without shelling out to either binary calls these
directly.

### Generating, loading, signing and writing

`sign_events` takes a `&SignOptions` (`count`, `out`, and an optional `from` template file) and
returns a `SignReport` (`events`, `authors`, `bytes` written); `count: 0` still creates an empty
file. Generating (no `from`) produces synthetic events; passing `from` loads an existing JSONL
file's kind/content/tags as templates (cycling through it) and signs fresh copies with generated
keys, as `--from` does for the `sign-events` binary:

```rust
let dir = std::env::temp_dir();
let real = dir.join("event-samples-readme-real.jsonl");
let derived = dir.join("event-samples-readme-derived.jsonl");

// Generate: synthetic events, no template source.
let generated = event_samples::sign_events(&event_samples::SignOptions {
    count: 5,
    out: real.clone(),
    from: None,
})
.unwrap();
assert_eq!(generated.events, 5);
assert_eq!(generated.authors, 5);

// Load + sign: re-sign real.jsonl's kind/content/tags with fresh keys.
let derived_report = event_samples::sign_events(&event_samples::SignOptions {
    count: 3,
    out: derived.clone(),
    from: Some(real.clone()),
})
.unwrap();
assert_eq!(derived_report.events, 3);

std::fs::remove_file(&real).unwrap();
std::fs::remove_file(&derived).unwrap();
```

`SignOptions::parse`/`FetchOptions::parse` read `--flag value` pairs from an argument iterator
(what `std::env::args().skip(1)` gives a binary's `main`), returning a usage error naming the
missing or unknown flag; both recognize `--help`/`-h` the same way — this is what each binary's
`main` calls before invoking the function above.

### Fetching real events

`fetch_events` takes a `Transport` (`fava_transport_websocket::WebSocketTransport` for a real
connection), the relay list, an output path, an event `limit`, and a `timeout`. It opens one
subscription spanning every relay given — each event is already verified by the time it reaches
this crate, since a relay is the edge that checks a signature before its event becomes a record —
and appends every newly admitted record, deduplicated by event id, up to `limit` across all of
them. This needs a real relay, so it's `no_run` here, not executed by the doc test:

```rust,no_run
use std::sync::Arc;
use std::time::Duration;

use fava_transport_websocket::WebSocketTransport;

# async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
let relays = event_samples::DEFAULT_RELAYS
    .iter()
    .map(|url| url.parse())
    .collect::<Result<Vec<_>, _>>()?;
let report = event_samples::fetch_events(
    Arc::new(WebSocketTransport::new()),
    relays,
    std::path::Path::new("real.jsonl"),
    200_000,
    Duration::from_secs(15 * 60),
)
.await?;
println!(
    "fetched {} events across {} relays (timed_out={})",
    report.total,
    report.relays.len(),
    report.timed_out
);
# Ok(())
# }
```

### Output data

A `FetchReport` carries `total` (events written to `out`), `bytes` (the output file's size),
`timed_out`, and one `RelayFetchReport` per relay given: `events` and `outcome`. `outcome` is why
that relay's read stopped — `"eose"` (it caught up; it may still be open), `"closed: <message>"`
(the relay itself ended the subscription — the one per-relay signal this crate treats as final),
`"limit reached"`, `"timed out"`, or `"connection ended"`.

A relay's `events` count is the number of written events that had it among their sources **at the
moment each event was first written**, not a final tally of everywhere an event was ever seen: once
an event's id has been written once, a later relay fact for that same event (one relay confirming
what another relay already delivered) doesn't add to any relay's count, including the one that
confirmed it late. `total` and the file's contents are unaffected by this — every admitted event is
written exactly once, in full, regardless of which relay gets credited.

## Errors

Both `*_events` functions return `DynError` (`Box<dyn std::error::Error + Send + Sync>`): a
malformed `--from` file or an I/O failure writing the output. Neither function panics on a
verification failure — an event that fails `Event::verify()` is simply never written; `fetch-events`'
exit code and printed report reflect only what passed verification.
