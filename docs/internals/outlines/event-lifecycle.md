# Event lifecycle — section plan

Plans `docs/internals/event-lifecycle.md`. For each section: what it teaches, and the named
example or table that illustrates it.

**Teaches:** how `fava-events` turns one arriving full record into the one combined selection
every reader sees, what it admits going in versus what it drops, and what makes an open read
recompute.
**Depth:** `fava-events`' own selection, admission and observation machinery. Not a storage
backend's schema or an invented batched-entrypoint shape.
**Not covered:** the one record sink, an id's ordinary arrival, live-value wake/cursor
mechanics — [architecture overview](../architecture-overview.md) already teaches these. Relay
demand, routing and a read's own lifetime are Reading's.

---

**Opening.** Every full record reaches `Events::update` the same way, through Fava's one
drain — a verified inbound relay event, or Publications emitting a new, restored, or
later-changed record — never through the source mechanism §2 covers.

## 1. One body, one relay map

Teaches: a signed body always wins over an unsigned one for the same id, regardless of which
arrived first; a relay's fact only ever gains information, never loses it. [Architecture
overview](../architecture-overview.md) walks one id's ordinary arrival; this is the merge rule
under it.

- Table: the five ways one relay's fact changes on a new arrival (absent/`None`/`Some`
  combinations) and which one wins.

## 2. Combined selection: candidates, then support

Teaches: direct state and each added `Source` run a genuine two-pass protocol — first
filter-matching *candidates* (every contributor asked with each filter's own `limit` already
stripped), then, asked again over the combined candidates' ids and coordinates, *support*:
bodies, relay facts, applicable deletions, newest-coordinate facts, none of which has to match
the filter itself as a candidate. The cache never takes that second ask: it supplies one
separate snapshot of its own matching candidates plus its own support, computed before the
combined names exist. §6 covers that shape.

- Example: the current cache backend returns every deletion it holds as support
  unconditionally, regardless of whether that deletion event was ever itself a matching
  candidate.
- Example: an added `Source` asked for support on an exact-id filter's coordinate returns a
  `newest` fact that excludes the old id without introducing the newer id the filter never
  named.

## 3. What's useful: reduction on read, admission on write

Teaches: the read-side check — deleted, expired, or superseded, one combined pass with no
promised order — runs once per call; scope admission and each filter's own `limit` apply
after, in that order; `count` runs the identical pipeline with every limit stripped. A
separate, earlier check inside `update` rejects an incoming record's own content when a
deletion or a newer coordinate already covers it — its body and relay facts never enter
direct state or the cache — independent of the observation refresh that same `update` call
still triggers either way (§5). An expired record is dropped the same way unless it is itself
a deletion or a coordinate winner, in which case direct state keeps only its causal fact —
but the cache is still queued the full expired record together with the retirements it
causes, not just that fact, so the old body can't resurface later.

- Table: the three ways a candidate is dropped (deleted/expired/superseded) against the one
  way it survives that but is still excluded (not admitted).
- Example: two filters sharing one `query` call, each with its own `limit`, showing reduction
  and admission run once while each filter's limit is still applied independently.

## 4. Ephemeral events: ordinary records, excluded cache writes

Teaches: ephemeral records use direct state and §3's ordinary reduction, queries, counts and
observation snapshots. The shared `EventStore::persist` runtime excludes their writes before
enqueueing, preserving all retirements. Reads and physical adapters remain unchanged.

- Example: an id two sources know differently (one intended, one observed) qualifying two
  differently-admitting observations the same way §3's admission treats a retained record.
- Note: same-id records merge and notifications may coalesce; closing an observation leaves its
  final snapshot readable.

## 5. What makes an observation recompute

Teaches: four things trigger a full recompute of every open observation — any
`update` (admitted or not), `add_source`, opening or refiltering an observation, and the
expiry worker — each one unconditionally, so a wake can fire on unchanged content.
Registering an observation and taking its one initial selection happen under one gate: an
`update` admitted before that gate closes is deterministically part of the initial selection;
one admitted after is not, but still reaches the observation through its next ordinary wake —
no update is ever lost. The initial selection and a caller's first actual read are different
moments, though: a later update's wake can land before the caller ever calls `.snapshot()`,
so that first read may already reflect an update the initial selection itself missed. Neither
case promises what a given first caller read will or won't show.

- Example: an `update` admitted after an observation's gate closes misses that observation's
  initial selection but is never lost — if its wake lands before the caller's own first read,
  that read already shows it anyway.
- Example: a record set to expire with no observation open yet; once the expiry worker's own
  deadline (computed from every open observation's currently visible records) passes, it
  recomputes with no new input at all.

## 6. The cache: a different shape, with a current limitation

Teaches: the optional cache is read once per observation, at `observe`/`refilter`, never on
an ordinary `update`; that one read's own support covers only its own matching candidates'
coordinates plus its blanket deletion set, never the full combined candidate names a `Source`
answers against (§2). A one-shot `query`/`count` rereads the cache fresh on every call
instead. Once read, an observation's snapshot isn't reread before the next refilter, but still
retires and expires in place as later updates land.

- Example: an exact-id filter whose only candidate is an old direct-state version, while the
  cache's own matching candidates never include that coordinate — the cache then supplies no
  `newest` fact, and the stale version can survive the combined selection even though the
  cache's own backend separately holds a newer one.
- Current limitation, not approved design: the required outcome — suppress a known older
  version without ever inserting an id nobody asked for — isn't reached by today's shape;
  closing that gap is separate work.
- Table: what `cache: false` removes (that read's own candidates and support) against what
  stays untouched (direct records, every other source, every write).

## 7. Implementation status

Built: §2–§3's candidate/support/admission pipeline, §4's ordinary records and cache-write
exclusion, §5's registration gate and expiry worker.

Open: the shape of a batched admission entrypoint and its error reporting; the cache's
own-candidates-only support gap (§6).

Current-only fact, not a missing feature: `add_source` has test coverage but no production
caller today; the cache is the only contributor currently wired into a running `Fava`,
through its own dedicated path.
