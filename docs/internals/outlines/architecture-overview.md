# Architecture overview — section plan

Plans `docs/internals/architecture-overview.md`. For each section: what it teaches, and the
illustrations it uses. Citations and implementation-status labels live separately in
`architecture-overview.research.md`.

**Teaches:** which owner holds what, and how one app operation crosses crates.
**Depth:** responsibilities, cross-crate dependencies, app-visible flows, offline behavior,
lifecycle — the finished design.
**Not covered:** a single crate's own internals (storage schemas, store file layouts, WebSocket
framing), API spellings for unsettled interfaces, status beyond §9.

**Opening.** What the app supplies, split between runtime pieces (accounts and signers, a
transport) and the stores that carry data across a restart — a publication store and a required
event cache. Then the four mechanisms the design rests on: one scope per operation, one event
level split across fava-events and fava-observations, one synchronous callback, one way to observe a value.

---

## 1. The owners

Teaches the crate map, and the two distinctions the table alone does not carry: the registry
creates relays and bounds their lifetime while connection demand lives on each relay, and `fava`
holds assembly and lifecycle state but no domain state. Also where protocol and router crates
attach — fava-router-outbox on the full `fava` surface, fava-router-fallback on the routing engine alone.

- Owner table — owns / built on, one row per crate.
- Dependency figure — everything pointing down into the four leaf crates.
- `Fava::new`, step by step.

## 2. A scope is one operation's context

Teaches scope → handle → operations as methods on it, what each field selects, and that an
operation's scope reaches the reads its helpers open. The work set and the admission set are
separate things, and each gets its own short passage.

- Real `fava.scoped(...)` + `subscribe` sample.
- Field table, with work set versus admission set spelled out under it.
- `fava-follows`' signature as the helper-scope mechanism.

## 3. Reading events

Teaches fava-events as owner of merging, provenance and the replacement/deletion/expiry facts, with
fava-observations as the sole owner of matching, admission and limits built on those facts; the
relay map as the one provenance vocabulary, with an observed timestamp coming from an
arriving event or from that relay's `OK` true; ephemeral events as ordinary retained records
whose cache write the shared runtime excludes before enqueueing, with no backend-specific
exclusion left to any adapter; the cache as a required contributor to a read.

- Cross-crate trace: `subscribe` → observation + route → REQ → verification at the receiving
  connection → the shared callback → quick fava-events handoff → fava-events-owned processing → fava-observations'
  `change_callback` → wake → the app's bound records view.
- Selection figure — one-shot and live reads meeting at one combined selection.
- Relay table (absent / intended / observed), ordinary versus exclusive read.
- One id, three arrivals: unsigned → signed → observed.
- Rule-ownership table.

## 4. Observing a value

Teaches snapshot-and-wake: one current value per producer, advisory payload-less wakes, coalescing,
a view as a cursor that a reader binds once, derived values recomputed on read, work retention as
an opt-in registration a subscription's result views carry, and reactive filters as the capability
this buys.

- Producer-to-views sequence figure.
- "Everything observed the same way" table.

## 5. Publishing

Teaches acceptance as durable intent before any network operation, signing and routing proceeding
independently, delivery confirmed by the relay, and the shared synchronous callback carrying both
producers.

- Accept → sign → route → send figure.
- Signing-state table: not asked / waiting / errored / stopped / signed-then-refused.
- Delivery evidence: the two facts that count, and what does not count.

## 6. Reaching relays

Teaches fava-routing answering from memory and growing, connection identity as `(URL, required
account)` with the required account constraining which account may authenticate rather than whether
one does, passive observation, request sharing and the never-rewritten rule, and AUTH as an ordered
async policy chain that blocks nothing — falling through on no decision, ending on a decision either
way.

- `Outbox::new` + `install` sample.
- fava-routing-pass trace: one route growing across two passes.
- Connection-identity table: one URL, three connections.
- AUTH timeline: challenge → chain → sign → the relay's answer, with open REQs and waiting sends
  written again on success.

## 7. Offline

Teaches offline as an ordinary state and the three limits that follow from the mechanics: each
read's own admission still applies, confirmation takes a relay's acknowledgment or returned event, a cache is one source of
history. A failed cache read contributes nothing — no candidates and no supporting facts. Separates
the in-process queued-write guarantee from crash durability and from the publication store's
contract.

- Offline-to-delivered walkthrough, crossing most sections above.
- "Observed / supports / does not support" table.

## 8. Starting and restoring

Teaches that fava2 persists nothing of its own, that fava-publications calls the shared synchronous
callback with every retained record during `Fava::new`, in order, before construction returns, and
that only outstanding work resumes.

- Startup/restore trace.

## 9. Implementation status

Teaches the difference between settled-but-unbuilt and undecided, in two short lists.
