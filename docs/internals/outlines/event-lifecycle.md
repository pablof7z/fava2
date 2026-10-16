# Event lifecycle — section plan

Plans `docs/internals/event-lifecycle.md`. For each section: what it teaches, and the
illustrations it uses. Source/authority notes live separately, outside the repository.

**Teaches:** how `fava-events` turns one arriving full record — relay-verified or
app-published — into the one combined, deduplicated, newest-version-only selection every
reader sees, what it admits on the way in versus what it drops, and what makes an open read
recompute.
**Depth:** `fava-events`' own selection, admission and observation machinery. Not a storage
backend's schema, and not an invented shape for a future batched entrypoint.
**Not covered:** ground [the architecture overview](../architecture-overview.md) already
teaches (the one record sink, an id's ordinary offline→signed→observed arrival, a live
value's wake/cursor mechanics) — referenced, not repeated. Relay demand, routing and a live
read's own lifetime belong to Reading's own guide.

---

**Opening.** Every full record reaches `Events::update` the same way, one at a time, in
arrival order, through Fava's one drain — a verified inbound relay event, or Publications
emitting a new, a restored (reloaded at startup), or a later-changed record (a signature
arriving, a relay's answer landing). Publications is a producer on that drain, not a
read-only contributor: it never goes through the source mechanism §2 describes.

## 1. One body, one relay map

Teaches the two independent merge rules combining an arriving record with whatever Events
already holds for that id: a signed body wins over an unsigned one regardless of which
arrived first, so a later unsigned redelivery can never erase a signature Events already
holds; a relay's fact only ever moves toward more information, never less. [Architecture
overview](../architecture-overview.md) walks one id's ordinary arrival; this is the merge
rule underneath it.

- Table: what one relay's fact becomes when a new fact for it arrives — absent → anything
  (inserted as given), `None` → `None` (stays intended), `None` → `Some(t)` (promoted to
  observed), `Some(t1)` → `None` (stays `Some(t1)`, never downgraded), `Some(t1)` → `Some(t2)`
  (keeps the later of the two).

## 2. Combined selection: candidates, then support

Teaches the two-pass shape behind `query`, `count` and `observe`: every contributor — direct
retained records, each read-only source added with `add_source` — first answers with
*candidates*, records whose own body matches the filter. From the combined candidates' ids
and coordinates, those same contributors are asked a second time for *support*: a candidate's
body and relay facts from elsewhere, a deletion that applies to it, the newest known version
of its coordinate — none of which needs to match the filter itself to count. The optional
cache answers differently; §6 covers why.

- Worked example: a `kind:1` filter. Direct retained holds note N as a candidate. A `kind:5`
  deletion for N never matches a `kind:1` filter and so is never itself a candidate — but
  every deletion a contributor knows is returned unconditionally, not just the ones asked
  for by id, so N's deletion still comes back and the one reduction (§3) drops N because of
  it.
- Worked example, a genuine added `Source` (not the cache — §6): a filter naming one exact,
  older id. Asked for support over the *combined* candidate names, that source returns a
  newer version as the coordinate's `newest` fact. That excludes the old id from the result;
  the newer id, which the filter never named, does not appear in its place.

## 3. What's useful: reduction on read, admission on write

Teaches the read-side check applied once to the whole combined candidate set, never per
source and never repeated per filter: a candidate is dropped if a deletion applies to it, if
it's expired as of now, or if a newer coordinate version supersedes it — one combined check,
with no promised order among the three. What survives is admitted by the resolved scope's
relay set — `None` admits everything, `Some` admits a record whose relay-fact keys intersect
it, an intended relay (`None` in its own map) counting exactly like an observed one. Only
`query`'s own per-filter `limit` trims after that, independently per filter; `count` strips
every filter's limit first, so it reduces and admits the identical candidate set and counts
it instead of trimming it.

A separate, earlier check runs on the way in, inside `update` itself, using whatever direct
and added-source support Events already holds (never a fresh cache read): an incoming record
a deletion already applies to, or one a known newer coordinate version already supersedes, is
dropped outright — never stored, never queued to the cache, no observation ever reduced for
it. An already-expired incoming record is dropped the same way, unless it is itself a
deletion or carries a replaceable/addressable coordinate — one of those two is kept anyway,
but only as a causal fact: it retires whatever older body it applies to and that fact is
queued to the cache alongside the retirement, so the old body can't resurface later, while the
expired record's own body never becomes a readable result again. This decision is Events' own
throughout; the cache backend never elects a coordinate winner or rejects a write on its own.

- Table: the three ways a candidate is dropped before admission (deleted, expired,
  superseded) against the one way it survives reduction but still doesn't appear (not
  admitted).
- Trace (`query`, not `count`): one call with two filters, `kind:1 limit:1` and `kind:0
  limit:1`. Reduction and admission run once over every candidate from both filters combined;
  each filter's own limit is then applied separately to that shared surviving set — which is
  why the returned list can hold two records even though each filter alone asked for one.

## 4. Ephemeral events: delivered, never retained

Teaches that an ephemeral full record (kind 20000–29999) never touches direct state, the
reduction in §3, or the cache. Before matching, Events merges the same id's support from its
generic added `Source`s only — never direct state, never the cache — into the record, then
checks the merged result against each open observation's own filter and admission set. A
match is cloned into that observation's own queue; an arrival matching no open observation is
simply discarded, held nowhere.

- Trace: two sources know the same ephemeral id — one lists it intended at relay A, the other
  observed at relay B. The combined relay map carries both facts, and an observation admitting
  only A, or only B, each independently qualifies, the same admission rule §3 uses for a
  retained record.
- Note: an `Occurrences` handle holds the observation's own registration and its undrained
  queue; closing an observation stops further wakes but leaves whatever is already queued
  still poppable through `next()`. Draining (`next()`) and waking (`changes()`) are the
  live-value mechanics the architecture overview covers; subscription-level retention is
  Reading's.

## 5. What makes an observation recompute

Teaches that an observation holds its own filters, cache choice and admission set. Four
things trigger a full recompute of every currently open observation's `records()` — not a
patch of the one record that changed, and not only when something admitted actually changed
what's visible: any non-ephemeral `update` call, admitted or not; `add_source`; opening an
observation or calling `refilter` on one; and the expiry worker firing. Each trigger reruns
the whole combined selection and sets the result unconditionally, so a wake can fire even when
the new snapshot compares equal to the one before it — no per-record delta is computed or
delivered.

Registering an observation and taking its first selection happen under one gate; the cache
snapshot itself (§6) is read before that gate is taken. An admitted update that finishes
before the gate closes is guaranteed to be in the observation's first result; one that
finishes after arrives through the next ordinary wake instead — nothing is lost either way,
but there is no promise that a racing update always lands in, or is always absent from, that
first snapshot specifically.

- Trace: opening an observation for `kind:1` races a concurrent `update` with a matching note.
  If the update's own admission finishes before the observation takes its first selection, the
  note is already there; if it finishes after, the first read is empty and the note arrives
  moments later through the next wake.
- Trace: a note tagged to expire soon is admitted with no observation open yet; one opens
  afterward, and nothing else touches Events again. The expiry worker's own deadline — the
  nearest expiration visible across every open observation's current `records()`, source and
  cache contributions included — triggers a recompute with no new input once it passes, and
  that observation's snapshot is empty from then on; how soon after the deadline that happens
  is not guaranteed.

## 6. The cache: a different shape, with a current limitation

Teaches that the optional cache is read once per observation — at `observe`, and again at
each `refilter`, never on an ordinary `update` — and answers structurally differently from a
generic `Source`: that one read's support comes only from its own matching candidates' own
coordinates (one `newest` fact per coordinate it itself returned) plus every deletion it
knows, unconditionally; it is never asked support for the full combined candidate names the
way an added `Source` is (§2). A one-shot `query` or `count`, with no observation behind it,
reads the cache fresh on every call instead.

Once read, an observation's snapshot isn't reread again before the next `refilter` — but it
isn't frozen either: later admitted updates and expiry passes still retire and expire bodies
out of it in place. A failed read at `observe`/`refilter` time yields an empty snapshot for
that one call only, with no invented retry; the next explicit read or refilter is what
replaces it.

Current limitation, not an approved design: because the cache derives its own support only
from its own candidates' coordinates, a selection that finds an old version as a *direct*
candidate — an exact-id filter, say — while the cache's matching candidates don't happen to
include that coordinate gets no `newest` fact from the cache at all, even when the cache's own
backend holds a genuinely newer version. The combined selection can then return the stale
version rather than suppressing it. Reaching the wanted outcome — suppressing a known older
version without ever inserting an id nobody asked for — needs a different cache contract than
today's; that redesign is separate work, not this outline.

- Trace: two observations open with cache on; the first's read succeeds, the second's fails.
  The first's snapshot keeps shrinking as later updates retire ids from it; the second has
  none until explicitly refiltered. A later direct update still reaches both observations'
  `records()` the same way, through the recompute in §5.
- Table: what one `cache: false` removes (that read's own cache candidates and support)
  against what stays untouched (direct records, every other source, every write to the
  cache).

## 7. Implementation status

Teaches what is built against what is genuinely still open, for this topic only.

Built: candidate/support selection and the write-side admission check (§2–§3), the
per-observation occurrence queue (§4), the shared registration gate and expiry worker behind
recompute (§5).

Open: the shape of a batch of records arriving together at this admission boundary, and how a
non-validation error inside such a batch would be reported — `update` takes one record at a
time today, with no batched entrypoint. The cache's own-candidates-only support (§6) is a
confirmed current limitation, not a settled boundary; closing it is further work.

Current-only fact, not a missing feature: the generic `add_source` extension point exists and
is exercised by its own tests; no production crate is wired through it today. The cache is
the only contributor currently assembled into a running `Fava`, through its own dedicated
path rather than `add_source`.
