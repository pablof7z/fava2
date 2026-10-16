# Event lifecycle — section plan

Plans `docs/internals/event-lifecycle.md`. For each section: what it teaches, and the
illustrations it uses. Source/authority notes live separately, outside the repository.

**Teaches:** how `fava-events` turns one arriving full record — relay-verified or
app-published — into the one combined, deduplicated, newest-version-only selection every
reader sees, reduced by NIP-09 deletion, NIP-40 expiry and replaceable/addressable
replacement, and re-checked against every open observation.
**Depth:** `fava-events`' own selection and observation machinery — the record it receives,
what it combines that record with, the one reduction it applies, and what makes an open read
recompute. Not a storage backend's schema, and not an invented shape for a future batched
entrypoint.
**Not covered:** ground [the architecture overview](../architecture-overview.md) and
[offline-first](../offline-first.md) already teach (the one record sink, a live value's
wake/cursor mechanics, offline publishing) — referenced, not repeated. Relay demand, routing
and a live read's own lifetime belong to Reading's own guide.

---

**Opening.** Every full record reaches `Events::update` the same way, one at a time, in
arrival order, through Fava's one drain — a verified inbound relay event, or Publications
emitting on acceptance, on a signature arriving, on a relay's answer landing. Publications is
a producer on that drain, not a read-only contributor: it never goes through the source
mechanism §2 describes. What this guide covers starts the moment a record arrives there.

## 1. One body, one relay map

Teaches `EventRecord`'s two parts — one event body, one `BTreeMap<RelayUrl,
Option<Timestamp>>` — and the two independent merge rules that combine an arriving record
with whatever Events already holds for that id: a body is replaced only when the held one is
unsigned and the incoming one carries a signature; a relay's fact only ever moves toward more
information, never less.

- Trace: an id arrives unsigned (offline publish) → the signer answers, same id now signed →
  relay1 answers `OK` true, its fact moves from absent to `Some(t1)` → relay2 independently
  returns the same event from a `REQ`, stamped `Some(t2)` → the held record ends up signed,
  with both relays' facts kept, neither overwriting the other.
- Table: what one relay's fact becomes when a new fact for it arrives — absent → anything
  (inserted as given), `None` → `None` (stays intended), `None` → `Some(t)` (promoted to
  observed), `Some(t1)` → `None` (stays `Some(t1)`, never downgraded), `Some(t1)` → `Some(t2)`
  (keeps the later of the two).

## 2. Combined selection: candidates, then support

Teaches the two-pass shape behind `query`, `count` and `observe`: every contributor — direct
retained records, each read-only source added with `add_source`, the cache's one-shot
snapshot (§6) — first answers with *candidates*, records whose own body matches the filter.
From those candidates' ids and coordinates, the same contributors are asked a second time for
*support*: a candidate's body and relay facts from elsewhere, any deletion that applies to it,
and the newest known version of its coordinate — none of which needs to match the filter
itself to count.

- Worked example: a `kind:1` filter. Direct retained holds note N as a candidate. A cache also
  holds N's NIP-09 deletion, a `kind:5` event that never matches a `kind:1` filter and so is
  never itself a candidate — yet the cache's support for N's id still returns that deletion,
  and the one reduction (§3) drops N because of it.
- Worked example: a filter naming one exact, older id. A source's support for that id's
  coordinate returns a newer version as the coordinate's `newest` fact. That excludes the old
  id from the result; the newer id, which the filter never named, does not appear in its
  place.

## 3. One reduction, then admission, then each filter's limit

Teaches the fixed order applied once to the whole combined set, never per source and never
repeated per filter: drop anything a deletion applies to, drop anything expired as of now,
drop anything a newer coordinate version supersedes. What survives is then admitted by the
resolved scope's relay set — `None` admits everything, `Some` admits a record whose relay-fact
keys intersect it, an intended relay (`None` in its own map) counting exactly like an observed
one. Only after that does each filter's own `limit` trim the result, independently, over that
one shared surviving set.

- Table: the three ways a candidate is dropped before admission (deleted, expired,
  superseded) against the one way it survives reduction but still doesn't appear (not
  admitted).
- Trace: one `query` call with two filters, `kind:1 limit:1` and `kind:0 limit:1`. Reduction
  and admission run once over every candidate from both filters combined; each filter's own
  limit is then applied separately to that shared surviving set — which is why the returned
  list can hold two records even though each filter alone asked for one.

## 4. Ephemeral events: delivered, never retained

Teaches that an ephemeral full record (kind 20000–29999) never touches direct state, the
reduction in §3, or the cache. Events still merges the same id's support — body and relay
facts from every ordinary source — before matching it, then checks the merged record against
each open observation's own filter and admission set, pushing a match straight into that
observation's own queue. Nothing holding an occurrence makes it outlive the queue it sits in.

- Trace: two sources know the same ephemeral id — one lists it intended at relay A, the other
  observed at relay B. The combined relay map carries both facts, and an observation admitting
  only A, or only B, each independently qualifies, the same admission rule §3 uses for a
  retained record.
- Note: draining the queue (`occurrences().next()`) and waking for it (`changes()`) are the
  live-value mechanics Reading's guide covers; this section is about what lands in the queue
  and why it is never also a `records()` result.

## 5. What makes an observation recompute

Teaches that an observation holds its own filters, cache choice, admission set, and a cache
snapshot taken once at `observe` or `refilter` time (§6). Three things make it recompute its
whole `records()` selection from scratch: an admitted direct update, a source being added, a
retained record's own expiry firing. Each one re-runs the full combined selection for every
open observation — not a patch of the one record that changed. A gate held across registering
an observation and taking its first selection is what keeps a record admitted at that exact
moment from being lost between the two steps.

- Trace: one thread opens an observation for `kind:1` while another calls `update` with a
  matching note at the same moment. Whichever happens first, the observation's very first
  `records()` read already contains the note.
- Trace: a note tagged to expire in one second, admitted with no observation open yet. An
  observation opens after that, and nothing else touches Events again. One second later its
  `records()` is already empty — woken by Events' own expiry worker, which tracks the one
  nearest deadline across every open observation, not by a second input.

## 6. The cache is a one-shot snapshot, not a live source

Teaches the one way the optional cache differs from an ordinary source: it is read exactly
once per observation, at `observe` and again at each `refilter`, and that snapshot is then
combined the same way on every later recompute until the next refilter — never reread on its
own. A failed read at that moment yields an empty snapshot for that one caller only, with no
retry and no effect on any other open observation's own snapshot. Every useful non-ephemeral
update is still queued to the cache for physical persistence regardless of any read's cache
choice — `cache: false` governs only that one read, never a write.

- Trace: two observations open with cache on. The first's read succeeds and the second's
  fails. The first keeps its cache candidates for its lifetime; the second has none until it
  is explicitly refiltered; a later direct update still reaches both the same way.
- Table: what one `cache: false` removes (that read's own cache candidates and support)
  against what stays untouched (direct records, every other source, every write to the
  cache).

## 7. Implementation status

Teaches what is built against what is genuinely still open, for this topic only.

Built: the whole candidate/support/reduction/admission pipeline (§2–§3), the per-observation
occurrence queue (§4), the shared mutation gate and expiry worker behind observation refresh
(§5), the one-shot cache snapshot (§6).

Open: the shape of a batch of records arriving together at this admission boundary, and how a
non-validation error inside such a batch would be reported — `update` takes one record at a
time today, with no batched entrypoint.

Current-only fact, not a gap: the generic `add_source` extension point exists and is exercised
by its own tests; no production crate is wired through it today. The cache is the only
contributor currently assembled into a running `Fava`, through its own dedicated path rather
than `add_source`.
