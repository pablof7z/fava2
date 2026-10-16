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

## Library surface

The two binaries are thin argument-parsing wrappers over this crate's public functions; a
benchmark harness that wants its own corpus without shelling out to either binary calls these
directly.

```text
struct SignOptions { count: usize, out: PathBuf, from: Option<PathBuf> }
impl SignOptions {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, DynError>
}

struct SignReport { events: usize, authors: usize, bytes: u64 }

fn sign_events(options: &SignOptions) -> Result<SignReport, DynError>

struct FetchOptions { limit: usize, out: PathBuf }
impl FetchOptions {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, DynError>
}

struct RelayFetchReport { url: RelayUrl, events: usize, outcome: String }
struct FetchReport { total: usize, bytes: u64, timed_out: bool, relays: Vec<RelayFetchReport> }

async fn fetch_events(
    transport: Arc<dyn Transport>,
    relays: Vec<RelayUrl>,
    out: &Path,
    limit: usize,
    timeout: Duration,
) -> Result<FetchReport, DynError>

const DEFAULT_RELAYS: [&str; 2]  // the two relays `fetch-events` fetches from
const FETCH_KINDS: [u16; 9]      // the kinds `fetch-events` filters for
```

`SignOptions::parse`/`FetchOptions::parse` read `--flag value` pairs from an argument iterator
(what `std::env::args().skip(1)` gives a binary's `main`) and return a usage error naming the
missing or unknown flag; both recognize `--help`/`-h` the same way. `sign_events` writes `options.out`
(creating its parent directories) and returns how many events, distinct authors, and bytes it wrote;
given `count: 0` it still creates an empty file. `fetch_events` opens one subscription spanning
every relay given, each event already verified by the time it reaches this crate (relays are the
edge that checks a signature before its event becomes a record), appends every newly admitted
record up to `limit` across all of them, and returns, per relay, how many of the written events
that relay was a source for and why its read stopped: `"eose"` (that relay caught up; it may still
be open), `"closed: <message>"` (the relay itself ended the subscription — the one signal this
crate treats as final), `"limit reached"`, `"timed out"`, or `"connection ended"`. The one shared
`out` file holds every relay's contribution once, deduplicated by event id, regardless of which
relay's report it's counted under.

## Errors

Both `*_events` functions return `DynError` (`Box<dyn std::error::Error + Send + Sync>`): a
malformed `--from` file or an I/O failure writing the output. Neither function panics on a
verification failure — an event that fails `Event::verify()` is simply never written; `fetch-events`'
exit code and printed report reflect only what passed verification.
