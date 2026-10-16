# Architecture overview — section outline

## What this outline is for

Plans `docs/internals/architecture-overview.md`, the first internals guide. It answers one
question for someone who has to work across fava2's crates: *which owner is responsible for what,
and how does one app operation move between them?* It describes the finished design — what fava2
will be — at overview depth: responsibilities, cross-crate dependencies, the flows an app actually
causes, offline behavior, and lifecycle.

Out of scope: how any single crate does its own job alone (no SQLite schema, no JSON file layout,
no WebSocket framing), and anything that is a documentation choice rather than a product decision
(naming, API spellings, implementation-status reporting beyond the few places a settled behavior
genuinely isn't built yet).

For each section below: the core idea it covers, and the illustrative artifacts — diagrams,
tables, worked examples — the guide uses to teach it. Verified research backing each section
(spec citations, source citations, open questions resolved along the way) lives separately in
`architecture-overview.research.md` and is not part of this outline or the published guide.

---

## 1. How fava2 is assembled

**Core idea.** fava2 is a set of owners that each hold one fact and never ask each other about
state they don't own; they publish current values and react to changes. The design goal is
containment: a part that goes wrong can be rewritten without taking the rest with it, and a caller
never has to know why its work isn't finished yet. `fava` itself is the assembly: it builds the
owners, wires them once, hands each call to the owner that answers it, and holds no domain state.
Protocol and router crates sit *above* that surface and consume it exactly as an app does.

**Illustrative artifacts.**
- The ownership/dependency table — one row per owner: what it holds, what it depends on, what it
  must never do.
- A direction-of-knowledge figure — the arrow only ever pointing down into `fava`, with the
  protocol/router tier on top and the dependency-free leaves at the bottom.
- The `Fava::new` assembly trace, in order: build the record sink, build Events over the optional
  cache, build Accounts/Routing and the relay registry, build Subscriptions and Publications, start
  the drain thread.

## 2. One operation's context: the scope and the scoped handle

**Core idea.** Every app operation carries a resolved context — which account acts, whether relay
work happens at all, which relays, whether reads consult the cache — and that context travels one
way: an app applies a scope and gets a handle, and every operation happens on that handle. There is
no second way to express any of those constraints. The scope reaches the reads an operation causes
internally, including inside a protocol helper.

**Illustrative artifacts.**
- The `Scope`/`Sources` field table — one row per field: what it decides, what it deliberately does
  not decide.
- A worked two-level example: one scope, a subscribe inside it, and `fava-follows`' real signature
  showing a helper opening its own read on the caller's handle.
- A short "what's deliberately not a parameter" list, each item paired with the rule it would
  otherwise violate.

## 3. The read: one event level, one matching owner

**Core idea.** Every read resolves against one level of events, and `fava-events` is the one owner
that decides what's in it: NIP-01 matching, replaceable/addressable replacement, NIP-09 deletion,
NIP-40 expiry, and counts. An event record carries its body plus one relay-fact map, and that map
is the entire vocabulary for "where did this come from" — absent, intended, or observed. The
optional physical cache sits behind this selection, not inside it; turning it off removes exactly
one contributor, never a write choice.

**Illustrative artifacts.**
- The read-path figure: one-shot and live reads meeting at Events' one combined selection, then
  reduce, then admit by the relay-fact map, then limits.
- The relay-fact table: absent/intended/observed, crossed with what each admits under an ordinary
  read versus an exclusive one.
- A merge trace: one event id arriving unsigned, then signed, then confirmed by a relay — the same
  record updated in place each time.
- A "who owns which Nostr rule" list, for the deeper guides to point back to.

## 4. The one way state is observed

**Core idea.** Every changing value in fava2 is published the same way: one producer holds one
current immutable value, any number of views observe it, and a wake carries no payload — only "read
again." Derived values compose other live values and recompute only when read. A producer finishes
its own transition before any wake runs, and a view can keep its own underlying work alive
independent of the handle that opened it.

**Illustrative artifacts.**
- A snapshot-and-wake sequence diagram, annotated with where the lock is and isn't held.
- An "everything observed the same way" table: subscription results, connection state, REQ
  progress, route destinations, account/signer state, publication facts.
- A short note on the ephemeral-event exception: a per-read occurrence queue instead of a
  coalesced current state.

## 5. Publishing: an accepted intent, then signing, then delivery

**Core idea.** A publish call hands over an event and nothing else; the account and destinations
come from the scope. What it produces immediately is an accepted intent — a durable record holding
the event, its destinations, and each destination's answer so far. From there, signing and routing
proceed independently of each other and of the call itself. Delivery is only ever established by an
actual fact from a relay. Relay connections and Publications both hand events to Events the same
way, through one shared asynchronous sink.

**Illustrative artifacts.**
- The publish sequence diagram: accept → emit on the sink → (concurrently) sign / route → send per
  committed destination → record each relay's factual answer.
- The one-sink, two-producer figure: Relay and Publications both emitting onto the sink that drains
  into Events, with the verify-at-the-edge check drawn on the relay side only.
- A facts-versus-inference list: what counts as evidence about a destination, and what doesn't.
- A signing-state table: not yet asked / asked and waiting / asked and errored / stopped / signed
  but refused.

## 6. Reaching relays: routing, connections, and authentication

**Core idea.** Three owners stand between an operation and a socket. Routing answers "which
relays?" from memory only, in one pass, and its answer only grows as routers learn more. A relay
connection is identified by exactly `(URL, required account)` and owns everything about that one
connection. Registry, creation, and lifetime of the set of relays is a separate concern, in its own
crate. Authentication is policy only — the wire mechanics live with the connection that received the
challenge — and is an ordered, asynchronous chain of policies that blocks nothing while it runs.

**Illustrative artifacts.**
- A routing-pass trace: three routers, two pubkeys, one slow lookup — the first pass returns what's
  in memory, a later wake adds a destination, nothing already found is removed.
- A relay-identity figure: one URL, three identities (no account, Alice, Bob), three separate
  connections.
- An AUTH timeline: challenge arrives → policies asked in order → first decision wins (or the
  explicit fallback) → Accounts signs → the relay's own answer settles it.
- A responsibility-split table: which relays / this connection's traffic / the set of relays / AUTH
  policy, one owner per row.

## 7. Offline-first: what holds without a network, and where the limits really are

**Core idea.** fava2 treats being offline as an ordinary state, not an error path: a publish with
no network and no available signer becomes visible at once, unsigned, in every matching read, and
continues once the world allows it. The limits follow from the same mechanics rather than being
separate rules: local acceptance is not confirmation, visibility still obeys each read's own
admission rule, and the optional cache is one source of history, not the only one.

**Illustrative artifacts.**
- A full offline-publish walkthrough: airplane mode → publish → process restart → signer returns →
  network returns → routing finishes → relays answer — one narrative crossing most of the sections
  above.
- A "what you observed vs. what you may conclude" table.
- A short loss-boundaries note distinguishing runtime-queued cache work, the optional cache's
  contents after a crash, and durable publication intent.

## 8. Starting, restoring, and stopping

**Core idea.** fava2 holds no persistence of its own; everything that comes back after a restart
comes from the app. Publications reloads every retained record and re-emits it on the ordinary
path, so restored intent needs no special-case read; only genuinely outstanding work resumes.
Shutdown is the mirror image: explicit, a single shared completion, closing admission immediately
and stopping every owner in an order that leaves Events last.

**Illustrative artifacts.**
- A startup trace: app supplies accounts/cache/store/routers → assembly builds owners and the drain
  → retained intents reload and re-emit → outstanding work resumes by asking again.
- A shutdown ladder: the actual stop order, with the reason for each rung.
- A short "what fava2 does not persist" list.

## 9. What's settled but unbuilt, and what's genuinely undecided

**Core idea.** Two different kinds of status, kept apart so a reader doesn't mistake "not written
yet" for "not decided yet": requirements that are settled design but not yet implemented, and the
small number of questions that are genuinely still open.

**Illustrative artifacts.**
- A "settled, not yet built" list: the relay-pool crate move, the async app-facing signing door, the
  ordered AUTH policy chain, request debounce/union/coverage, the app-facing publication-facts
  surface.
- A short "genuinely undecided" list: the single-relay getter's eventual home, the admission-edge
  batch shape.

---

## Guides that go deeper

Offline-first; Event lifecycle; Queries and subscriptions; Live state and notifications; Scopes and
request context; Routing; Accounts and signing; Publishing and delivery; Relay connections and
shared requests; Relay authentication; Local data and persistence; Startup and shutdown; Building
features from the core.
