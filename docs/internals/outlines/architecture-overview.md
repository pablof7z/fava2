# Architecture overview — section outline (revision 2)

Scope: the finished cross-crate design — what each owner is responsible for, how a call moves
between owners, and the lifecycle (startup, offline, shutdown) at the depth an overview needs.
Store/transport internals (SQLite, JSON file layout, WebSocket framing) are out of scope; so is
anything one crate does alone with no cross-crate flow.

## Authority (how evidence is labeled, revised)

The user's own words — and the latest dated decision among them, where they changed — govern. A
spec's `## Design` heading is not by itself proof that the paragraph under it is current or
approved: several area specs carry later-dated `Assumptions` entries that explicitly supersede
earlier `Design`/`Assumptions` text without the heading structure changing to say so (events.md's
`A28` is the clearest case: it names exactly which earlier assumptions it replaces). Every evidence
line below is labeled by role:

- **[target]** — a settled finished-design fact: the user's own words (a spec's `Requested`
  section, or `Requested, not met by master`), or a dated decision later than any text it
  contradicts.
- **[current]** — describes an implementation slice that exists in source/spec today, offered as
  evidence of mechanism, not claimed as the final shape.
- **[open]** — the spec, or this guide's authors, mark the fact as explicitly unresolved; stated as
  open, not resolved here.
- **[pending]** — a specific point the parent session has a separate, narrower authority check
  running on right now. Left as a verification marker, not decided or reopened by this outline.

Nothing below proposes a type, method or field that no cited source already states.

## 1. The shape of an app on fava2

**Core idea.** An app builds one `Fava`, which owns no domain state itself. Every operation —
`sign`, `publish`, `query`, `count`, `watch`, `subscribe` — runs on a per-operation handle carrying
a resolved scope; `Fava` has no second, direct door to any of them.

**Evidence.** `fava.md:420-427` [current/target mix: no domain state and single entry point are
target; exact operation surface is explicitly still open] — `fava.md:462-467` names A8, which
states plainly: "Exact signatures beyond that direction, and later convenience methods, remain
open" [open]. `scope.md:870-878` gives the six operations and the one `scoped` door [target: this
matches the user's repeated "one way of doing a thing" rule, boundaries.md "One way to do a
thing"].

**Naming note.** `scope.md:397-398` records the user choosing the name `FavaHandle` for this
per-operation value [target, named]. `fava.md:398` and `:411` (A16, A17, dated 2026-10-14) instead
write `Scoped` (`the ordinary Scoped handle`, `Scoped::publication(id)`) for what reads as the same
role. The two specs have not been reconciled on the name; this guide calls it "the scoped handle"
and does not pick one spelling as final.

**Artifacts.** The `Fava::new` assembly sample at `fava.md:431-450` and the `scoped(...)` call
sample at `scope.md:880-887` illustrate the shape without inventing anything beyond them.

## 2. The owners: one fact, one owner

**Core idea.** Each fact in fava2 has exactly one owner: Accounts (signers, current account),
Events (useful-event selection — the one event-admission/matching authority), the event store
(physical persistence), Publications (durable publish intent), Subscriptions (read demand,
progress and lifetime over Events' level — not matching itself), Routing (destination choice),
Relay (one connection's wire/auth/document/progress facts), the relay-pool crate (registry,
creation and lifetime of those connections), Live values (the one change-signal primitive).
Authentication is **not** a tenth owner crate: it is a cross-cutting behavior — wire/AUTH handling
lives inside Relay, and the app supplies the policy through `Fava` — documented in its own spec for
clarity, not run by its own runtime owner.

**Evidence.** `boundaries.md:1-10` and `fava.md:1-7` list "Authentication" alongside the owner specs
as a documentation grouping; `authentication.md:649-652` (A19, [target]) is the actual ownership
fact: "AUTH lives inside each relay's connection in `fava-relay`; no other crate or owner handles
it," with `fava` supplying the signer/policy plumbing. Owner Design text, scoped to ranges this
revision confirmed are *not* superseded: `events.md:842-867` (combined-selection prose only — see §7
for why the subsections below it are excluded), `event-store.md:799-816` plus `A29-A33` at
`event-store.md:763-791`, `publications.md:1458-1481`, `accounts.md:578-605`,
`subscriptions.md:971-979` (reading the level — matching stays Events', per the correction above),
`routing.md:841-850`, `relays.md:890-902` (A1, A2: the pool "never connects or disconnects anything
and receives no demand"; each `Relay` does), `live-values.md:433-450`.

**Artifacts.** A table (owner → what it owns → what it never does), built only from the ranges
above.

## 3. Live values: the one way every owner reports change

Unchanged from the prior revision; not flagged by review.

**Core idea.** `fava-live`'s `Value<T>`/`Live<T>` is the single change-signal primitive; a wake
carries nothing, and every owner that exposes something changing reuses it rather than a bespoke
mechanism.

**Evidence.** `live-values.md:433-461` [target], `live-values.md:488-498` (the reuse list).

**Artifacts.** The reuse list itself; no new example needed.

## 4. Scope: the one context every operation carries

**Core idea.** `Scope` is the single way an operation says which account acts, whether and which
relays it touches, and whether it reads the cache. There is no second way to express any of these.

**Evidence.** `scope.md:836-868` (the `Scope`/`Sources` shape), `scope.md:870-878` (one handle, one
`scoped` door), `scope.md:889-913` (reads/publishes each consuming the resolved scope) — all
[target].

**Pending, not resolved here.** `scope.md:901-904`: "A scope covers only the operation its handle
performs... so a scoped subscription does not pass its scope to them [helper-opened live inputs
like `fava_follows::follows(&fava, …)`]." The parent session has a bounded authority check running
on whether this isolation is still the latest requirement, given a more recent nested
account/cache-propagation request that this Design text may predate. **[pending]** — stated here as
the spec's current text, explicitly flagged as awaiting that check, not re-litigated as a fresh
product question.

**Artifacts.** The `Scope`/`Sources` struct and Bob-on-relay1 sample at `scope.md:840-887`; the
simple-groups helper sample at `scope.md:920-924`.

## 5. Publishing: from an app's intent to a durable record

**Core idea.** `Publications::publish` returns a retained record at once, with nothing on the
network required. The record is admitted — and becomes visible to a *qualifying* read — before it
is signed or sent; "qualifying" is load-bearing (see §13): visibility is gated by the same relay
admission every read already applies, not a free pass for retained-but-undelivered intent.

**Evidence.** `publications.md:1460-1467` (publish returns at once; works offline) [target],
`publications.md:1499-1506` (visible from the moment `publish` returns) [target], qualified by
`subscriptions.md`'s admission rule in §13/§9 and `scope.md:857-858` (`exclusive_relays`: "Read
admission also includes `on_relays` attribution and retained intent") [target] — bare local
provenance is insufficient on its own.

**Artifacts.** The publish/poll sample at `publications.md:1469-1479`.

## 6. Signing: how a publication gets its signature

**Core idea.** Signing goes through Accounts alone. A signer returns only a signature string;
Accounts attaches it to the already-fixed payload, and nothing downstream re-verifies it — this is
a repeated, explicit rule, not a single implementation note.

**Evidence [target].** `boundaries.md:38-40` ("sig verification MUST ONLY HAPPEN ONCE! ONLY AT
EVENT INGEST"), `boundaries.md:50-52` (one-owner-per-fact, signature checking "once, at ingest; a
second check in another layer is a second owner"), `accounts.md:491-498` (2026-10-14, the user's
own verbatim choice: "keep account", "return the signature string, exclusively... that's it", and
"it doesn't need to compare anything!... simply get the fucking signature and put it in the fucking
event"), `accounts.md:530-536` (A8, how this lands: Accounts fixes the id once, the signer returns
only a string, nothing downstream compares/verifies), `publications.md:1274-1278` (A7: Publications
"does not compare returned payload fields or verify the signature again").

**Signature representation.** The ordinary `Event`/`EventRecord`'s `sig` is `Option<Signature>`,
`None` meaning unsigned — this is the authoritative target representation this guide works from.
`publications.md:1261-1264` (A4) and `accounts.md:570-576` (A20) instead describe an all-zero
Schnorr-signature placeholder, and both mark that placeholder explicitly **[open]**: "the user has
not ruled on the zero form." This guide does not carry the all-zero placeholder forward as the
target shape; it is evidence of one implementation attempt, not a decided representation.

**Async app-facing signing.** `accounts.md:618-638` describes `sign`/`wait_and_sign` as existing
calls, and `accounts.md:515-527` (A6) marks their relationship **[open]**: the user asked for "one
way of signing... through one door" and never ruled on whether two calls satisfy that. This guide
states the settled mechanism (one signature string, fixed once, through Accounts) without canonizing
`sign`/`wait_and_sign` as the two final public doors; the app-facing async shape remains an open,
required-but-unfinished outcome, not a decided API.

**Artifacts.** None invented; `accounts.md:618-638` read alongside `publications.md` §"Signing and
acceptance" shows the same one-signature-string fact from both sides of the call.

## 7. The event level: what Events currently, actually decides

**Core idea.** `fava-events` is the one owner of which events are "useful" (selection, replacement,
deletion, expiry, counts) and makes no trust or validation judgment — that happens at whichever
edge admits an event. This section is scoped tightly because events.md's own `Assumptions` mark
most of its per-kind "Accepting events"/"Watches" text as superseded.

**What's actually current, and why.** `events.md:674-679` (A28, "begin authorizes the first
event-core implementation slice... It supersedes A1 and A4-A27, which describe the removed one-store
`accept` and `Watch` design") is explicit: nearly all of the `Events::new/accept/watch/Watch/drain`
API described later in the same file's `### Accepting events` and `### Watches` subsections
(`events.md:889-933`) is **superseded**, even though it sits under sibling `###` headings rather
than inside the `### Superseded one-store implementation` block — the heading structure does not
mark it, the dated `Assumptions` entry does. This guide does not cite `events.md:889-933` as
current authority.

**Evidence [target/current].** The surviving current-slice authority is `events.md:842-867` (the
top `## Design` prose: direct retained records plus read-only Sources, one combined selection for
`query`/`count`/`observe`, automatic async persistence after Events' own selection) plus the
2026-10-13/14 `Assumptions` `A29`-`A35` at `events.md:681-732`: newer-coordinate exclusion and
limit-after-combination (A29), one expiry worker (A30), optional-cache wiring where a physical
failure never gates delivery (A31), per-read cache-admission flags (A32-A33), ephemeral-occurrence
composition (A34), expired-causal-input handling (A35).

**Open, sourced [open].** `events.md:735-737` (A2): "The batch shape and non-validation errors are
interface choices still to be reconciled without adding an admission type" — this, not the brief
alone, is the real evidence that input/batch shape is unsettled.

**Shutdown.** Do not cite `events.md:933` ("`Events::shutdown()` closes the owner") as current: it
sits in the superseded `### Watches` subsection. The actual current-authority shutdown-ordering fact
is `fava.md:481-482`: "`Fava::shutdown()` starts whole-Fava closure and resolves after every owner
has stopped; Events closes synchronously last." The current event-core slice (A28-A35) does not
yet restate Events' own shutdown mechanics post-refactor; that is a real, narrow gap, not papered
over with the superseded API.

**Artifacts.** None invented. A short "what Events currently decides" list drawn only from A29-A35.

## 8. The physical cache: what persists, what doesn't, who decides

**Core idea.** The event store is optional and asynchronous: Events decides what's useful and
queues it for background persistence after its own selection; a physical read/write failure is
reflected only in the cache's own status, never propagated to a query or observer. Cache-off
affects only reads.

**Evidence [target/current].** `fava.md:393-400` (A16: `Option<Arc<dyn EventCache>>`; `None` means
no physical cache; a scope with cache off "excludes only cache reads; it does not suppress the
cache's automatic writes"), `events.md:861-867` (same facts from the Events side: "a physical read
or write failure is reflected only in `EventStoreStatus`... cache reads contribute an empty
snapshot and direct selection/observations continue"), `event-store.md:799-816` plus `A29`-`A33` at
`event-store.md:763-791` (the backend-agnostic `StoreBackend` slice: ordinary errors, no visibility/
replacement/trust decision of its own, a failed write "skips that command's retirements").

**Correction from the prior revision.** `event-store.md:864-866` ("The store is a cache. Durability
is each store's choice, and losing recent saves is acceptable") sits inside `### The contract`,
under the file's own `## Superseded cache-store design (historical)` heading (`event-store.md:823`)
— it is not current authority and is removed from this guide's evidence. Do not conflate two
different claims: (a) the current, backend-agnostic fact that the write *queue* is ordered and
lossless while the process runs (a failed write only skips that one command's retirements, per
A30) with (b) any promise about *crash/disk* durability, which the current-slice text does not make
and this guide does not assert either way. No backend internals (SQLite's WAL/`synchronous`
settings) belong in this guide regardless.

**Artifacts.** None invented; a short "what crosses this boundary" list from `event-store.md:799-816`.

## 9. Reading: query/count/watch/subscribe over one level

**Core idea.** Four operations read the same level through one path; Events owns matching,
replacement, deletion, expiry and ordering, and Subscriptions owns the demand, progress and
lifetime wrapped around that read — not the matching itself (correcting `subscriptions.md`'s own
looser "owns reading" phrasing in its Design heading, per §2).

**Evidence [target].** `subscriptions.md:981-998` (the four-operation table and the shared path),
`subscriptions.md:1016-1021` (`LiveFilter` with live sets; a read on the current account follows
account switches).

**Naming note.** As in §1, the handle these operations are called on is named `FavaHandle` in one
spec and `Scoped` in another, dated later; this guide does not resolve the discrepancy, and treats
neither name as frozen.

**Artifacts.** The operation table at `subscriptions.md:983-988`; the live-follow-list sample at
`subscriptions.md:1007-1013`.

## 10. Routing: choosing destinations without the reader or publisher knowing how

**Core idea.** Routing picks relays for a read or a publish without either side knowing which
routers exist. Protocol and router crates are ordinary consumers of the same public surface an app
uses — the dependency points from them to `fava`, never the reverse, and `fava` itself knows no
protocol.

**Evidence [target].** `fava.md:424-427` ("It depends on no router crate and no protocol crate;
`fava-router-outbox`, `fava-follows` and `fava-simple-groups` depend on `fava` and use it as an app
does"), `fava.md:458-460` (a reading router "receives `&Fava` and uses the same scoped
subscriptions as an app... there is no assembly wrapper around that consumer path"),
`routing.md:865-869` (a router "uses existing public owners, with no router-only lookup interface";
`fava` and `fava-routing` depend on no router crate outside their tests), `boundaries.md:244-264`
("The entry point and the core know no protocol": the core does not learn a protocol crate's
vocabulary, and does not depend on every crate that could supply some domain functionality).

**Mechanism evidence [target].** `routing.md:843-849` (routed only when relay work is enabled and
no exclusive set is supplied), `routing.md:883-911` (the one-pass-per-change engine; an unfinished
update is usable), `routing.md:919-926` (the built-in router table).

**Artifacts.** The router-install sample at `routing.md:856-863`; the built-in router table at
`routing.md:921-926`; the Alice-replies-to-Bob worked example at `routing.md:947-957`.

## 11. Relay connections: identity, the pool boundary, and REQ sharing

**Core idea.** `fava-relay` owns one connection's wire, auth, document and progress facts, keyed by
`(URL, required account)`. Registry, creation and lifetime of that pool of connections belong to the
separate relay-pool crate; each `Relay` itself holds its own connection demand. REQs on one relay
are meant to be deduplicated and shared, with a sent REQ never replaced — this is the settled
target behavior; the current implementation slice has temporarily simplified it away.

**Pool placement is settled [target] — correcting the prior revision's "open" framing.**
`relays.md:792-795` (2026-09-15 11:27: the user agreed "the each relay (`fava-relay`) is in charge
of managing its demands"), `relays.md:810-815` (2026-09-15 13:23: "relay pool should be a separate
concern... `fava-relay::RelayPool` shouldn't exist" — answered by deleting a delivery wrapper and
keeping `fava-relay-pools` as its own crate), `relays.md:817-819` (NIP-11 is the individual relay's,
not the pool's), `relays.md:826` (2026-09-18: separate connections per `(relay URL, required
account)`, confirmed). Read together: registry/creation/lifetime is the pool crate's job, connection
demand is each `Relay`'s. The prior revision's §11 treated this as unresolved; it was already
decided. `relays.md:1052-1056` (A35)'s own hedge language ("the 2026-09-15 11:27 agreement... says
nothing of the registry") is the spec's own caution, not new evidence against the settlement above.

**What is still genuinely open [open].** Only the app-facing *getter* — which call surface an app
uses to obtain a `Relay` — is undecided. The actual brief governing this guide states, verbatim:
"Getter location and input batching remain unsettled. Mark unknowns rather than proposing APIs."
(The prior revision misquoted a different, earlier document's phrase as if it were this line; that
quote is removed.)

**REQ sharing: target behavior vs. current slice [target, then current gap].** The target — debounce
before sending, coverage/sharing after sending, a sent subscription never replaced — is the user's
own repeated, explicit rule (see `relays.md`'s `Requested` section throughout, e.g. the
never-replaced rule and the debounce/coverage mechanics). The *current* implementation is a newer,
simpler slice: `relays.md:883-888` (A37, "Thin restored REQ decision (2026-10-14)"): a retained
`Relay::request(filters)` exposing one live `ReqProgress` (`Pending`/`Active`/`Closed` plus `eose`),
which explicitly states "sharing, covering and batching are deliberately not restored here." This
guide does not present the older `relay.req`/`Req`/`ReqState` sample as current (it predates A37),
and does not invent a merged sharing algorithm either; it states the target rule and marks today's
slice as not yet implementing it.

**Artifacts.** None invented for the REQ-sharing mechanism (semantic description only, no API
spelling, per the open point above). `relays.md:890-902` (A1, A2) for the pool/demand split.

## 12. Authentication: the policy, the challenge, and the target chain

**Core idea.** AUTH handling lives inside the relay connection that receives the challenge; the app
supplies the decision policy through `Fava`. The *target* design is an ordered chain of async
policies, each returning an `Option`-shaped decision: the first policy that decides wins, and an
explicit fallback can end the chain. What exists today is a single policy slot that defaults to
declining everything — an implementation gap against that target, not the finished shape.

**Evidence, current slice [current].** `authentication.md:660-668` (one `AuthenticationPolicy` for
the whole `Fava`, `Fava::builder` declines by default), `authentication.md:670-687` (challenge
handling: asked at once, `OK` true/false settles it), `authentication.md:703-709` (what waits knows
nothing about auth, only that it's waiting, no deadline).

**Evidence, target not yet met [target]**. `authentication.md:744-747` ("Requested, not met by
master"): "Policies fava ships, such as authenticating to the user's own relays... and never to
relays their follows blocked, and a chain of policies asked one by one, the first decision winning,
with an explicit fallback (2026-09-03 10:08, 2026-09-07 08:34 and 08:58)." This is the ordered,
`Option`-decision, "None falls through" chain referenced by this guide's governing brief; it is
requested and explicitly unmet, not speculative.

**Artifacts.** None invented; the Design subsections already state the full current-slice sequence
one-to-one. No new public auth-status API or state machine is proposed here.

## 13. Startup, offline-first, and shutdown

**Core idea.** Three lifecycle facts recur across owners: (a) `Fava::new` assembles its owners and
one shared, asynchronous sender ("drain") that Publications uses to hand full records to Events
without a direct call or a `Source` implementation; (b) a publish is visible, queued and resumable
offline, but visibility is always gated by the same relay-admission rule every read applies — an
accepted local intent is not the same fact as a network confirmation; (c) restart restores
publication progress, and `Fava::shutdown()` stops admission at once and resolves only after every
owner has stopped, with Events closing last.

**Evidence — the drain [target].** `fava.md:393-410` (A16: "`Fava` explicitly starts Accounts,
Events, Routing, Publications and the internal full-record drain. It gives Publications the
existing Accounts, Routing, relay constructor and that drain's ordinary `EventRecord` sender"),
`fava.md:373-376` (A10: "`fava` assembles the ordinary full-record drain into Events without domain
interpretation"), `publications.md:1279-1286` (A8, A8a: Publications emits its full `EventRecord` to
that assembly-provided sender on admission and each change — and again when reopening retained
publications — "Publications neither calls Events nor becomes an Events source in that assembly").
Relay-sourced input reaches Events through its own admission call instead
(`events.md:804-806`, A18; `relays.md:953-956`, A12: `Events::accept(events, Source::Relay(url))`)
— this guide treats both as ordinary ingestion edges Events treats alike, without asserting they
share one literal channel object absent a citation that says so.

**Evidence — offline visibility, with its real limit [target].** `product.md` 2026-09-03/2026-08-18
entries (offline publishing must work; the event is visible, unsigned if needed, and resumes once
online; "faulty disk protection" is explicitly a different, unneeded requirement). The limit, not
present in the prior revision: `subscriptions.md`'s admission rule and `scope.md:857-858` — an
exclusive read admits a record only with matching retained destination intent or actual relay
provenance; bare local provenance is not, by itself, permission. Delivery *success* is a per-relay
factual answer (`publications.md:1287-1300`, A9, A11), never inferred from an id, an intention
record, or a relay's EOSE.

**Evidence — startup/restoration [target].** `publications.md:1550-1559` ("Storage and restart":
"Restart restores the event and progress needed to resume signing, acceptance, routing and
unsettled sends... rather than reconstructing intent from a status label").

**Evidence — shutdown [target].** `fava.md:479-482` and `fava.md:411-418` (A18: shutdown starts each
owner's own stop, waits, then closes Events; does not translate owner results or flush caches),
`relays.md:1018-1020` (A24: whole-Fava shutdown stops admission at once; each managed relay closes
its REQ state and open sends resolve with `None`, never a synthetic refusal).

**Artifacts.** No new diagram beyond tracing these citations into one sequence: assemble → restore
retained publications through the drain → resume signing/routing/sends → (offline) accept and
expose local intent under the same admission rule as any other read → (shutdown) stop admission,
wait for owners, close Events last.

## 14. Where this guide's picture is still open

Sourced, short, and separated by kind — not a product-question list:

- **Relay-getter app surface [open].** Which call an app uses to obtain a `Relay` — not the pool/
  registry/demand split, which §11 shows settled. Sourced to this guide's governing brief, quoted
  exactly in §11.
- **Async app-facing signing's finished shape [open].** §6: the mechanism (one signature string,
  through Accounts) is settled; whether `sign`/`wait_and_sign` are the final public shape is not,
  per `accounts.md:515-527` (A6).
- **Publication-observation interface [pending, not a fresh question].** `publications.md:1392-1398`
  (A21) describes a *superseded* mechanism (Publications as an Events `Source` for admission-proof/
  restoration) being replaced by the full-record drain in §13 — that supersession is settled. What
  remains genuinely unresolved is a *different* question: the shape of observable per-intent facts
  (actual signing failure distinct from waiting/cancellation) going forward. The parent session has
  a separate, bounded authority check running on exactly this. This guide states no speculative
  replacement API for it.
- **Input/batch shape [open].** `events.md:735-737` (A2) and `events.md:674-679` (A28): the batch
  shape and non-validation error interface are explicitly "still to be reconciled."
- **Scope/helper-live-input isolation [pending].** §4: `scope.md:901-904`'s current text is accurate
  to what's written, but the parent session's bounded check on nested account/cache propagation may
  supersede it; marked pending, not decided here.
- **REQ sharing/debounce [open as a current-implementation gap, not as target].** §11: the target
  behavior is settled by the user's own repeated words; today's `A37` slice explicitly does not
  implement it yet.

---

Guides this outline hands off to, by name only (not covered in depth here): Offline-first; Event
lifecycle; Queries and subscriptions; Live state and notifications; Scopes and request context;
Routing; Accounts and signing; Publishing and delivery; Relay connections and shared requests; Relay
authentication; Local data and persistence; Startup and shutdown; Building features from the core.
