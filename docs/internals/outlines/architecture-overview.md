# Architecture overview — section outline

Plans `docs/internals/architecture-overview.md`, the first internals guide. Verified research
backing each section (spec/source citations, status labels) lives separately in
`architecture-overview.research.md` — not part of this plan or the published guide.

**Answers:** which owner is responsible for what, and how does one app operation move between
them. **Depth:** responsibilities, cross-crate dependencies, app-visible flows, offline behavior,
lifecycle — the finished design, not what's built today where the two differ.

**Out of scope:** single-crate implementation detail (SQLite schema, JSON layout, WebSocket
framing), naming/API-spelling decisions, status reporting beyond the few places a settled behavior
genuinely isn't built yet.

---

## 1. How fava2 is assembled

**Covers:** one owner per fact, never polling each other; containment as the design goal; `fava`
as assembly-only, holding no domain state; protocol/router crates as consumers above the surface.

**Artifacts:**
- Ownership/dependency table — holds / depends on / never does, one row per owner.
- Direction-of-knowledge figure — the arrow only ever pointing down into `fava`.
- The `Fava::new` assembly trace, in order.

## 2. One operation's context: the scope and the scoped handle

**Covers:** one scope → one handle → every operation is a method on it; what each field decides;
a scope reaches the reads a helper opens inside the operation it's fulfilling.

**Artifacts:**
- `Scope`/`Sources` field table.
- Worked two-level example: a scope, a subscribe, `fava-follows`' real signature as the helper
  mechanism.

## 3. The read: one event level, one matching owner

**Covers:** Events as the sole matching/replacement/deletion/expiry/counts owner; the relay-fact
map (absent/intended/observed) as the one admission vocabulary; the optional cache as one
contributor to a read, not the read model itself; ephemeral events as the one exception to
retained state.

**Artifacts:**
- Read-path figure — one-shot and live reads meeting at one combined selection.
- Relay-fact table.
- A merge trace: one event id, unsigned → signed → confirmed by a relay.
- A "who owns which Nostr rule" list.

## 4. The one way state is observed

**Covers:** one current value per producer, a payload-less wake, derived values recomputed on
read; a producer's transition finishing before any wake runs; a view keeping its own work alive
past the handle that opened it; ephemeral occurrence queues as the one exception.

**Artifacts:**
- Snapshot-and-wake sequence diagram.
- "Everything observed the same way" table.

## 5. Publishing: an accepted intent, then signing, then delivery

**Covers:** accept produces a durable intent before any network operation; signing and routing
proceed independently of each other and of the call; delivery is only ever an actual relay fact;
one shared sink carries both relay-sourced and published records into Events.

**Artifacts:**
- Publish sequence diagram.
- One-sink, two-producer figure.
- A facts-versus-non-facts list for what counts as delivery evidence.
- A signing-state table: not yet asked / waiting / errored / stopped / signed-but-refused.

## 6. Reaching relays: routing, connections, and authentication

**Covers:** Routing answers from memory only and grows as routers learn more; a relay connection
identified by exactly `(URL, required account)`; registry/creation/lifetime as a separate,
crate-level concern; authentication as an app policy chain that blocks nothing while it runs.

**Artifacts:**
- A routing-pass trace: destinations growing over two passes.
- A relay-identity figure: one URL, three separate connections.
- An AUTH timeline: challenge → policy chain → sign → relay settles it.
- A responsibility-split table.

## 7. Offline-first: what holds without a network, and where the limits really are

**Covers:** being offline as an ordinary state, reached through the same asynchronous path as any
other event — not instant, not an error path; local acceptance versus actual relay confirmation;
the read's own admission rule still applying to an offline-accepted event; the optional cache as
one source of history among several; what's guaranteed about a queued cache write within a running
process.

**Artifacts:**
- A full offline-publish walkthrough, crossing most sections above.
- An "observed versus may conclude" table.

## 8. Starting, restoring, and stopping

**Covers:** fava2 persists nothing of its own; Publications restores retained intent through the
ordinary read path, no special-case read; only genuinely outstanding work resumes; shutdown as one
explicit, shared completion that stops every owner in order, Events last.

**Artifacts:**
- A startup trace.
- A shutdown ladder, with the reason for each step.
- A "what fava2 does not persist" list.

## 9. What's settled but unbuilt, and what's genuinely undecided

**Covers:** keeping "decided but not yet built" distinct from "nobody has decided this yet."

**Artifacts:**
- A settled-but-unbuilt list.
- A genuinely-undecided list.

---

## Guides that go deeper

Offline-first; Event lifecycle; Queries and subscriptions; Live state and notifications; Scopes and
request context; Routing; Accounts and signing; Publishing and delivery; Relay connections and
shared requests; Relay authentication; Local data and persistence; Startup and shutdown; Building
features from the core.
