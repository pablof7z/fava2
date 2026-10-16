# Architecture overview — section outline (revision 3)

Scope: the finished cross-crate design — what each owner is responsible for, how a call moves
between owners, and the lifecycle (startup, offline, shutdown) at the depth an overview needs.
Store/transport internals (SQLite, JSON file layout, WebSocket framing) are out of scope; so is
anything one crate does alone with no cross-crate flow.

Structure: eight sections following the actual flow of building and using fava2, not one section
per spec file. Each section keeps three required fields — **core idea**, **evidence**,
**artifacts** — because the user explicitly asked for them when requesting this outline; that
scaffold is planning material for the reviewed outline, not the published guide's headings, and
stays regardless of how the sections are grouped.

## Authority (how evidence is labeled)

The user's own words — and the latest dated decision among them, where they changed — govern. A
spec's `## Design` heading is not by itself proof the paragraph under it is current or approved:
several areas carry later-dated `Assumptions` that explicitly supersede earlier text without the
heading structure changing to say so (events.md's `A28` names exactly which assumptions it
replaces). Every evidence line is labeled:

- **[target]** — a settled finished-design fact: the user's own words, or a dated decision later
  than any text it contradicts.
- **[current]** — an implementation slice that exists in source/spec today, offered as evidence of
  mechanism, not claimed as the final shape.
- **[gap]** — the behavior is settled target, and the current slice does not yet do it. Not a
  product decision waiting on anyone; a known, sourced implementation gap.
- **[open]** — a decision, not a behavior, that the user has not ruled on.

**Naming.** The per-operation value carrying a resolved scope is called the *scoped handle*
throughout. The user chose the name `FavaHandle` (`scope.md:394-398`, 2026-09-14); a later-dated
note in `fava.md` (A16-A17, 2026-10-14) instead writes `Scoped` for what reads as the same role.
This is not a decision pending on this guide — neither spelling is treated as settling a target
API, and no new name is invented to paper over the gap.

## 1. App assembly and the dependency map

**Core idea.** An app builds one `Fava`, which owns no domain state itself and assembles the other
owners once. Protocol and router crates are consumers of that same public surface, never
dependencies of it: the direction only ever points from them to `fava`.

**Evidence.** `fava.md:420-427` ("It depends on no router crate and no protocol crate;
`fava-router-outbox`, `fava-follows` and `fava-simple-groups` depend on `fava` and use it as an app
does") [target]; `fava.md:458-460` (a reading router "receives `&Fava` and uses the same scoped
subscriptions as an app... there is no assembly wrapper around that consumer path") [target];
`routing.md:865-869` (a router "uses existing public owners, with no router-only lookup interface")
[target]; `boundaries.md:244-264` ("The entry point and the core know no protocol") [target].
`fava.md:462-467` (A8: "Exact signatures beyond that direction, and later convenience methods,
remain open") [open] — the entry point's shape is settled, its exact method list is not.

**Artifacts.** The `Fava::new` assembly sample at `fava.md:431-450`. A concrete ownership/dependency
map (owner → what it owns → who depends on it) assembled only from the citations above and §2's
owner evidence — not a generic diagram, an actual table naming Accounts, Events, the event store,
Publications, Subscriptions, Routing, Relay, the relay-pool crate, Live values, and where
protocol/router crates attach.

## 2. Per-operation context: scope and the one event/read owner

**Core idea.** Every operation carries a resolved scope — which account acts, which relays, whether
the cache is read — through the scoped handle; there is no second way to express any of it. Within
the read side, Events owns matching/replacement/deletion/expiry (the one admission authority);
Subscriptions owns the demand, progress and lifetime wrapped around a read, not the matching
itself.

**Evidence — scope [target].** `scope.md:836-868` (the `Scope`/`Sources` shape), `scope.md:870-878`
(one handle, one `scoped` door), `product.md:956` ("there is no special path for
watch/query/count.... everything is the same!", 2026-09-19) — the four read operations are one
path, not four.

**Evidence — scope reaches nested/helper calls [target], current slice does not [gap].**
`scope.md:725-731` ("Requested, not met by master"): "A scope applies to the queries nested inside
the operation it scopes... This changes the user's 2026-09-07 agreement that nested queries keep
their own scopes, and no later words change it. Firm." Master instead runs protocol helpers
(`fava_follows::follows`, `fava-simple-groups` reads) under the shared defaults, not the calling
operation's scope (`scope.md:807-809`, A13). This reverses the prior outline revision's framing: the
isolation text at `scope.md:901-904` describes *current master*, not the target. The target is that
an operation's scope reaches helper calls it makes as part of fulfilling that one operation — not
that an independently created, already-live input (one built earlier and simply handed in as a
filter value) gets retroactively rebound. `scope.md:807-809` (A13) leaves *how* a scope reaches
those inner calls as an open API shape [open]; this guide states the firm requirement without
inventing that mechanism.

**Evidence — Events vs. Subscriptions [target].** `events.md:842-867` (the current combined-
selection slice: direct records plus read-only Sources, one combined selection for
`query`/`count`/`observe`) plus `events.md:681-732` (`A29`-`A35`, 2026-10-13/14: newer-coordinate
exclusion, one expiry worker, optional-cache wiring where a physical failure never gates delivery,
per-read cache-admission flags, ephemeral-occurrence composition). `subscriptions.md:971-979` and
`:981-998` (the four-operation table over "the accepted `Events` owner"). Do not cite
`events.md:889-933` (the per-kind "Accepting events"/"Watches" subsections) as current: `A28` at
`events.md:674-679` names exactly what it supersedes ("the removed one-store `accept` and `Watch`
design"), even though the heading structure does not mark those subsections as superseded.

**Reactive filters, named loosely [target behavior, open name].** `subscriptions.md:1016-1021`
shows a subscription's filters taking live inputs (a follow list, the current account), so a read
built on the current account follows account switches. The *capability* is firm and repeated
throughout the ledger; the specific type name `LiveFilter` is implementation evidence, not a proven
final spelling.

**Artifacts.** The `Scope`/`Sources` struct and Bob-on-relay1 sample at `scope.md:840-887`; the
operation table at `subscriptions.md:983-988`; the live-follow-list sample at
`subscriptions.md:1007-1013`, read with the name-hedge above. `scope.md:400-410` (2026-09-15: "fava
.watch() ... should literally just be syntactic sugar that just sets the scope to not demand
anything from relays") — `watch` is sugar over the same path, not a parallel one, matching the
Events/Subscriptions split above.

## 3. Publishing and signing: from an accepted intent to a delivered event

**Core idea.** Publishing turns an event input into an *accepted* retained record — admission
itself can be refused (no signer, no current account, no delivery path, or a durable-store write
failure) — and from there the record is visible to any read whose relay admission it actually
satisfies. Signing goes through Accounts alone: a signer returns only a signature string, attached
once to an already-fixed payload, never re-verified downstream.

**Evidence — accepted intent, not unconditional admission [target].** `publications.md:1349`
(A16: "The event input (`EventInput`) carries only the event; relays and account come from the
scope"), `publications.md:~1351-1360` (A17: a publish needs a delivery path or is refused before
anything is retained; "if the store fails that write, `publish` returns
`PublishError::Store(StoreFailure)` and retains nothing — that is the only place a store failure
reaches a caller"). This is the durable publication *store*; it is a different owner with different
failure semantics from the optional event *cache* in §6 below — one conflates the other at its own
risk.

**Evidence — signing, one signature string [target].** `boundaries.md:38-40` ("sig verification
MUST ONLY HAPPEN ONCE! ONLY AT EVENT INGEST"), `boundaries.md:50-52` (one-owner-per-fact: signature
checking "once, at ingest; a second check in another layer is a second owner"),
`accounts.md:491-498` (2026-10-14, the user's own choice: "return the signature string,
exclusively... that's it"; "it doesn't need to compare anything!... simply get the fucking signature
and put it in the fucking event"), `accounts.md:530-536` (A8), `publications.md:1274-1278` (A7:
Publications "does not compare returned payload fields or verify the signature again").

**Evidence — the unsigned value is an ordinary Event, not a new type [target].**
`publications.md:921-931` (2026-09-15: "the pre-signature value MUST be called Event -- it's
fucking literally a fucking event, it just has an empty sig field... stop inventing bullshit that's
not needed"). The ordinary `Event`/`EventRecord`'s `sig` is the representation this guide works
from (`Option`-shaped, unsigned meaning absent); it does not carry forward the all-zero-signature
placeholder some Assumptions text describes, since that placeholder is itself marked open in its
own spec (`accounts.md:570-576`, A20: "the user has not ruled on the zero form").

**Publication observation — the resolved, safe claim [target, conceptual].** Publication facts use
the same live-observation mechanism as everything else in §2's reactive-filter evidence (one
`Live<T>`-shaped view per changing value, per §... the common change-signal primitive). Durable
intent and per-destination answers are one kind of fact; an actual runtime *signing failure* is a
different, narrower fact — waiting for an unavailable signer, a stop, or a relay's refusal are not
themselves signing failures. This guide does not name a specific DTO or method set for this (a
reviewed, unmerged candidate direction exists but is not cited as settled API); implementation
landing is a separate, later status, not a product question this outline leaves open.

**Artifacts.** The publish/poll sample at `publications.md:1469-1479`, read as illustrating the
shape, not a frozen signature. A short sequence trace: accept (or refuse) → fix payload → sign via
Accounts → commit destinations → send per relay → record each relay's factual answer.

## 4. Routing, relay connections, and authentication

**Core idea.** Routing picks destinations without the reader or publisher knowing which routers
exist; relay identity and REQ facts belong to one `Relay` per `(URL, required account)`, with the
pool crate owning registry/creation/lifetime of that set; AUTH is handled inside the relay
connection that receives the challenge, decided by one app-supplied policy. Two of these pieces have
a settled target behavior the current slice has not yet built.

**Evidence — routing [target].** `routing.md:843-849` (routed only when relay work is enabled and
no exclusive set is supplied), `routing.md:883-911` (one pass per change; "an unfinished update is
usable"), `routing.md:919-926` (the built-in router table).

**Evidence — relay identity and the pool split, settled [target].** `relays.md:792-795` (2026-09-15
11:27: "the each relay (`fava-relay`) is in charge of managing its demands"), `relays.md:810-815`
(2026-09-15 13:23: "relay pool should be a separate concern... `fava-relay::RelayPool` shouldn't
exist" — answered by keeping `fava-relay-pools` as its own crate), `relays.md:817-819` (NIP-11 is
the individual relay's, not the pool's), `relays.md:826` (2026-09-18: separate connections per
`(relay URL, required account)`, confirmed), `relays.md:890-902` (A1, A2: the registry "never
connects or disconnects anything and receives no demand"; each `Relay` does). Registry/creation/
lifetime is the pool crate's job, connection demand is each `Relay`'s; only the app-facing *getter*
— which call an app uses to obtain a `Relay` — is undecided [open], per this guide's own brief,
quoted exactly: "Getter location and input batching remain unsettled. Mark unknowns rather than
proposing APIs."

**Evidence — REQ sharing, target vs. current [gap].** The target — debounce before sending,
coverage/sharing after sending, a sent subscription never replaced — is the user's own repeated,
explicit rule throughout `relays.md`'s `Requested` section. The current slice is
`relays.md:883-888` (A37, "Thin restored REQ decision", 2026-10-14): a retained
`Relay::request(filters)` exposing one live `ReqProgress` (`Pending`/`Active`/`Closed` plus `eose`),
which states plainly "sharing, covering and batching are deliberately not restored here." `eose` is
per-REQ progress, never global read completion or publication proof. No merged sharing algorithm is
proposed here; this is a sourced, named gap, not an open question.

**Evidence — AUTH, target vs. current [gap].** The target is an ordered chain of app-supplied async
policies with an `Option`-shaped decision: the first policy that decides wins, an explicit fallback
can end the chain, `None` falls through to the next. `authentication.md:744-747` ("Requested, not
met by master"): "Policies fava ships... and a chain of policies asked one by one, the first
decision winning, with an explicit fallback (2026-09-03, 2026-09-07)." The current slice is one
policy slot that declines by default (`authentication.md:660-668`); the connection itself keeps
reading and writing while a decision is pending, and shutdown proceeds regardless
(`authentication.md:670-687`, `:703-709`). No new public auth-status API or state machine is
proposed here.

**Boundary note.** Authentication is not a tenth owner crate: wire/AUTH mechanics live inside
`fava-relay` (`authentication.md:649-652`, A19), and the app supplies the policy through `Fava`.
It has its own spec for clarity, not its own runtime.

**Artifacts.** The router-install sample at `routing.md:856-863`; the Alice-replies-to-Bob worked
example at `routing.md:947-957`; the built-in router table at `routing.md:921-926`. No API-spelling
sample for REQ sharing (deliberately: the current `relay.req`/`Req`/`ReqState` shape predates A37
and is not current); a semantic sequence instead — debounce → send → cover later REQs → never
replace a sent one — stated as target behavior only.

## 5. Offline-first: consequences and real limits

**Core idea.** A publish is accepted, queued and resumable whether or not a signer or network is
reachable at the moment it's made — but acceptance is not the same fact as delivery, and
*visibility* to a read is always gated by the same relay-admission rule every other read obeys.
Accepted-but-undelivered intent is not a confirmed publication.

**Evidence [target].** `product.md` (2026-09-03/2026-08-18: offline publishing must work; the event
is visible, unsigned if needed, and resumes once online; "faulty disk protection" is explicitly a
different, unneeded requirement). The limit: `scope.md:757-762` (A6, with its 2026-09-30/2026-10-07
corrections) — an exclusive read admits a record only with matching retained destination intent or
actual relay provenance; "`Source::Local` alone does not qualify: bare local acceptance... has no
matching intent." Delivery *success* is a per-relay factual answer (`publications.md:1287-1300`,
A9, A11), never inferred from an id, an intention record, or a relay's `EOSE`.

**Evidence — two different failure stories, not one [target].** The optional event *cache*'s
physical failures are invisible to reads: `fava.md:393-400` (A16, cache optional), `events.md:861-
867` (a physical read/write failure "is reflected only in `EventStoreStatus`"). This is about the
*cache*, and about *runtime* queue ordering (a failed write only skips that one command's
retirements) — it is not a claim about crash/disk durability, which this guide does not assert
either way, and it is not the same owner as the durable publication *store* in §3, which can fail
and surface `PublishError::Store(StoreFailure)` to the caller at admission time.

**Artifacts.** None invented; this section is a cross-reference of §2's admission rule, §3's
accepted-intent distinction, and §6's restoration flow into one coherent limit statement.

## 6. Startup, recovery, and shutdown

**Core idea.** `Fava::new` assembles its owners and one shared, asynchronous sender ("drain")
Publications uses to hand full records to Events without a direct call or a `Source`
implementation. Restoring state means the app re-supplies its own accounts, Publications reloads
and re-emits its retained intents, and in-flight work (signing, routing, sends) resumes by asking
again — not by replaying or fabricating a prior result. `Fava::shutdown()` stops admission at once
and resolves only after every owner has stopped, with Events closing last.

**Evidence — accounts restore from the app, not from fava2 [target].** `accounts.md:506-509` (A3:
"Accounts keeps nothing across restarts. The app stores what it wants... and on start adds each
key, selects the current one, and attaches the signers again"). No new account persistence
mechanism is implied by anything in this guide.

**Evidence — the drain [target].** `fava.md:393-410` (A16: "`Fava` explicitly starts Accounts,
Events, Routing, Publications and the internal full-record drain. It gives Publications... that
drain's ordinary `EventRecord` sender"), `fava.md:373-376` (A10), `publications.md:1279-1286` (A8,
A8a: Publications emits its full record to that sender on admission and each change — and again
when reopening retained publications — "neither calls Events nor becomes an Events source").
Relay-sourced input reaches Events through its own admission call instead (`events.md:804-806`,
A18; `relays.md:953-956`, A12): this guide treats both as ordinary ingestion edges Events treats
alike, without asserting they share one literal channel object beyond what's cited. No synchronous
publish-return-implies-observer-has-seen-it promise is made anywhere in this guide: the drain is
asynchronous.

**Evidence — restoration resumes rather than replays [target].** `publications.md:1550-1559`
("Storage and restart": "Restart restores the event and progress needed to resume signing,
acceptance, routing and unsettled sends... rather than reconstructing intent from a status label").
Resuming "requests missing work" (a signature still needed, a route still open, a send still
unanswered) again; it does not fabricate a prior network result that never actually arrived.

**Evidence — shutdown [target].** `fava.md:479-482` and `fava.md:411-418` (A18: shutdown starts
each owner's own stop, waits, then closes Events; does not translate owner results or flush caches),
`relays.md:1018-1020` (A24: whole-Fava shutdown stops admission at once; each managed relay closes
its REQ state and open sends resolve with `None`, never a synthetic refusal).

**Artifacts.** No new diagram beyond one sequence trace built only from the citations above: app
supplies accounts → `Fava::new` assembles owners + drain → Publications reloads retained intents
and re-emits them through the drain → signing/routing/sends resume by asking again → (shutdown)
stop admission, wait for every owner, close Events last.

## 7. What's required but not yet built, versus what's genuinely undecided

Two buckets, kept separate on purpose — conflating them was the prior revision's main defect.

**Required, settled target, current slice doesn't do it yet [gap] (not a decision to make):**

- The ordered, `Option`-decision, fallback-ending AUTH policy chain (§4): requested, explicitly
  unmet by master.
- REQ debounce/coverage/sharing, never-replaced-once-sent (§4): requested, repeated, and explicitly
  not restored by the current `A37` slice.
- Scope reaching an operation's own nested/helper calls (§2): firm, unchanged by any later message,
  and master still runs helpers under shared defaults instead.

**Genuinely open — the user has not ruled [open] (a real decision, not a behavior gap):**

- The relay-getter app surface (§4): which call an app uses to obtain a `Relay`; the registry/
  demand split itself is settled, this is narrower.
- Input/batch shape at Events' admission boundary (§2): `events.md:735-737` (A2) and
  `events.md:674-679` (A28) — "the batch shape and non-validation errors are interface choices
  still to be reconciled."
- One signing door or two (§3): `accounts.md:515-527` (A6) — whether `sign` and `wait_and_sign`
  together satisfy "one way of signing" is explicitly open; the *behavior* (waiting for a signer is
  normal, not a failure) is not in question, only the call-shape name/count.
- How an operation's scope technically reaches its nested helper calls (§2, A13): *that* it must is
  settled (bucket above); *how* — the API shape — is not.

Nothing in either bucket is treated as an invitation to invent a replacement API in this outline.

---

Guides this outline hands off to, by name only (not covered in depth here): Offline-first; Event
lifecycle; Queries and subscriptions; Live state and notifications; Scopes and request context;
Routing; Accounts and signing; Publishing and delivery; Relay connections and shared requests; Relay
authentication; Local data and persistence; Startup and shutdown; Building features from the core.
