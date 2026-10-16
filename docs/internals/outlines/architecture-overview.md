# Architecture overview — section plan

Plans `docs/internals/architecture-overview.md`. For each section: what it teaches, and the
illustrations it uses. Citations and implementation-status labels live separately in
`architecture-overview.research.md`.

**Teaches:** which owner holds what, and how one app operation crosses crates. **Depth:**
responsibilities, cross-crate dependencies, app-visible flows, offline behavior, lifecycle — the
finished design. **Not covered:** single-crate internals (SQLite schema, publication store layout,
WebSocket framing), API spellings for unsettled interfaces, status beyond §9.

**Opening.** The four mechanisms the whole document rests on: one scope per operation, one event
level, one record sink, one way to observe a value.

---

## 1. The owners

Teaches the crate map and the boundaries the later sections cross: Events' world is events and relay
URLs; the cache is a physical boundary behind it; Accounts is the one signing door; a `Relay` is one
connection; the registry owns the relay set's lifetime while demand lives on each relay; `fava` is
assembly.

- Owner table — owns / built on, one row per crate.
- Dependency figure — everything pointing down into the three leaf crates.
- `Fava::new`, step by step.

## 2. A scope is one operation's context

Teaches scope → handle → operations as methods on it, what each field selects, and that an
operation's scope reaches the reads its helpers open.

- Real `fava.scoped(...)` + `subscribe` sample.
- Field table, with the work-set versus admission-set split called out under it.
- `fava-follows`' signature as the helper-scope mechanism.

## 3. Reading events

Teaches Events as the sole owner of matching, replacement, deletion, expiry, counts and relay
admission; the relay-fact map as the one provenance vocabulary; ephemeral events as occurrences
rather than retained state; the cache as one contributor to a read.

- Cross-crate trace: `subscribe` → observation + route → REQ → verify at the edge → sink → drain →
  `Events::update` → wake → app read. The document's centerpiece flow.
- Selection figure — one-shot and live reads meeting at one combined selection.
- Relay-fact table (absent / intended / observed), ordinary versus exclusive read.
- One id, three arrivals: unsigned → signed → observed back.
- Rule-ownership table.

## 4. Observing a value

Teaches snapshot-and-wake: one current value per producer, payload-less wakes, coalescing, derived
values recomputed on read, a view outliving the handle that opened it, and reactive filters as the
capability this buys.

- Producer-to-views sequence figure.
- "Everything observed the same way" table.

## 5. Publishing

Teaches acceptance as durable intent before any network operation, signing and routing proceeding
independently, delivery as a relay fact only, and the shared sink carrying both producers.

- Accept → sign → route → send figure.
- Signing-state table: not asked / waiting / errored / stopped / signed-then-refused.
- Delivery evidence: the two facts that count, and what does not count.

## 6. Reaching relays

Teaches Routing answering from memory and growing, connection identity as `(URL, required account)`,
passive observation, request sharing and the never-rewritten rule, and AUTH as an ordered async
policy chain that blocks nothing.

- `Outbox::new` + `install` sample.
- Routing-pass trace: one route growing across two passes.
- Connection-identity table: one URL, three connections.
- AUTH timeline: challenge → chain → sign → the relay's answer settles it.
- Responsibility table.

## 7. Offline

Teaches offline as an ordinary state and the three limits that follow from the mechanics: each
read's own admission still applies, confirmation takes a relay fact, a cache is one source of
history. Separates the in-process queued-write guarantee from crash durability and from the
publication store's contract.

- Offline-to-delivered walkthrough, crossing most sections above.
- "Observed / supports / does not support" table.

## 8. Starting, restoring, stopping

Teaches that fava2 persists nothing of its own, that restore re-emits every retained publication
record and resumes only outstanding work, and that shutdown is one retained completion closing
admission first and Events last.

- Startup/restore trace.
- Shutdown ladder with the reason for each step.

## 9. Implementation status

Teaches the difference between settled-but-unbuilt and undecided, in two short lists.

---

## Guides that go deeper

Offline-first; Event lifecycle; Queries and subscriptions; Live state and notifications; Scopes and
request context; Routing; Accounts and signing; Publishing and delivery; Relay connections and
shared requests; Relay authentication; Local data and persistence; Startup and shutdown; Building
features from the core.
