# Architecture overview — section outline

Scope: the finished cross-crate design — what each owner is responsible for, how a call moves
between owners, and the lifecycle (offline, startup, shutdown) at the depth an overview needs.
Store/transport internals (SQLite, JSON file layout, WebSocket framing) are out of scope; so is
anything one crate does alone with no cross-crate flow. Each later guide in the tracked set covers
one of these sections in depth; this guide does not duplicate that depth, only the shape that makes
the deeper guides make sense together.

Evidence cites `docs/specs/<area>.md` **Design** sections (the area's current finished design) and,
where a fact is explicitly open or disputed, its **Assumptions** entry. Numbered assumption IDs
(`A1`, `A12`, …) are the spec's own numbering, not invented here. Nothing below proposes a type,
method or field the cited spec does not already state.

## 1. The shape of an app on fava2

**Core idea.** An app builds one `Fava`, which owns no domain state itself. Every operation —
`sign`, `publish`, `query`, `count`, `watch`, `subscribe` — runs on a `FavaHandle` carrying a
resolved `Scope`; `Fava` has no second, direct door to any of them.

**Evidence.** `docs/specs/fava.md:420-427` (one entry point, owns only shared defaults, depends on
no router/protocol crate), `fava.md:462-467` (A8: no direct `sign`/`publish`/… methods),
`docs/specs/scope.md:870-878` (`FavaHandle` has exactly six operations; `scoped` is the only way to
vary one call's context).

**Artifacts.** The `Fava::new` assembly sample at `fava.md:431-450`; the `scoped(...)` call sample
at `scope.md:880-887`. A short composition diagram (app → `FavaHandle` → named owner) can be built
from these without adding any call the samples don't already show.

## 2. The owners: one crate, one fact

**Core idea.** Each fact in fava2 has exactly one owner crate: Accounts (signers and the current
account), Events (useful-event selection and observation), the event store (physical persistence),
Publications (durable publish intent), Subscriptions (the one read level), Routing (destination
choice), Relay (one connection's wire/auth/document/progress facts), Authentication (the AUTH
policy), Live values (the one change-signal primitive every owner reuses).

**Evidence.** `docs/specs/boundaries.md:1-10` (the owner list and the one-fact-one-owner rule);
per-owner Design sections: `events.md:842-911`, `event-store.md:799-822`, `publications.md:1458-1481`,
`accounts.md:578-605`, `subscriptions.md:971-1004`, `routing.md:841-850`, `relays.md:1066-1094`,
`authentication.md:656-669`, `live-values.md:433-450`.

**Artifacts.** A table (owner → what it owns → what it never does) assembled directly from the
cited Design sections; no fact in the table should need text beyond what's already written there.

## 3. Live values: the one way every owner reports change

**Core idea.** `fava-live`'s `Value<T>`/`Live<T>` is the single change-signal primitive. A wake
carries nothing — it says "maybe changed, read again" — and every owner that exposes something
that changes (accounts, subscriptions, relay connection state, routes, watches) exposes it as a
`Live<T>` built on the same primitive, never a bespoke one.

**Evidence.** `docs/specs/live-values.md:433-461` (the producer/view split, wake-carries-nothing
rule, no added combinators per the user's own "keep the combinators thing out"), `live-values.md:488-498`
(the full list of where it's reused: Subscriptions, Accounts, Relays, Routing, Events).

**Artifacts.** The reuse list at `live-values.md:488-498` doubles as the cross-crate map for this
section; no new example needed beyond picking two or three rows (e.g. `Relay::connected()`,
`Accounts::live()`) to show the same shape recurring.

## 4. Scope: the one context every operation carries

**Core idea.** `Scope` is the single way an operation says which account acts, whether it touches
relays and which ones, and whether it reads the cache. There is no second way to express any of
these (no `with_account`, no `only`, no relay selector on a request).

**Evidence.** `docs/specs/scope.md:836-868` (the `Scope`/`Sources` shape and what each field
decides), `scope.md:870-878` (one handle, one `scoped` door), `scope.md:889-913` (how reads and
publishes each consume the resolved scope).

**Artifacts.** The `Scope`/`Sources` struct and the Bob-on-relay1 sample at `scope.md:840-887`; the
simple-groups protocol-helper sample at `scope.md:920-924` showing a protocol crate handing back a
`Scope` rather than inventing its own context mechanism.

## 5. Publishing: from an app's intent to a durable record

**Core idea.** `Publications::publish` turns an `EventInput` into a retained `Publication` at once,
with nothing on the network required — publishing works offline by construction, not as a special
case. The record exists from admission and is visible to reads immediately, unsigned if needed.

**Evidence.** `docs/specs/publications.md:1460-1467` (publish returns `Publication` at once; "works
offline"), `publications.md:1499-1506` (Visibility: visible from the moment `publish` returns,
whatever its delivery state; signing replaces the event in place, same id).

**Artifacts.** The publish/poll sample at `publications.md:1469-1479`. A sequence sketch (app →
`Publications::publish` → retained record → signing → destinations → sends) can be drawn directly
from the Design subsections already read (`Publishing`, `One publication`, `Signing and
acceptance`, `Destinations and answers`) without adding any step they don't name.

## 6. Signing: how a publication gets its signature

**Core idea.** Signing goes through Accounts alone. A signer returns only a signature string;
Accounts attaches it to the already-fixed payload, and nothing downstream re-verifies it. Waiting
for an unavailable signer is a normal, visible wait, not a failure.

**Evidence.** `docs/specs/accounts.md:606-638` (`Signer` trait returns only a signature string;
"Publications does not compare or verify it again"), `accounts.md:640-653` (an account's reads/
publishes use `Fava::scoped`'s `Scope::account`; naming none uses the current account),
`docs/specs/boundaries.md:54-64` and `docs/specs/product.md` 2026-10-10/2026-10-14 entries (no
re-checking our own signer's own output).

**Artifacts.** None invented; this section only needs the `sign`/`wait_and_sign` description at
`accounts.md:618-638`, read alongside Publications §"Signing and acceptance" to show the same fact
(one signature string, attached once) from both sides of the call.

**Open, sourced.** Whether the async, app-facing shape of this path (how an app observes a pending
signature) is finished is explicitly unresolved: `accounts.md:518` and `:570` mark open items on
"one way of signing" and the all-zero-signature placeholder; the governing brief for this guide
states app-facing async signing is "a required outcome, still unfinished" and that this guide must
not invent its final shape. This guide states the mechanism that exists (one signature string
through Accounts) and marks the app-facing async completion as open, not settled.

## 7. The event level: how admitted material and retained publications combine

**Core idea.** `fava-events` is the one owner of which events are "useful" (selection, replacement,
deletion, expiry, counts). It makes no trust or validation judgment — that happens at whatever edge
admits an event — and it combines retained publications with accepted events into one level that
every read sees the same way.

**Evidence.** `docs/specs/events.md:842-867` (ordinary `EventRecord`, one relay-fact map, no
intended/observed proof-wrapper types), `events.md:889-911` (per-kind admission: ephemeral, held
copy, replaceable/addressable, deletion, other), `docs/specs/subscriptions.md:1000-1003` (a
publication is part of the level from admission, as a `Source::Local` record).

**Artifacts.** The per-kind admission list at `events.md:895-906` is already a ready-made table
(event kind → store? → deliver?). No new example needed.

## 8. The physical cache: what persists, what doesn't, who decides

**Core idea.** The event store is a cache, not a source of truth: Events decides what's useful and
hands it to the cache for background persistence; a physical read/write failure never surfaces to a
query or observer, only to the cache's own status. This is deliberately not a backend-implementation
guide — no SQLite schema, no file format.

**Evidence.** `docs/specs/events.md:861-867` (automatic persistence after Events' own selection,
without waiting for physical storage; cache-read failure gives an empty contribution; scope's cache
flag controls reads only, never suppresses writes), `docs/specs/event-store.md:799-816` (the
`StoreBackend` slice; no worker or observation policy in the backend itself), `event-store.md:864-866`
("The store is a cache. Durability is each store's choice, and losing recent saves is acceptable").

**Artifacts.** None invented; one short "what crosses this boundary" list (ordinary `EventRecord`
in, candidate records + relay/deletion/coordinate facts out) drawn from `event-store.md:799-821`.

## 9. Reading: query/count/watch/subscribe over one level

**Core idea.** Four operations — `query`, `count`, `watch`, `subscribe` — read the same event level
through one code path; they differ only in whether they touch relays and whether they stay open.
Live inputs (a follow list, the current account) make a subscription's filters themselves reactive.

**Evidence.** `docs/specs/subscriptions.md:981-998` (the four-operation table and shared admission/
matching/replacement/deletion/expiry/ordering/limits path), `subscriptions.md:1016-1021`
(`LiveFilter` taking live sets; a read built on the current account follows account switches).

**Artifacts.** The operation table at `subscriptions.md:983-988`; the live-follow-list subscribe
sample at `subscriptions.md:1007-1013`.

## 10. Routing: choosing destinations without the reader or publisher knowing how

**Core idea.** Routing picks relays for a read or a publish without either side knowing which
routers exist or why a relay was picked. Destinations stream in as routers learn more; an unfinished
route is still usable, so a read or a send never waits for every router to finish.

**Evidence.** `docs/specs/routing.md:843-849` (routed only when relay work is enabled and no
exclusive set is supplied; neither Subscriptions nor Publications knows which routers exist),
`routing.md:883-911` (the one-pass-per-change engine; "an unfinished update is usable"),
`routing.md:919-926` (the built-in router table: `AppRelays`, `RelayHints`, `Outbox`, `Fallback`).

**Artifacts.** The router-install sample at `routing.md:856-863`; the built-in router table at
`routing.md:921-926`; the Alice-replies-to-Bob worked example at `routing.md:947-957` showing a
route growing across two passes without inventing a new scenario.

## 11. Relay connections: identity, REQ sharing, and the pool boundary

**Core idea.** `fava-relay` owns one connection's wire, auth, document and progress facts, keyed by
`(URL, required account)`. REQs on one relay are deduplicated and shared before and after sending; a
sent REQ is never replaced, only referenced or added to.

**Evidence.** `docs/specs/relays.md:1086-1101` (relay identity and connection-holds-while-held
rule), `relays.md:1103-1120` (REQ debounce-then-share before sending; never-replaced after sending),
`relays.md:1117-1120` ("A REQ yields no events": what the relay sends goes to `Events::accept`,
never straight to a caller).

**Artifacts.** The relay-verb sample at `relays.md:1075-1084`.

**Open, sourced.** Where the registry that creates and tracks one `Relay` per `(URL, required
account)` lives is unsettled across sources: `relays.md:1070-1073` and `fava.md:453-456` describe
`Fava` itself holding that registry; `relays.md:1052-1056` (`A35`) marks *who holds connection
demand* as explicitly open, and the ledger (`relays.md` lines ~652, ~815) records a separate
`fava-relay-pools` crate as the place for pool registry/creation/lifetime. The brief governing this
guide states the `Fava`-held registry described in the Design section is current implementation,
not target authority, and that the sole relay-getter placement "remains undecided; do not settle it
in docs." This guide states the connection/REQ facts above (settled, cited) and marks registry
*placement* — which crate's door an app calls — as open, not resolved here.

## 12. Authentication: the policy, the challenge, and what resumes

**Core idea.** One `AuthenticationPolicy` answers every AUTH challenge for the whole `Fava`,
handled inside the connection that received it. Nothing that waits (a REQ, a COUNT, a send) knows
about authentication; it only knows it is waiting, and resumes when the connection's state changes.

**Evidence.** `docs/specs/authentication.md:660-668` (one policy, declines by default, is a trait
not a required closure, nothing polls), `authentication.md:670-687` (challenge handling: policy
asked at once, without waiting for a refusal; `OK` true/false settles it), `authentication.md:703-709`
(what waits knows nothing about auth, only that it's waiting; no deadline).

**Artifacts.** None invented; the three Design subsections above ("The policy", "When a challenge
is answered", "What waits, and how it ends") already lay out the full state sequence an overview
needs; a state diagram (requested → declined/accepted → authenticating → authenticated/failed) can
be drawn from them one-to-one.

## 13. Offline-first and lifecycle, at a glance

**Core idea.** Two lifecycle facts recur across owners and deserve a cross-crate summary here, with
full mechanics left to their own guides: (a) a publish is visible, queued and resumable whether or
not a signer or network is available at the moment it's made; (b) `Fava::shutdown()` stops admission
at once and resolves only after every owner has stopped, with Events closing last.

**Evidence — offline-first.** `docs/specs/product.md` (2026-09-03 and 2026-08-18 entries: offline
publishing must work, "the event becomes immediately visible … in observers that have filters
matching," continuing once online; "faulty disk protection" is explicitly not the same requirement
and is not needed), `publications.md:1499-1506` (visibility from the moment `publish` returns,
unsigned or signed).

**Evidence — shutdown.** `docs/specs/fava.md:479-482` ("`Fava::shutdown()` starts whole-Fava
closure and resolves after every owner has stopped; Events closes synchronously last"),
`fava.md:411-418` (`A18`: shutdown starts each owner's own stop, waits, then closes Events; does
not translate owner results or flush caches), `docs/specs/events.md:933` (`Events::shutdown()`
closes the owner), `docs/specs/relays.md:1149-1153` (whole-Fava shutdown stops admission at once
and resolves only after every owner task has finished; today's managed relay registry has no
shutdown API of its own — an instance of the open registry-placement question in §11).

**Artifacts.** No new diagram needed beyond pointing each lifecycle fact at the owner section above
it (Publications for offline visibility, Fava/Events/Relays for shutdown ordering); the dedicated
Offline-first guide and a future startup/shutdown guide carry the full mechanics.

## 14. Where this guide's picture is still open

A short closing list, each line sourced, not narrated: the registry-placement question (§11); the
async app-facing signing completion (§6); the publication-observation replacement interface, which
`publications.md:1392-1398` (`A21`) explicitly leaves "unapproved" after superseding the earlier
Events-source mechanism; and getter-location/input-batching, which the guide's governing brief
states remain unsettled and must be marked as unknown rather than given an invented shape. This
section exists so later guides inherit the same list instead of each re-discovering it.

---

Guides this outline hands off to, by name only (not covered in depth here): Offline-first; Event
lifecycle; Queries and subscriptions; Live state and notifications; Scopes and request context;
Routing; Accounts and signing; Publishing and delivery; Relay connections and shared requests; Relay
authentication; Local data and persistence; Startup and shutdown; Building features from the core.
