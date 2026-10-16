# Architecture overview — verified research

Research backing `docs/internals/architecture-overview.md` and its outline
(`architecture-overview.md` in this directory). Not part of either published document; kept here so
the citation trail and status-labeling work already done isn't lost.

## How evidence is labeled

The user's own words govern, and where they changed, the latest dated statement governs. A spec
`## Design` heading is not evidence that the paragraph under it is current or approved: several
areas carry later Assumptions that supersede earlier text without the heading structure saying so,
and several `Open:` labels were simply never edited after the user ruled. Source code proves what
the current implementation does; it is never, by itself, authority that the current shape is
final. Each evidence line below is labeled:

- **[target]** — settled finished design: the user's words, or a dated decision later than
  anything it contradicts.
- **[current]** — what master does today, cited as evidence of a mechanism and of the shape of the
  problem, not as the final answer.
- **[gap]** — behavior is settled target; master does not do it yet.

**Naming.** The per-operation value carrying a resolved scope is called the *scoped handle* in the
guide. The user chose `FavaHandle` (`scope.md:394-398`, 2026-09-14); master writes `Scoped`
(`crates/fava/src/lib.rs:278`). The guide uses neither spelling as a target-API commitment.

## 1. How fava2 is assembled

- [target] `product.md:770` (2026-09-04 11:32, dated at `product.md:776`): "no single part of Fava
  can grow out of scope and derail things… if a publish fails because of X that should be of no
  concern to publish()… when eventX becomes publishable to relay1 then things proceed
  automatically." Also quoted at `fava.md:85` and `publications.md:606`.
- [target] `product.md:745` (2026-09-03): `fava` as a crate is "an absolute terrible place to put
  all ownership; it will grow into owning everything."
- [target] `boundaries.md:22-64` ("One owner per fact"); `boundaries.md:54` (2026-10-10):
  "Validating and checking things about an event happens ONLY at the edges."
- [target] `boundaries.md:244-264` ("The entry point and the core know no protocol"), with the
  user's reactions: "so 'fava' learns what 'follow' means?" (`:258`); "fava shouldn't know simple
  groups crate exists" (`:262`).
- [target] `fava.md:424-427`: fava "depends on no router crate and no protocol crate";
  `fava.md:458-460`: a reading router "receives `&Fava` and uses the same scoped subscriptions as
  an app… there is no assembly wrapper around that consumer path"; `routing.md:865-869`: a router
  "uses existing public owners, with no router-only lookup interface."
- [current] `crates/fava/src/lib.rs:52-127` — the actual assembly.
- [current] real dependency graph from each crate's `[dependencies]`: `fava-live`,
  `fava-event-model`, `fava-scope` depend on no other fava crate; `fava-events` depends on
  event-model, event-store, live — not relay or publications; `fava-relay` on event-model and live
  only; `fava-subscriptions` on events, relay, routing, scope, live; `fava-publications` on
  accounts, event-model, relay, routing, scope; `fava` on all of those; `fava-follows` and
  `fava-router-outbox` on `fava`.
- [current, do not treat as target] `boundaries.md:1166-1188` lists `fava-relay-pools`,
  `fava-router-app`, `fava-router-hints`, `fava-simple-groups` — none exist under `crates/` today —
  and still gives `fava-subscriptions` a dependency on publications, which master dropped.

## 2. Scope and the scoped handle

- [target] `scope.md:721-731` (2026-09-10 08:57): one scope applied to a subscribe "applies to the
  two fava.queries inside the subscribe." Marked Firm; supersedes the 2026-09-07 agreement that
  nested queries keep their own scopes.
- [target] `product.md:956` (2026-09-19): "there is no special path for watch/query/count....
  everything is the same! exceptions are ALWAYS a tell that you are overcomplicating things."
- [target] `scope.md:400-410` (2026-09-15 07:36): `watch` having its own code path "is a bug"; it
  "should literally just be syntactic sugar that just sets the scope to not demand anything from
  relays." (This is why the guide names no `watch` operation — not even to describe it as absent.)
- [target] `scope.md:870-878`: one handle, `scoped` the only way to vary context — no
  `with_account`, `only`, `via`, `no_relays`; a publication input carries only the event.
- [target] `scope.md:757-772` (A6, A9, A10, with 2026-09-30/2026-10-07 corrections): field
  semantics, including that an exclusive set is the whole network work set and suppresses routers,
  and that read demand and read admission are deliberately different sets.
- [current] `crates/fava-scope/src/lib.rs` — `Scope` over `ResolvedScope`; `work_relays()`,
  `uses_routers()`, `admitted_relays()` derived from it.
- [current] `crates/fava/src/lib.rs:145-180, 285-308` — `apply`/`scoped`/`default`.
- [target behavior, landed] `crates/fava-follows/src/lib.rs:16`:
  `follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>)` opens its own subscription on the
  caller's handle. `scope.md:807-809` (A13) treats this as unchosen; it has since landed for
  follows. Requirement covers a helper opening a read inside the operation — not rebinding an
  independently created `Live` value handed in as input.

## 3. The read

- [target] `boundaries.md:38-40` ("sig verification MUST ONLY HAPPEN ONCE! ONLY AT EVENT INGEST");
  `boundaries.md:50-62` (2026-10-10): a second check elsewhere is a second owner; "observers do not
  validate events."
- [target] `EXPLICIT_REQUIREMENTS.md:848-858`: queued publications read through the ordinary read;
  a separate reader "creates a second path"; pending publications behave "exactly like a relay"
  (2026-07-26), restated 2026-09-19 as "everything is the same."
- [target/current] `events.md:844-859`: `update` takes direct full records, `add_source` adds
  read-only sources, `query`/`count`/`observe` use one combined selection; sources select then
  *support* selected names with bodies/relay facts/deletions/newest coordinate versions. Also
  `events.md:709-734` (A33-A35, 2026-10-14): one cache snapshot per caller, a failed cache read
  being an empty snapshot, the admission rule, expiry keeping deletion/newest facts.
- [do not cite as current] `events.md:869` onward ("Superseded one-store implementation") and its
  per-kind "Accepting events"/"Watches" subsections — `A28` (`events.md:674-679`) names exactly
  what it replaces: "the removed one-store `accept` and `Watch` design." Not heading-marked, so a
  reader must be told explicitly if ever quoted.
- [current] `crates/fava-event-model/src/lib.rs:25` (`sig: Option<Signature>`), `:281-291` (test
  fixing the unsigned→signed behavior), `:18-26`, `:77-99` (`EventRecord`), `:100-105` (`Source`),
  `:123-156` (`deletes`/`supersedes`/`expired`).
- [current] `crates/fava-events/src/lib.rs:156-189` (`update`), `:191-258` (`select`), `:263-279`
  (`count`), `fn admitted`.
- [current] `crates/fava-event-store/src/lib.rs:25-33` (`EventCache` boundary), `:41-47` +
  `:135-180` (failure handling).
- [target] `fava.md:393-400` (A16, 2026-10-14): cache is `Option`; `cache: false` never suppresses
  automatic writes (`events.md:699-700`, A31); it removes only that caller's cache snapshot
  (`events.md:717-722`, A33).
- [target] `subscriptions.md:1039-1058` + `relays.md:883-888`: Subscriptions owns demand, progress,
  lifetime, not matching; EOSE is one REQ's progress, never global completion or publication proof.

## 4. State observation

- [target] `live-values.md:433-470`: one current immutable value per producer; a wake carries
  nothing; several changes before a read give one wake; no waiting combinators added on top of
  snapshot-and-wake.
- [target] `live-values.md:462-481`: derived values (`map`, `zip`, `all`, `fixed`, `derived`); a
  derived read re-checks no input moved.
- [target] `product.md:1152` ("Nothing polls. Owners wake dependants"); "favour signals over
  cross-domain knowledge" (`product.md:623`, also `live-values.md:137`, `misc.md:1058`).
- [current] `crates/fava-live/src/lib.rs:270-310` (`replace`/`Notification`), `:154-162` (no
  observation lock held while a waker or destructor runs), `:313-320` (closure/registration
  release ordering), `:613-626` (`retain_registration`).
- [current] `crates/fava-subscriptions/src/lib.rs:455-476` (`records()`/`demands()` retain
  registration); `:19-40` (fixed filters vs. one live filter value — a live request changes the
  existing observation rather than opening a second read).
- [target behavior, name unproven] the reactive-input capability is firm (`subscriptions.md:1005-
  1021`); the `LiveFilter` type name in that spec sample is implementation text, not a proven final
  spelling.
- [current] ephemeral occurrence queue: `events.md:681-688` (A29, queue sentence at `:685-686`);
  `crates/fava-events/src/lib.rs:165-168`.

## 5. Publishing

- [target] `publications.md:927` (2026-09-15 11:43): "the pre-signature value MUST be called
  Event… stop inventing bullshit that's not needed"; signed delivery arrives "in the exact same
  fucking way that a replaceable event arrives." `publications.md:923`: Publications sends the new
  publication to the event owner "even before its fucking signature arrives."
  `EXPLICIT_REQUIREMENTS.md:793, 866-869` carry the same ruling. The agent-attribution note at
  `publications.md:929-931` ("Events stores only the verified signed copy; the unsigned event
  reaches reads through Subscriptions") is **stale** — not current-master fact — superseded by the
  one-sink/`Events::update` mechanism actually in master; `Subscriptions` no longer depends on
  `Publications` at all.
- [target] `publications.md:945` / `product.md:956` (2026-09-19): no "should this be shown"
  question; signed or not is the same code.
- [target] `EXPLICIT_REQUIREMENTS.md:225` (2026-08-19): "Signing goes through one door"; `:226`
  (2026-08-12, 2026-09-03): signers are async, can take real time, can be temporarily unavailable;
  `:229-233`: an account whose signer is unreachable is still known. `accounts.md:515-527` (A6)
  carries an unedited `Open:` label about two signing calls; the 2026-08-19 ruling settles it
  regardless.
- [target] `accounts.md:491-498` (2026-10-14): "return the signature string, exclusively…
  it doesn't need to compare anything!" `accounts.md:530-536` (A8), `publications.md:1274-1278`
  (A7): payload id fixed once, signature attached, never re-verified downstream.
- [target] `publications.md:1346-1350` (A16) / `scope.md:877-878`: the event input carries only
  the event; relays and account come from scope.
- [target] `publications.md:1287-1300` (A9-A11): a publication owns destinations and each
  destination's factual answer; a destination with no answer stays unanswered; local give-up is not
  an answer; the first factual answer settles a destination.
- [target] `publications.md:1293-1297` (A10): destinations only grow; a destination is sent to once
  the event is signed and that destination is committed. A10 phrases readiness as "accepted" — the
  guide instead says plainly that a relay is written to once the event is signed
  (`crates/fava-publications/src/lib.rs:383-470`).
- [target] `publications.md:1279-1286` (A8, A8a, 2026-10-14): Publications emits on the
  assembly-provided sender on admission, on each change, and again on reopening; "neither calls
  Events nor becomes an Events source."
- [current, corrects a prior outline revision] one sink, two producers: `crates/fava/src/lib.rs:
  58-64` builds one `RecordSink`; `:106-123` drains it into `Events::update`; `:272` hands the same
  sink to `Relay::new`; `:101-106` hands it to Publications. `relays.md:953-956` (A12) and
  `events.md:804-806` (A18) describe `Events::accept(events, Source::Relay(url))`, which no longer
  exists; `relays.md:883-888` (A37, 2026-10-14) replaces it.
- [current] `crates/fava-relay/src/relay.rs:865`: admits an inbound event only when
  `event.verify()` succeeds, then emits — the one check, at the one edge.
- [current] `crates/fava-publications/src/lib.rs:218-255` (accept), `:323-342` (re-save/re-emit on
  change), `:536-565` (`signed_event`: ask Accounts, wait with no timeout), `:383-470` (`deliver`:
  routing and signing concurrent).
- [target] waiting is not failing, failing is still failing: no signer, or signer unavailable, means
  the publication waits with no timeout (`crates/fava-publications/src/lib.rs:536-565`;
  `EXPLICIT_REQUIREMENTS.md:229-233`). A signing attempt that returns an error — including an
  unreachable remote signer — *is* an observable signing failure (`publications.md:1274-1278`, A7),
  distinct from a relay refusal or a stop/cancellation. A returned signing error is a
  runtime-observable fact, not a durable terminal transition, and is never written into a
  destination's answer slot (`publications.md:1298-1300`, A11). `PublicationError::Signing` is not
  the final surface; no automatic retry semantics are promised either way.
- [target, surface deliberately unnamed] the reviewed direction for exposing publication facts as
  an app-observable signing-failure fact exists but is unmerged. The facts themselves (durable
  intent, distinct per-destination answers, signing failure as its own fact) are settled; only the
  exact interface is open (tracked in §9 of the guide).

## 6. Routing, connections, authentication

- [target] `relays.md:793-795` (2026-09-15 11:27): "each relay (`fava-relay`) is in charge of
  managing its demands"; `relays.md:812-815` (2026-09-15 13:23): "relay pool should be a separate
  concern… `fava-relay::RelayPool` shouldn't exist"; `relays.md:817-819` (2026-09-15 14:40): NIP-11
  belongs to an individual relay, not a pool; `relays.md:826` (2026-09-18): separate connections per
  `(relay URL, required account)`. The registry living inside `fava` today
  (`crates/fava/src/lib.rs:33, 262-275`) is misplaced implementation, not authority.
- [target] `relays.md:890-902` (A1, A2): the registry "never connects or disconnects anything and
  receives no demand"; the last holder dropping closes a connection. No per-event-author sockets —
  identity is exactly URL plus required account (`authentication.md:689-695`).
- [target] `routing.md:841-849`: routed only when relay work is enabled and no exclusive set is
  supplied. `routing.md:875-877, 898-900, 906`: a router answers at once from memory, a new route
  already holds every relay known from memory, later wakes grow it, an unfinished update is usable.
  `routing.md:919-926`: target built-in router table. "no network, no disk, no waiting" is
  [current] — the contract comment at `crates/fava-routing/src/lib.rs:125`, not spec text.
- [current] `crates/fava-routing/src/lib.rs:103-134` (`Router`/`RouterWork` contract), `:474-540`
  (install/route/shutdown); `crates/fava-subscriptions/src/lib.rs:215-263` (route refresh);
  `crates/fava-publications/src/lib.rs:383-410` (route and send concurrently). Two routers ship
  today: `fava-router-outbox`, `fava-router-fallback`.
- [current, cleanest proof of §1's direction] `crates/fava-router-outbox/src/lib.rs:38-60`:
  `Outbox::new` built entirely from ordinary scoped subscriptions; its own doc comment: "neither
  subscription can invoke routing," keeping the composition acyclic.
- [current] `crates/fava-relay/src/relay.rs:239-381`: one `Relay` owns transport, REQ demands and
  progress, sends, NIP-11, connected state; depends only on event-model and live.
- [target] `relays.md:883-888` (A37): a retained request is real demand, exposes one live progress
  value, dropping the handle releases it, EOSE moves progress without releasing or completing it.
  [gap] the same assumption states "sharing, covering and batching are deliberately not restored
  here" — the settled target (union/debounce before sending, coverage by already-sent requests,
  never replacing a sent request) is the user's repeated rule in `relays.md`'s Requested section.
- [target] `authentication.md:744-747` ("Requested, not met by master"): chain of policies, first
  decision wins, explicit fallback (2026-09-03, 2026-09-07). [gap] master has no AUTH at all —
  `crates/fava-relay/src/wire.rs:8-41` has no AUTH frame variant; `grep -rn
  'AuthenticationPolicy\|AuthenticationDecision\|auth_policy' crates/` and `grep -rni auth
  crates/fava-relay/src crates/fava/src` both return nothing.
- [target] `authentication.md:649-652` (A19), `:670-687`: AUTH handled inside the connection that
  received it; a policy that asks a person completes when they answer; nothing polls; the
  connection keeps reading/writing meanwhile. `authentication.md:703-715`: no deadline, no visible
  auth-status value.
- [target] `authentication.md:691-694`: a connection authenticates as the account its identity
  requires. `relays.md:826` settles identity as exactly `(URL, required account)`;
  `authentication.md:696-701`'s per-author send connections contradict that and are not carried
  forward.

## 7. Offline-first

- [target] `product.md:749-755` (2026-09-03): publishing a kind:1 offline makes the event
  "immediately visible (as unsigned if the signer is not yet available because we're offline) in
  observers that have filters matching the new event. Once we go online the publishing continues."
- [target] `product.md:270-274` (and `event-store.md:121`): offline-first is required; "faulty disk
  protection" is explicitly not a requirement.
- [target] `product.md:1154-1156` ("Local-first"): visible at once; delivery continues as signing,
  routing, relays allow.
- [target] `product.md:770` (2026-09-04 11:32), read as mechanism: publish holds only its own
  intent; progress happens when the blocking condition changes.
- [target] visibility limit: `scope.md:757-762` (A6, with 2026-09-30/2026-10-07 corrections): an
  exclusive read admits a record whose actual source or intended destination is a listed relay;
  bare local acceptance has no matching intent. `publications.md:1502-1504` concurs.
- [target] confirmation limit: `product.md:1149-1151` ("Say what is"). Confirmation needs an actual
  relay fact — `OK` true or an observed event; a refusal is a fact that isn't success
  (`publications.md:1287-1300`; `relays.md:969-971`, A16).
- [target/current] local-history limit: cache is optional (`fava.md:393-400`); within a running
  process writes are queued and not dropped (`crates/fava-event-store/src/lib.rs:62-95, 160-180`);
  a physical failure stays at the cache owner as a counter (`:135-159`; `events.md:861-867`). Not a
  claim about crash survival, and not the durable publication store, whose write failure is reported
  at acceptance (`publications.md:1351-1360`).

## 8. Startup, restore, shutdown

- [target] `accounts.md:506-509` (A3): "Accounts keeps nothing across restarts."
- [target] `publications.md:1550-1559`: restart restores the event and progress needed to resume
  signing/acceptance/routing/sends, "rather than reconstructing intent from a status label."
- [target] `publications.md:1279-1286` (A8a): reopening retained publications emits each stored
  record on the same sender before delivery resumes.
- [current] `crates/fava-publications/src/lib.rs:196-214` (load/emit/resume), `:536-565`
  (resumption re-asks Accounts).
- [target] `fava.md:413-420` (A18): shutdown is the single completion for the whole assembly;
  `fava.md:479-482`: Events closes synchronously last. `relays.md:1018-1020` (A24): admission stops
  at once; open sends resolve with no answer, not a synthetic refusal.
- [target] `authentication.md:670-687, 703-709`: a pending AUTH decision cannot hold up receiving or
  shutdown.
- [current] `crates/fava/src/lib.rs:183-256`: the real stop order — admission closed at call time;
  Publications, Subscriptions, each relay, Routing, Accounts stopped and awaited; the record channel
  drained and its thread joined; then Events closed.

## Handoff notes

Every evidence line above was read at the cited location when this research was compiled. Re-read
each one again before relying on it for further writing: `event-store.md:121`,
`product.md:1149-1156`, `live-values.md:462-481`, and several source ranges in the observation,
signing, and shutdown sections were taken on trust by reviewers rather than independently
re-verified — review approval of the outline that preceded this split is not proof the citations
still say what's claimed here.
