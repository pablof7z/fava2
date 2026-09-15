# event-samples

Generates and collects verified JSONL event samples for cache benchmarks.

## Binaries

### `sign-events`

Signs a requested number of synthetic or real-template events and writes them
as JSONL. Each event has a valid id and Schnorr signature; references (`p`, `e`,
`a` tags) are rewritten to point to earlier events in the output so every
reference resolves. Authors are drawn from a Zipf distribution over at most
100,000 key pairs; with `--count 1000000` the output has at least 100,000
distinct authors. Timestamps are spread uniformly over 30 days.

```
sign-events --count N --out FILE [--from REAL.jsonl]
```

`--from REAL.jsonl` uses the kinds, content and tags of real events as
templates, re-signing with generated keys. Without it, synthetic events covering
a mix of kinds are produced.

### `fetch-events`

Fetches real events from `wss://relay.damus.io` and `wss://relay.primal.net`,
verifies each event before writing, and stops at the limit or after a 15-minute
timeout.

```
fetch-events --out FILE [--limit N]
```

`--limit N` defaults to 200,000. Run this by hand with network access; it is
not part of the automated test suite.
