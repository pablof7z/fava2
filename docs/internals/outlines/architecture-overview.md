# Architecture overview — section outline (revision 4)

## What this outline is for

The guide it plans, `docs/internals/architecture-overview.md`, is the first internals guide. It
answers one question for someone who has to work across fava2's crates: *which owner is
responsible for what, and how does one app operation move between them?* It describes the
**finished design** — what fava2 will be — at overview depth: responsibilities, cross-crate
dependencies, the flows an app actually causes, offline behavior, and lifecycle. Each deeper guide
(listed at the end) owns its own detailed mechanics.

Out of scope: how any single crate does its own job alone. No SQLite schema, no JSON file layout,
no WebSocket framing, no backend mechanics of any kind. Also out of scope: naming history, API
spellings as commitments, and implementation-status reporting beyond the narrow places where a
settled behavior is not built yet and a reader would otherwise be misled.

Eight sections follow one spine — assemble, scope an operation, read, observe, publish, reach
relays, survive being offline, start and stop — plus a ninth that names what is genuinely
unfinished. Each carries three planning fields: **core idea**, **evidence**, **artifacts**. Those
three fields are what the user asked an outline to contain; they are planning scaffolding, not the
published guide's headings. The guide is ordinary technical prose, not a checklist.

## How evidence is labeled

The user's own words govern, and where they changed, the latest dated statement governs. A spec
`## Design` heading is not evidence that the paragraph under it is current or approved: several
areas carry later Assumptions that supersede earlier text without the heading structure saying so,
and several `Open:` labels were simply never edited after the user ruled. Source code proves what
the current implementation does; it is never, by itself, authority that the current shape is
final. Each evidence line is labeled:

- **[target]** — settled finished design: the user's words, or a dated decision later than
  anything it contradicts.
- **[current]** — what master does today, cited as evidence of a mechanism and of the shape of the
  problem, not as the final answer.
- **[gap]** — behavior is settled target; master does not do it yet. A known, sourced
  implementation gap, not a decision anyone is waiting on.

Two details bearing on *this overview* are genuinely undecided; they are in §9 and marked
**[undecided]**. That is a statement about this guide's scope, not a claim that the product has
exactly two open questions.

**Naming.** The per-operation value carrying a resolved scope is called the *scoped handle* in
this guide. The user chose `FavaHandle` (`scope.md:394-398`, 2026-09-14); master writes `Scoped`
(`crates/fava/src/lib.rs:278`). The guide uses neither spelling as a target-API commitment and
invents no third name. Nothing in this guide turns a role into a promised public signature.

---

## 1. What the architecture is protecting, and how the pieces are assembled

**Core idea.** fava2 is deliberately a set of owners that each hold one fact and never ask each
other about state they do not own; they publish current values and react to changes. The design
goal is containment: a part that goes wrong can be rewritten without taking the rest with it, and
a caller never has to know why its work is not finished yet. `publish` is the canonical example —
it knows it wants this event on this relay, and nothing about whether a signer exists, whether the
connection is up, or whether the relay demanded AUTH; when those things resolve, work proceeds on
its own. `fava` itself is the assembly: it builds the owners, wires them once, hands each call to
the owner that answers it, and holds no domain state. Protocol and router crates sit *above* that
surface and consume it exactly as an app does — the dependency arrow never points back at them.

**Evidence.**
- [target] `product.md:770` (2026-09-04 11:32, dated at `product.md:776`), the architecture's own
  charter: "no single part of Fava can grow out of scope and derail things… if a publish fails
  because of X that should be of no concern to publish()… when eventX becomes publishable to
  relay1 then things proceed automatically". The same message is quoted at `fava.md:85` and
  `publications.md:606`.
- [target] `product.md:745` (2026-09-03): `fava` as a crate is "an absolute terrible place to put
  all ownership; it will grow into owning everything" — the assembly holds no domain state.
- [target] `boundaries.md:22-64` ("One owner per fact"): a second copy of a rule or a second read
  path is the smell every time; `boundaries.md:54` (2026-10-10): "Validating and checking things
  about an event happens ONLY at the edges".
- [target] `boundaries.md:244-264` ("The entry point and the core know no protocol"), with the
  user's own reactions: "so 'fava' learns what 'follow' means?" (`:258`), "fava shouldn't know
  simple groups crate exists" (`:262`).
- [target] `fava.md:424-427`: fava "depends on no router crate and no protocol crate";
  `fava.md:458-460`: a reading router "receives `&Fava` and uses the same scoped subscriptions as
  an app… there is no assembly wrapper around that consumer path"; `routing.md:865-869`: a router
  "uses existing public owners, with no router-only lookup interface".
- [current] `crates/fava/src/lib.rs:52-127` — the actual assembly: one `Events` (with the optional
  cache), `Accounts`, `Routing`, a relay registry keyed by `(URL, account)`, `Publications` built
  with that relay constructor, and one record channel drained on its own thread.
- [current] the real dependency graph, read from every crate's `[dependencies]`: `fava-live`,
  `fava-event-model` and `fava-scope` depend on no other fava crate (each has its own external
  dependencies); `fava-events` depends on event-model, event-store and live — **not** on relay or
  publications; `fava-relay` depends on event-model and live only; `fava-subscriptions` on events,
  relay, routing, scope, live; `fava-publications` on accounts, event-model, relay, routing,
  scope; `fava` on all of those; and `fava-follows` and `fava-router-outbox` on `fava`. The
  direction the specs require is the direction the manifests already have.
- [current, do not treat as target] `boundaries.md:1166-1188` is a useful owner table but is stale
  as a map of master: it lists `fava-relay-pools`, `fava-router-app`, `fava-router-hints` and
  `fava-simple-groups`, none of which exist under `crates/` today, and it still gives
  `fava-subscriptions` a dependency on publications, which master dropped.

**Artifacts.**
1. **The ownership/dependency map** — the guide's anchor table, one row per owner: *what it owns*
   / *what it depends on* / *what it must not know*. Built from the manifests above plus the
   settled ownership rulings, not copied from `boundaries.md:1166`. Rows: `fava-live` (one current
   value, views, derived values), `fava-event-model` (the event and record shapes and the shared
   Nostr rules), `fava-events` (useful-event truth), the cache boundary and its adapters,
   `fava-accounts` (accounts, current account, signers, signing), `fava-subscriptions` (read
   demand, progress, lifetime), `fava-publications` (durable intent, destinations, per-destination
   answers), `fava-routing` + the router crates, `fava-relay` (one relay's connection, wire,
   AUTH), the relay-pool concern (registry/creation/lifetime, its own crate — §6), `fava-scope`
   (operation context, owns no runtime), `fava` (assembly only), and the protocol/consumer tier
   above it.
2. **A direction-of-knowledge figure** — a layered picture showing the arrow only ever pointing
   down into `fava`, with the protocol/router tier drawn on top, and
   `fava-live`/`fava-event-model`/ `fava-scope` drawn as leaves everything may know.
3. **The assembly trace** — what `Fava::new` does in order, in prose keyed to
   `crates/fava/src/lib.rs:52-127`: create the record channel and its sink, build Events over the
   optional cache, build Accounts/Routing and the relay registry, build Subscriptions with a relay
   getter, build Publications with Accounts/Routing/that getter/that same sink, start the drain.

---

## 2. One operation's context: the scope and the scoped handle

**Core idea.** Every app operation carries a resolved context — which account acts, whether relay
work happens at all, which relays, whether reads consult the cache — and that context travels one
way: an app applies a scope and gets a scoped handle, and every operation — signing, publishing,
reading once, counting, reading live — happens on that handle. There is no second way to express
any of those constraints: no per-call relay argument, no account parameter, no "restricted
sources" flag, and no special door for any one operation. The scope reaches the queries nested
inside the operation it scopes, including those a protocol helper opens while fulfilling it.

**Evidence.**
- [target] `scope.md:721-731` (2026-09-10 08:57), the user's own example — one scope applied to a
  subscribe "applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and
  fava_nip02::follows_for". The spec marks this as explicitly changing the 2026-09-07 agreement
  that nested queries keep their own scopes, and marks it Firm.
- [target] `product.md:956` (2026-09-19): "there is no special path for watch/query/count....
  everything is the same! exceptions are ALWAYS a tell that you are overcomplicating things".
- [target] `scope.md:400-410` (2026-09-15 07:36): `watch` having its own code path "is a bug"; it
  "should literally just be syntactic sugar that just sets the scope to not demand anything from
  relays".
- [target] `scope.md:870-878`: one handle, `scoped` the only way to vary an operation's context —
  no `with_account`, `only`, `via` or `no_relays`, and a publication input carries only the event.
  Account and relays come from the scope (`publications.md:1349`).
- [target] `scope.md:757-772` (A6, A9, A10, carrying the 2026-09-30 and 2026-10-07 corrections):
  what each field means, including that an exclusive set is the whole network work set and
  suppresses routers, and that read *demand* and read *admission* are deliberately different sets.
- [current] `crates/fava-scope/src/lib.rs` — `Scope` is partial values over a `ResolvedScope`;
  `work_relays()`, `uses_routers()` and `admitted_relays()` are derived from it, so no consumer
  re-derives the policy. `fava-scope` depends on no fava crate and owns no runtime.
- [current] `crates/fava/src/lib.rs:145-180, 285-308` — `apply`/`scoped`/`default`, and a handle
  that forwards reading, counting, subscribing, signing, publishing and publication inspection to
  their owners. A read with relay work turned off is the same path as any other read; the guide
  should not present a `watch` operation as existing or promised. If such a name ever appears it
  can only be sugar over that same path — never a second door (`scope.md:400-410`).
- [target behavior, landed] **How the scope reaches a nested helper read: the caller hands the
  helper its scoped handle.** `crates/fava-follows/src/lib.rs:16` is `follows(scope: &Scoped,
  authors: Live<BTreeSet<PublicKey>>)`, which opens its own subscription *on that handle*. This is
  the mechanism, and for follows it has landed — the prior revision of this outline claimed master
  runs every helper under shared defaults, which is no longer true. `scope.md:807-809` (A13)
  treats "how a scope reaches a request's inner inputs" as unchosen; the guide states the settled
  requirement and the observed mechanism without promising a signature. The requirement covers a
  helper opening a read inside the operation — not rebinding a `Live` value that was created
  independently and handed in as an input.

**Artifacts.**
1. **The `Scope`/`Sources` field table** — one row per field: who reads it, what it changes, what
   it deliberately does *not* change (notably: `cache` is a read choice and never a write choice;
   `exclusive_relays` is the whole network set for publication but only part of the admission
   union for reads). From `scope.md:836-868` plus the derived accessors in source.
2. **A worked two-level example** — the user's own shape from `scope.md:725-731`: one scope, a
   subscribe inside it, and a follows helper opening its own read under the same scope. Paired
   with `crates/fava-follows/src/lib.rs:16-37` as the real code that does it, so the reader sees
   the mechanism rather than an invented context API.
3. **A one-paragraph "one door" list** — the things that are deliberately *not* parameters, each
   with the rule it would violate.

---

## 3. The read: one event level, one matching owner

**Core idea.** All reads resolve against one level of events, and one owner decides what is in it.
`fava-events` owns the combined selection: NIP-01 matching, replaceable and addressable
replacement, NIP-09 deletion, expiry, and therefore counts. Nothing downstream re-derives any of
those rules, and nothing upstream decides them: a receiving edge decides whatever check it needs
*before* an event enters, and after that no layer re-validates. An event record carries its body
plus one relay map, and that map is the whole vocabulary of relay facts: a relay absent from it is
unknown, a relay present with no time is *intended*, a relay present with a time is *observed*.
Relay admission for a read is an intersection against that map, which is why a publication's
intended destinations and a relay's actual delivery are admitted by one rule rather than two. The
physical cache is optional. Turning it off for an operation removes exactly one contributor — that
operation's cache snapshot; direct retained records and other sources still take part and still
face the ordinary relay admission. It is never a write choice.

**Evidence.**
- [target] `boundaries.md:38-40` ("sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST"),
  `boundaries.md:50-52` (a second check in another layer is a second owner), `boundaries.md:54-62`
  (2026-10-10): from Events' point of view every event is already trusted; the input edge owns the
  decision and "observers do not validate events".
- [target] `EXPLICIT_REQUIREMENTS.md:848-858`: queued publications are read through the ordinary
  read; a separate reader "creates a second path"; pending publications behave "exactly like a
  relay", "just another entity (like a relay) that sends us an event" (2026-07-26), restated for
  fava2 in 2026-09-19's "everything is the same".
- [target/current] `events.md:844-859` — the current authority for the read model: `update` takes
  direct full records, `add_source` adds read-only sources, and `query`, `count` and `observe` use
  one combined selection; sources select and then *support* the selected names with bodies, relay
  facts, deletions and newest coordinate versions; expiry/deletion/replacement apply once to that
  combined material; each filter's limit applies only after every source has contributed.
  Supplemented by `events.md:709-734` (A33-A35, 2026-10-14): one complete cache snapshot per
  caller, a failed cache read being that caller's empty snapshot, the `Option<BTreeSet<RelayUrl>>`
  admission rule where an intended relay qualifies, and expiry keeping deletion/newest facts so it
  cannot resurrect an obsolete record.
- [do not cite as current] `events.md:869` opens "Superseded one-store implementation", and
  `events.md:889-933`'s per-kind "Accepting events"/"Watches" subsections belong to it. `A28`
  (`events.md:674-679`) names exactly what it replaces: "the removed one-store `accept` and
  `Watch` design". The heading structure does not mark them, so a reader must be told.
- [current] `crates/fava-event-model/src/lib.rs:25` (`sig: Option<Signature>`): an unsigned event
  is an ordinary event whose signature is `None`, and `:281-291` is the test that fixes the
  behavior — the same id before and after, `signed()` empty until the signature arrives. The
  all-zero placeholder some spec text describes is not the shape. Also `:18-26` (the event),
  `:77-99` (`EventRecord` is a body plus `BTreeMap<RelayUrl, Option<Timestamp>>`), `:100-105`
  (`Source`), `:123-156` (`deletes`, `supersedes`, `expired` — the shared rules live below Events
  so nothing duplicates them).
- [current] `crates/fava-events/src/lib.rs:156-189` (`update`: ephemeral input goes only to
  occurrence queues; everything else merges, reduces, notifies observations, then queues the
  already-decided records and retirements to the optional cache), `:191-258` (`select`: the one
  combined selection, admission filter, then limits), `:263-279` (`count` is the same selection
  with limits removed), `fn admitted` (membership against the record's relay keys).
- [current] `crates/fava-event-store/src/lib.rs:25-33` (the `EventCache` boundary: one complete
  read, plus `persist` of records Events already decided), `:41-47` + `:135-180` (a physical read
  failure increments an owner-local counter and returns an empty contribution; writes queue to a
  background worker in submission order and never hold up Events).
- [target] `fava.md:393-400` (A16, 2026-10-14): the cache is `Option`; `None` means there is no
  physical cache; `cache: false` is a read choice that never suppresses the cache's automatic
  writes (`events.md:699-700`, A31). What it removes precisely is that caller's cache snapshot:
  `events.md:717-722` (A33) keeps direct input and other sources in the same selection under the
  same admission rule, so cache-off narrows the contributors and changes no other behavior.
- [target] `subscriptions.md:1039-1058` + `relays.md:883-888`: Subscriptions owns the demand it
  places, its progress and its lifetime; it owns no matching. `EOSE` is one REQ's progress — never
  global read completion, and never proof about a publication.

**Artifacts.**
1. **The read-path figure** — app → scoped handle → (query/count straight to Events; subscribe
   through Subscriptions for demand and lifetime) → Events' one combined selection over direct
   records + read-only sources + the optional cache snapshot → reduce once → admit by relay map →
   apply limits. Drawn so the two entry shapes visibly meet at the same selection.
2. **The relay-map table** — the three states (absent/unknown, `None`/intended,
   `Some(t)`/observed) × what each means for an ordinary read and for an exclusive read. This is
   the artifact that makes §5's and §7's visibility rules a consequence rather than a separate
   rule.
3. **A merge trace** — one id arriving three times: unsigned from a publication, then signed, then
   confirmed by a relay. Shows a better version replacing in place, an intention never erasing an
   observation, and observers seeing each step as an ordinary change.
4. **A short "who owns which Nostr rule" list** — matching, replacement, deletion, expiry, counts:
   all Events; so that the deeper guides have one place to point back to.

---

## 4. The one way state is observed

**Core idea.** Every changing value in fava2 is published the same way: one producer holds one
current immutable value, any number of views observe it, and a wake carries nothing — it says
"read again". Derived values compose other live values and recompute only when read, so a
subscription's results, the current account, a follow set, a route's destinations, a REQ's
progress and a publication's facts are all read with the same two calls. This is why no owner
needs a bespoke notification type, and why no owner needs to know who is listening. Two properties
matter at architecture level: an owner finishes its own serialized transition *before* any wake or
destructor runs, so no callback runs under an owner's lock and a woken reader may immediately read
back in; and a view can retain the work registration that feeds it, so a live result stays alive
after the handle that opened it is dropped.

**Evidence.**
- [target] `live-values.md:433-470`: one current immutable value per producer; a wake carries
  nothing and each view has its own cursor; several changes before a read give one wake; the crate
  deliberately adds no waiting combinators on top of snapshot-and-wake.
- [target] `live-values.md:462-481` (derived values: `map`, `zip`, `all`, `fixed`, `derived`; a
  derived read re-checks that no input moved, so an account switch cannot produce a mixed result).
- [target] `product.md:1152` ("Nothing polls. Owners wake dependants"), and the user's own rule
  "favour signals over cross-domain knowledge" (`product.md:623`, also quoted at
  `live-values.md:137` and `misc.md:1058`).
- [current] `crates/fava-live/src/lib.rs:270-310` (`replace` returns a `Notification` the owner
  dispatches after its transition), `:154-162` ("No observation lock is held while a waker or
  retired-value destructor runs, so either may reenter observation"), `:313-320` (closure and
  retained-registration release complete before a waiter sees `Closed`; registration destructors
  run without an observation lock), `:613-626` (`retain_registration`).
- [current] `crates/fava-subscriptions/src/lib.rs:455-476`: `records()` and `demands()` each
  return a view that retains the subscription's registration — the verified mechanism for a live
  result outliving its handle.
- [current] `crates/fava-subscriptions/src/lib.rs:19-40` — a request is either fixed filters or
  one live filter value; a live request changes the existing observation and relay demand rather
  than opening a second read. `crates/fava-follows/src/lib.rs:16-37` shows the composition end to
  end: a `Live` set of authors maps into filters, the subscription's records map back out into a
  `Live` follow set.
- [target behavior, name unproven] the reactive-input *capability* — a read built on the current
  account follows account switches, a read built on a follow list follows follows — is firm and
  repeated (`subscriptions.md:1005-1021`). The `LiveFilter` type name in that spec sample is
  implementation text, not a proven final spelling; master expresses the same capability as a live
  filter value. The guide describes the capability and shows the real composition.
- [current] observations also carry a transient occurrence queue for ephemeral events, which are
  delivered and never retained (`events.md:681-688`, A29, the occurrence-queue sentence at
  `:685-686`; `crates/fava-events/src/lib.rs:165-168`).

**Artifacts.**
1. **A snapshot-and-wake sequence** — producer transition → value installed → owner finishes
   transition → notify → each view's cursor fires once → readers re-read. Annotated with where the
   lock is and is not held.
2. **The "everything observed the same way" inventory** — a short table: subscription records,
   relay demands and REQ progress, route destinations, connection state, accounts and the current
   account, publication facts. Column: what the value is; column: what a change means. No DTO
   names promised; roles only.
3. **A registration-lifetime note with the follows example** — the read stays open because the
   value kept it, not because the app kept a handle.

---

## 5. Publishing: an accepted intent, then signing, then delivery

**Core idea.** A publish call hands over an event and nothing else; the acting account and the
destinations come from the scope. What it produces is an **accepted intent**: a durable record of
the event, the destinations it is for, and each destination's answer so far. Acceptance is what
the app gets to rely on — it does not mean signed, sent, or confirmed, and it is not a network
operation. From there three things proceed on their own, in any order the world allows: the record
reaches the read level, so the event is locally visible like any other event; Accounts is asked
for a signature and *waits* if no signer is available — waiting is the normal state, not a
failure; routing grows a destination set and each destination is sent to as soon as the event is
signed and that destination is committed. Delivery is only ever established by an actual per-relay
answer. Publications never calls Events and is not an Events source: it emits its full record on
the assembly's record sink at admission and on every subsequent change, and the drain delivers it.

**Evidence.**
- [target] `publications.md:927` (2026-09-15 11:43): "the pre-signature value MUST be called Event
  — it's fucking literally a fucking event, it just has an empty sig field… stop inventing
  bullshit that's not needed"; when the signature arrives the signed event is delivered again "in
  the exact same fucking way that a replaceable event arrives". `publications.md:923` (11:27, same
  day) is the path: Publications sends the new publication to the event owner "even before its
  fucking signature arrives". `EXPLICIT_REQUIREMENTS.md:793` and `:866-869` carry the same ruling:
  the unsigned Event goes through Events, and it "MUST be called Event". The agent attribution
  note at `publications.md:929-931` — "On master Events stores only the verified signed copy; the
  unsigned event reaches reads through Subscriptions" — is **stale**, not a current-master fact
  and not a gap: the one sink and `Events::update` cited below are what master actually does, and
  `Subscriptions` no longer depends on `Publications` at all. If the guide mentions that sentence,
  it labels it superseded.
- [target] `publications.md:945` / `product.md:956` (2026-09-19): there is no "should this
  publication be shown" question; signed or not it is the same code.
- [target] `EXPLICIT_REQUIREMENTS.md:225` (2026-08-19): "Signing goes through one door, and there
  is one way of signing"; `:226` (2026-08-12, 2026-09-03): signers are asynchronous, can take real
  time, and can be temporarily unavailable; `:229-233`: an account whose signer is unreachable is
  still known — its signer is simply down. One asynchronous signing path is the required behavior;
  the call shape is not described in this guide. `accounts.md:515-527` (A6) still carries an
  `Open:` label about two signing calls; the 2026-08-19 ruling settles the behavior, and a stale
  Open label does not reopen it.
- [target] `accounts.md:491-498` (2026-10-14, the user's own selection): "return the signature
  string, exclusively… it doesn't need to compare anything!… simply get the fucking signature and
  put it in the fucking event"; `accounts.md:530-536` (A8) and `publications.md:1274-1278` (A7):
  the payload's id is fixed once, the signature is attached, and nothing downstream re-verifies
  it.
- [target] `publications.md:1346-1350` (A16): the event input carries only the event; relays and
  account come from the scope. `scope.md:877-878`: the same rule from the scope side.
- [target] `publications.md:1287-1300` (A9-A11): a publication owns its destinations and each
  destination's factual answer — accepted or refused with the relay's exact message — a
  destination with no answer stays unanswered, local give-up is not an answer, and the first
  factual answer settles that destination. These per-intent answers stay distinct from the event
  record's relay observations.
- [target] `publications.md:1293-1297` (A10): destinations only grow, and a destination is sent to
  as soon as the event is ready and that destination is committed — discovery of another
  recipient's relays never gates those sends. A10 words the readiness condition as the event being
  "accepted"; the guide should say plainly that a relay is written to once the event carries its
  signature, since an unsigned event is not a thing a relay can be given
  (`crates/fava-publications/src/lib.rs:383-470`, where sends start from the signed event).
- [target] `publications.md:1279-1286` (A8, A8a, 2026-10-14): Publications emits its ordinary full
  record to the assembly-provided sender on admission and on each change, and again when retained
  publications are reopened; it "neither calls Events nor becomes an Events source".
- [current, corrects the prior outline] **one sink, two producers.** The sink Publications is
  given and the sink every `Relay` is given are the same value: `crates/fava/src/lib.rs:58-64`
  builds one `RecordSink` over one channel; `:106-123` is the thread that drains it into
  `Events::update`; `:272` hands that same sink to `Relay::new`; `:101-106` hands it to
  Publications. There is no separate direct Events call from the relay side. `relays.md:953-956`
  (A12) and `events.md:804-806` (A18) still describe `Events::accept(events, Source::Relay(url))`;
  that call and that enum no longer exist, and `relays.md:883-888` (A37, 2026-10-14) replaces it
  with "emits matching full `EventRecord`s on its ordinary record channel".
- [current] the receiving edge that does validate: `crates/fava-relay/src/relay.rs:865` admits an
  inbound event only when `event.verify()` succeeds, then emits. That is the one check, at the one
  edge, exactly as `boundaries.md:38-40` requires — and it is the reason nothing after it
  re-checks.
- [current] `crates/fava-publications/src/lib.rs:218-255` (accept: refuse with no delivery path,
  save, stamp each target into the record's relay map as an intention, emit, then resume),
  `:323-342` (every later change re-saves and re-emits the full record), `:536-565`
  (`signed_event`: ask Accounts and wait on the live result with no timeout; a signature arriving
  replaces the body in place, same id), `:383-470` (`deliver`: routing and signing run
  concurrently; sends start per committed destination once the event is signed).
- [target] **waiting is not failing, and failing is still failing.** No signer attached or a
  signer reported unavailable means the publication waits, with no timeout
  (`crates/fava-publications/src/lib.rs:536-565`; `EXPLICIT_REQUIREMENTS.md:229-233`). A signing
  attempt that comes back with an error *is* an observable signing failure, and that includes a
  remote signer that could not be reached once asked (`publications.md:1274-1278`, A7). What is
  not a signing failure: a relay refusing the event, and a stop or cancellation of the
  publication. The guide must draw the line at "was the signer asked, and did the answer come back
  an error?", not at "is the signer up?". Three things not to carry over from A7's wording: a
  returned signing error is a **runtime-observable fact**, not a durable terminal transition that
  rewrites retained intent into a rejected state; it is never written into a destination's answer
  slot as a refusal, because only a relay's own answer can occupy that fact
  (`publications.md:1298-1300`, A11, on local give-up); and `PublicationError::Signing` is not
  presented as the final surface. The guide promises no automatic retry semantics either way.
- [target, surface deliberately unnamed] **publication facts use the common live mechanism of
  §4.** Durable intent and per-destination answers are one kind of fact; an actual runtime signing
  failure is another. The reviewed direction for exposing them exists but is unmerged, and this
  overview names no DTO or method set for it: committing to an interface here would be a
  commitment the overview does not need to make. `live-values.md:488` lists where live values
  appear; the binding requirements are the visibility, honest-facts and simplicity rules already
  cited.

**Artifacts.**
1. **The publish sequence** — scoped handle → accept (durable record, destinations stamped as
   intentions) → emit on the record sink → *(concurrently)* ask Accounts and wait / ask Routing
   and grow destinations → signature arrives, body replaced in place, re-emitted → send per
   committed destination → record each relay's factual answer, re-emitted. Drawn with the drain as
   an asynchronous hop so no reader infers a synchronous publish-return-to-observer guarantee.
2. **The two-producer/one-drain figure** — Relay and Publications both emit full records on the
   one sink; the drain is the only caller of Events' input; the relay's verify-at-the-edge check
   is drawn on the relay side only. This replaces the prior outline's claim of two separate
   ingestion calls and is the single most important correction in this revision.
3. **A facts-versus-inference list** — what *is* evidence about a destination: that relay's own
   `OK` true for the event, or the event actually observed coming back from that relay (which is a
   relay observation on the combined record, a different fact from the per-intent answer and kept
   distinct from it). A refusal is equally a fact, and it is not success. What is *not* evidence
   of anything: an event id, a retained intention, a committed destination, an `EOSE`. Short, and
   reused by §7.
4. **A signing-state distinction paragraph** — not yet asked / asked and waiting / asked and
   answered with an error (a signing failure, remote-signer unreachability included) / stopped or
   cancelled / signed but refused by a relay. Each with what an app sees. Roles, not error type
   names.

---

## 6. Reaching relays: routing, connections, and authentication

**Core idea.** Three separate owners stand between an operation and a socket, and none of them
knows the others' business. Routing answers "which relays?" by running the app's routers in the
app's order, in one pass, from memory only — it never waits, and its answer grows as routers learn
more, so consumers can start using destinations before discovery finishes. A relay is identified
by exactly `(URL, required account)`; the object with that identity owns one connection,
everything demanded of it, and the AUTH challenge that arrives on it. Registry, creation and
lifetime of the set of relays is a separate concern in its own crate, not the connection owner's
job and not the assembly's domain state. Authentication is not a fourth owner: the wire mechanics
live with the relay, and the app contributes only policy — an ordered chain of asynchronous
policies, each answering with a decision or declining to answer, the first real decision winning
and an explicit fallback ending the chain. A policy that is still thinking blocks nothing: the
connection keeps reading and writing, and shutdown proceeds.

**Evidence.**
- [target] `relays.md:793-795` (2026-09-15 11:27): "the each relay (`fava-relay`) is in charge of
  managing its demands"; `relays.md:812-815` (2026-09-15 13:23): "relay pool should be a separate
  concern… `fava-relay::RelayPool` shouldn't exist"; `relays.md:817-819` (2026-09-15 14:40):
  NIP-11 belongs to an individual relay, not a pool; `relays.md:826` (2026-09-18): separate
  connections per `(relay URL, required account)`, answered "yes". Registry/creation/lifetime in
  the pool crate, demand in each relay. This chronology is settled; the registry living inside
  `fava` today (`crates/fava/src/lib.rs:33, 262-275`) is misplaced implementation, not authority.
- [target] `relays.md:890-902` (A1, A2): the registry "never connects or disconnects anything and
  receives no demand"; what holds a connection is the work itself, and the last holder dropping
  closes it. No per-event-author sockets: identity is exactly URL plus the account whose AUTH the
  connection must answer (`authentication.md:689-695`).
- [target] `routing.md:841-849`: routed only when relay work is enabled and no exclusive set is
  supplied; neither Subscriptions nor Publications knows which routers exist.
  `routing.md:875-877`: a router "answers at once from one read of what the router holds, given
  the destinations earlier routers picked"; `routing.md:898-900`: the first pass runs inside the
  route call, "so a new route already holds every relay the routers know from memory", and later
  wakes grow it; `routing.md:906`: "An unfinished update is usable." Destinations and `finished`
  are published together. `routing.md:919-926`: the target built-in router table. The crisper
  phrasing "no network, no disk, no waiting" is [current] — it is the contract comment at
  `crates/fava-routing/src/lib.rs:125`, not spec text.
- [current] `crates/fava-routing/src/lib.rs:103-134` (the `Router`/`RouterWork` contract, with
  "Answers from memory only" in the contract itself), `:474-540` (install, route, shutdown);
  `crates/fava-subscriptions/src/lib.rs:215-263` (a read opens a route and refreshes its demands
  as the route grows); `crates/fava-publications/src/lib.rs:383-410` (a publication routes and
  sends concurrently). Two routers ship today — `fava-router-outbox` and `fava-router-fallback`;
  the app-relays and hints rows of `routing.md`'s table have no crate under `crates/` yet.
- [current, and the cleanest proof of §1's direction]
  `crates/fava-router-outbox/src/lib.rs:38-60`: `Outbox::new(fava, indexers, config)` is a router
  built entirely out of ordinary scoped subscriptions — one with relay work off to hold selected
  relay lists, one on fixed indexers for unresolved authors — and its own doc comment records that
  "neither subscription can invoke routing", which is what keeps the composition acyclic.
- [current] `crates/fava-relay/src/relay.rs:239-381`: one `Relay` owns its transport session, its
  REQ demands and their progress, its sends, its NIP-11 document and its connected state, and
  emits records on the injected sink. It depends only on `fava-event-model` and `fava-live` — it
  needs no knowledge of Events, routing or publications at all.
- [target] `relays.md:883-888` (A37): a retained request is the relay's real read demand and
  exposes one live progress value; dropping the handle releases the demand; EOSE moves progress
  and neither releases nor completes the request. [gap] the same assumption states plainly that
  "sharing, covering and batching are deliberately not restored here", while the settled target —
  union and debounce before sending, coverage by already-sent requests after, and a sent request
  never replaced — is the user's repeated rule in `relays.md`'s Requested section. Named as a
  sourced gap; no replacement algorithm is proposed in this guide.
- [target] `authentication.md:744-747` ("Requested, not met by master"): "Policies fava ships… and
  a chain of policies asked one by one, the first decision winning, with an explicit fallback
  (2026-09-03, 2026-09-07)." Firm. [gap] master has no AUTH at all. The searches that establish
  this, so a reviewer can re-run them: `crates/fava-relay/src/wire.rs:8-41` lists every inbound
  and outbound frame and has no AUTH variant; `grep -rn
  'AuthenticationPolicy\|AuthenticationDecision\|auth_policy' crates/` and `grep -rni auth
  crates/fava-relay/src crates/fava/src` both return nothing. The settled behavior stands; only
  the building is outstanding.
- [target] `authentication.md:649-652` (A19) and `:670-687`: AUTH is handled inside the connection
  that received the challenge; REQs, counts, sends and publications do not handle it; a policy
  that asks a person completes when they answer, "nothing polls, and the connection keeps reading
  and writing meanwhile". `authentication.md:703-715`: what waits does not know it is waiting,
  there is no deadline, and how far a connection's authentication has got is not visible — no
  auth-status value is added.
- [target] `authentication.md:691-694`: a connection authenticates as the account its identity
  requires, which is why that account is part of the identity — Accounts signs the AUTH event for
  that required account. `relays.md:826` (2026-09-18) settles identity as exactly `(URL, required
  account)`; `authentication.md:696-701`'s per-author send connections contradict that and are not
  carried into this guide. There are no per-event-author sockets and no per-event-author
  authentication identity.

**Artifacts.**
1. **A routing pass trace** — three routers, two pubkeys, one slow lookup: the first pass returns
   what is in memory, the read places demands on those relays immediately, a later wake adds a
   relay, and the demand set grows. "Nothing is removed" belongs to *this* scenario — one route
   growing by discovery (`routing.md:898-903`) — and must not be written as a standing invariant:
   a changed filter set or account replaces a read's demands, and the replacement is acquired
   before the displaced one is released (`crates/fava-subscriptions/src/lib.rs:215-263` and the
   `demands()` note at `:467-476`).
2. **The relay identity figure** — one URL with three identities (no account, as Alice, as Bob),
   three connections, and the demands each holds; annotated with what is *not* part of an identity
   (a published event's author, which never opens a socket of its own).
3. **An AUTH timeline** — challenge arrives on connection → policies asked in order, each
   asynchronous, declining to answer falling through → first decision wins (or the explicit
   fallback ends the chain) → relay builds and signs the AUTH event through Accounts and writes it
   → the relay's answer settles it, and open demands are written again. Drawn with a parallel
   track showing reading, writing and shutdown continuing throughout. No state machine type named.
4. **A responsibility split table** — "which relays" / "this relay's connection and demands" /
   "the set of relays" / "whether to authenticate" — owner per row, and the rule that assigns it.

---

## 7. Offline-first: what holds without a network, and where the limits really are

**Core idea.** fava2 is built so that being offline is an ordinary state rather than an error
path. An app can publish with no network and no available signer; the event becomes visible at
once in every matching read, unsigned if that is what it is, and publishing continues when the
world allows. What makes that work is that every piece of it is already the ordinary path: the
intent is durable, the unsigned event is an ordinary event, local visibility goes through the same
selection, and resumption is an owner reacting to a change rather than a caller retrying. The
limits are just as important and follow from §3 and §5 rather than being separate rules: local
acceptance is not confirmation, and visibility still obeys the read's own filters and relay
admission — an exclusive read admits a locally accepted event only if one of its intended or
observed relays is in that set. Local *history* depends on a cache the app may not have supplied;
without one, reads see what this process knows. A deeper offline-first guide follows; this section
states the premise and its edges.

**Evidence.**
- [target] `product.md:749-755` (2026-09-03): "it should be perfectly possible to be offline,
  publish a kind:1 p-tagging someone's pubkey… the event becomes immediately visible (as unsigned
  if the signer is not yet available because we're offline) in observers that have filters
  matching the new event. Once we go online the publishing continues."
- [target] `product.md:270-274` (and `event-store.md:121`): "the offline-first part *is* needed,
  stuff like that *is* important, what we dont need to obsess over is this 'faulty disk
  protection' and shit like that" — offline-first is required; protecting against a failing disk
  is explicitly not a requirement.
- [target] `product.md:1154-1156` ("Local-first"): the event shows at once in every matching
  subscription, and delivery continues when signing, routing and relays allow.
- [target] `product.md:770` (2026-09-04 11:32) again, read as the offline mechanism rather than a
  slogan: publish holds only its own intent, and progress happens when the blocking condition
  changes — "eventX gains a signature because the signer that was offline comes in… or relay1
  comes online… or relay1 accepts our authentication".
- [target] **the visibility limit.** `scope.md:757-762` (A6, with the 2026-09-30 and 2026-10-07
  corrections): an exclusive read admits a record whose actual source is a listed relay or whose
  retained intent names one; bare local acceptance "has no matching intent".
  `publications.md:1502-1504`: an exclusive read requires a matching intended destination or an
  actual relay source, and a routed publication with no destination yet does not qualify on local
  provenance alone. In §3's vocabulary this is one intersection against the record's relay map,
  not a second rule.
- [target] **the confirmation limit.** `product.md:1149-1151` ("Say what is"): results report
  facts and leave interpretation to the app. Confirmation needs an actual fact about that relay —
  its `OK` true for the event, or the event observed back from it — and a refusal is a fact that
  is not success (`publications.md:1287-1300`; `relays.md:969-971`, A16). Per-intent answers stay
  distinct from the combined record's relay observations (`publications.md:1290-1292`). An id, a
  retained intention and an `EOSE` establish none of it (`relays.md:883-888`).
- [target/current] **the local-history limit, and two different losses.** The cache is optional
  (`fava.md:393-400`); with none there is no snapshot to contribute, and an operation with cache
  off drops its own cache snapshot while direct records and other sources still answer under the
  ordinary admission rule (`events.md:717-722`). Within a running process, useful writes are
  queued and not dropped: Events decides what to persist and hands it over, and the queue is
  drained in submission order (`crates/fava-event-store/src/lib.rs:62-95, 160-180`). A physical
  failure stays at the cache owner as a counter and contributes an empty snapshot to that one
  reader (`:135-159`; `events.md:861-867`); callers get no receipt and poll nothing. That is a
  statement about the optional cache's runtime behavior — it is deliberately *not* a claim about
  what survives a crash, and it is not the durable publication store, which is a different owner
  whose write failure is reported at acceptance (`publications.md:1351-1360`).
- [scope note] the forthcoming offline-first guide owns the deeper treatment; this section exists
  because an overview that omits it would misrepresent the architecture's premise.

**Artifacts.**
1. **An offline publish walkthrough** — airplane mode, publish, event visible unsigned, app
   restarted, network returns, signature arrives, destinations discovered, sends answered. One
   narrative crossing §2, §3, §4, §5, §6 and §8, which is what makes it an overview artifact
   rather than a duplicate of the offline guide.
2. **A "what you may and may not conclude" table** — accepted / locally visible / signed /
   destination committed / sent / answered, each row with what it does and does not establish.
3. **A loss-boundaries note** — three distinct things kept apart in two sentences each: runtime
   queued cache work (not dropped), optional cache contents after a crash (not promised here), and
   durable publication intent (the thing restart is built around).

---

## 8. Starting, restoring, and stopping

**Core idea.** fava2 holds no persistence of its own: what comes back on start comes from the app.
The app supplies its accounts and signers, its cache adapter if it wants local history, its
publication store and its routers. Publications then loads every record its store retained and
re-emits each one as an ordinary record, so reads see restored publications by the ordinary path
and need no restoration-specific read. The facts those records already carry — destinations taken,
answers received — are real facts and stay; what resumes is only the work still outstanding: a
signature not yet obtained, a route still open, a send still unanswered. Nothing replays a network
exchange and nothing fabricates an outcome that never arrived. Which records the store kept is the
adapter's retention policy, not a core rule.

Shutdown is the mirror image and is explicit: calling it closes admission immediately, and
awaiting it confirms that work has actually stopped. That completion is retained, so concurrent
and abandoned awaiters all observe the same one shutdown; owners stop in an order that leaves the
event owner last, because every other owner may still be handing it records.

**Evidence.**
- [target] `accounts.md:506-509` (A3): "Accounts keeps nothing across restarts. The app stores
  what it wants… and on start adds each key, selects the current one, and attaches the signers
  again." No account persistence is implied anywhere in this guide.
- [target] `publications.md:1550-1559` ("Storage and restart"): restart restores the event and
  progress needed to resume signing, acceptance, routing and unsettled sends, "rather than
  reconstructing intent from a status label"; the app-provided adapter owns encoding and
  retention.
- [target] `publications.md:1279-1286` (A8a): reopening retained publications emits each stored
  full record on the same sender before delivery resumes — which is why restored intent is visible
  to reads by the ordinary path and needs no restoration-specific read.
- [current] `crates/fava-publications/src/lib.rs:196-214`: load, emit every restored record, then
  resume each one. `:536-565`: resumption asks Accounts again; a signature that never arrived is
  simply waited for again.
- [target] `fava.md:413-420` (A18): shutdown is the single completion for the whole assembly; it
  starts each owner's own stop, waits for them, then closes Events; it does not enumerate handles,
  translate owner results, flush caches, or change durable intent. `fava.md:479-482`: Events
  closes synchronously last. `relays.md:1018-1020` (A24): admission stops at once; each relay
  closes its request state and open sends resolve with no answer rather than a synthetic refusal.
- [target] `authentication.md:670-687, 703-709`: a pending authentication decision cannot hold up
  receiving or shutdown.
- [current] `crates/fava/src/lib.rs:183-256` — the real order, worth stating because it is the
  architecture's dependency order read backwards: admission closed at call time; Publications,
  Subscriptions, each relay, Routing, Accounts stopped and awaited; the record channel drained and
  its thread joined; then Events closed, "no producer is left". The completion is a retained
  watch-channel result, so a second caller or a dropped future changes nothing.
- [target] §4's lock discipline applies here too: closure and retained-registration release
  complete before a waiter sees a close, and registration destructors run with no observation lock
  held (`crates/fava-live/src/lib.rs:313-320`).

**Artifacts.**
1. **A startup trace** — app supplies accounts/signers, cache adapter, publication store, routers
   → assembly builds owners and the drain → retained intents reload and re-emit → reads see them →
   signing/routing/sends resume by asking again.
2. **A shutdown ladder** — the actual stop order with one line of *why* per rung (why Events is
   last; why admission closes before the await; why a relay's open send resolves with no answer).
3. **A short "what fava2 does not persist" list** — accounts, signers, subscriptions, routes,
   relay connections, and (as a different kind of statement) the optional cache's contents as a
   guarantee.

---

## 9. What is settled but unbuilt, and what is genuinely undecided

Two buckets, kept apart deliberately: a reader must not mistake "nobody has written this yet" for
"nobody has decided this". The guide states these briefly and does not propose APIs for any of
them.

**Settled behavior, not yet built [gap].** These belong in the guide as present-tense design with
an explicit note that master does not do them yet:
- The ordered chain of asynchronous AUTH policies, each able to decline to answer, first decision
  winning, explicit fallback ending the chain (§6). Master has no AUTH.
- Request union/debounce before sending, coverage by already-sent requests after, and never
  replacing a sent request (§6). Explicitly not restored by the current thin request slice.
- One asynchronous app-facing signing path (§5). The behavior is settled by 2026-08-19 and the
  async-signer rulings; `accounts.md:515-527`'s unedited `Open:` label does not reopen it, and
  this guide describes no call shape.
- The app-facing surface for publication facts (§5). The behavior is settled — durable intent and
  per-destination answers, an actual signing failure distinct from waiting — and the reviewed
  implementation is unmerged; the overview names no interface.
- An operation's scope reaching reads opened inside it (§2) is settled and, for the follows
  helper, landed; the guide should not claim it is uniformly done, nor that it is uniformly
  missing.

**Genuinely undecided [undecided].** Two unresolved details that affect what this overview can
say. The guide marks them unknown rather than answering them; other areas may carry open questions
of their own, which belong to their own guides:
- Where the app-facing getter for a single relay lives, once registry/creation/lifetime sit in the
  pool crate (§6). The split itself is settled; this is the narrower placement question.
- The input batch shape at the event owner's admission edge (§3, §5): `events.md:735-737` (A2) —
  "The batch shape and non-validation errors are interface choices still to be reconciled without
  adding an admission type" — and `events.md:674-679` (A28), which keeps A2 as the live input-edge
  boundary.

Nothing else is presented here as an open question. In particular: pool ownership is settled (§6);
whether signing has one door or two is not a live product question (§5); and the scoped-handle
name is not a question this guide asks (preamble).

---

## Handoff

Guides this one hands off to, named but not covered in depth: Offline-first; Event lifecycle;
Queries and subscriptions; Live state and notifications; Scopes and request context; Routing;
Accounts and signing; Publishing and delivery; Relay connections and shared requests; Relay
authentication; Local data and persistence; Startup and shutdown; Building features from the core.

Author guidance for the prose stage: the three outline fields are planning material. Write
ordinary technical documentation — normal headings, prose, tables and diagrams; no checklist
headings, no evidence-ledger narration, no defensive storytelling, no API reference prose. Where a
role is enough, name the role; do not promise a signature, method or type to fill a gap, and do
not invent an app-facing surface (a relay getter, a hints lookup, a publications listing) merely
because an older Design table names one — state the required behavior at role level and keep
implementation status as a separate sentence.

Every evidence line above was read at the cited location by this outline's author. Re-read each
one at write time anyway: reviewers of this outline did not open every citation —
`event-store.md:121`, `product.md:1149-1156`, `live-values.md:462-481` and several source ranges
in the observation, signing and shutdown sections were taken on trust — so review approval is not
proof. If a citation does not say what this outline claims, stop and report rather than writing
around it.
