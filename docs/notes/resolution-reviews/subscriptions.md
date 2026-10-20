# Resolution review: subscriptions

Reviewer's own reading of `master` 40187b4 (`docs/specs/subscriptions.md`, code, both pads, the whole
corpus). Every master claim below was checked this turn with `git show master:` or `git grep … master`.

### fava-subscriptions A7 / not-met: `RelayReply::eose` compatibility projection

Today: `crates/fava-subscriptions/src/lib.rs:363-371` defines `RelayReply { filters, status, eose,
closed }`; line 367 documents `eose` as "Compatibility projection of `status == RelayStatus::Eosed`",
and `fold_relays` sets it as `status == RelayStatus::Eosed` (`:2634`). It is a second way to read one
fact. Readers of `reply.eose`: `lib.rs:2206` (initial reader items), `crates/fava/src/lib.rs:1770`
(test module, which starts at `:376`), `crates/fava/tests/multiplexing.rs:811`,
`crates/fava/tests/resource_demand.rs:188`, `crates/fava-router-hints/tests/routed_reads.rs:239`,
`crates/fava-subscriptions/tests/stream.rs` (613, 709, 1037, 1051, 1066, 1350, 1396),
`examples/crates/e2e-repl/src/args.rs:146`, `examples/e2e/relay-query-routing-explorer/src/main.rs:477,
496, 505`. `closed: Option<String>` is not a projection: it keeps the last CLOSED message while
another REQ on that relay is still open, which `RelayStatus::Closed(_)` cannot hold (`:2629-2632`).

His words:

> … this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`. A goal objective.

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Predecessor.

> What I want to be able to do is to say "this subscription that I wanted to execute, on what relays did it run, on whast status is it on the different relays (i.e. in some relays it might be in EOSE, on some relays it might be waiting for the relay to come online, etc)

2026-09-14 15:23, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. At subscription level, EOSE is
one of the per-relay statuses. This is what keeps `status` and drops the bool. His 2026-09-10 18:52
"that's not a state, that's a flag on the query" is about a REQ in the relay crate (Relays A29), not
this per-relay subscription view.

Verdict: SETTLED (the bool goes; `status` stays; `closed` stays).

Work: code, S. Delete `RelayReply::eose` and its assignment; `lib.rs:2206` reads
`reply.status == RelayStatus::Eosed`; move the test, e2e-repl and explorer readers to `status`
(the e2e-repl check becomes `matches!(reply.status, RelayStatus::Eosed | RelayStatus::Closed(_))`).
Low risk, compile-driven. Nothing depends on it. Plain change, no OpenSpec needed.

### fava-subscriptions A6: is EOSE a state or a flag (subscription view)

Today: `RelayStatus` is `WaitingRelay | Asked | Eosed | Closed(String)`
(`crates/fava-subscriptions/src/lib.rs:344-353`), plus the aggregate `Results::eose` (`:379`,
derived in `whole_subscription_eose`, `:2306-2314`).

His words: the 2026-09-14 15:23 quote above ("in some relays it might be in EOSE, on some relays it
might be waiting for the relay to come online"), and:

> I should be able to do stuff like sub.relays[0].status (eosed) or sub.relays[0].filter (to see what was the filter that executed in that relay like kinds:[0], authors:[alice]), or be able to have a way to show if sub.relays[0].eosed === true

2026-09-14 19:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. "Directionally"; both spellings
of the same thing, so one is enough.

Verdict: SETTLED for this area: the per-relay status carries EOSE. Whether the relay crate's
`ReqState` keeps `Eosed` as a state is Relays A29 and does not change this view.

Work: spec, S: close A6's pointer to Relays A29 for the subscription view. Code: covered by the item
above.

### fava-subscriptions A25 / not-met: one scope reaches the queries nested inside a read

Today: protocol helpers take `&Fava` and open their reads under the shared defaults:
`fava_follows::follow_lists` and `follows` (`crates/fava-follows/src/lib.rs:12-29`, calling
`fava.subscribe`), `fava-simple-groups` (`crates/fava-simple-groups/src/lib.rs:228, 266, 288`).
`Fava::subscribe` is `self.default_handle().subscribe(..)` (`crates/fava/src/lib.rs:271`), so a
`fava.scoped(..)` handle can never reach them: they cannot even accept a `FavaHandle`.

His words:

> fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for.

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. The same message's "if it's
better to introduce the fava.scoped thing in a followup we can do that later; whatever is simpler"
is about introducing `fava.scoped` at all, which has since landed. Searched the corpus after
2026-09-10 for "nested", "inner quer", "inside the subscribe", "follows_for", "applies to",
"inherit", "propagat": nothing reverses it.

> Like the way I imagine this is that if I do fava.publish() (i.e. no .scoped()) then publish literally takes a FavaHandle with the default values, but .pbulish, sign, query, subscribe, etc, etc don't need to think about whether .scoped() or non-scoped() was used -- it's the same thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> if I'm asking for something that demands complexity somewhere else or something like that dont just blindly make things happen, maybe I ask for some sugary DSL that adds a ton of compleixty somewhere else, if I don't know about the tradeoff then I can't assess whether things are worth the trouble.

2026-09-10 11:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: OPEN on the mechanism only; the requirement itself is SETTLED. The two ways to meet it
differ in cost, and his literal pseudocode passes no handle to the inner call.

Question: When a read is scoped, should the scope reach the inner follow-list read only when the app
hands that same scoped handle to the helper, or on its own with nothing passed?

```rust
// A (small): the app passes the same handle to the inner helper.
let bob_view = fava.scoped(Scope::new().account(bob).on_relays([relay1, relay2]))?;
let feed = bob_view.subscribe(
    LiveFilter::from(Filter::new().kind(Kind::Metadata))
        .authors(fava_follows::follows(&bob_view, [bob])?),
)?;

// B (large): nothing is passed; the outer subscribe opens the inner read under its own scope.
let feed = fava.scoped(scope)?.subscribe(
    LiveFilter::from(Filter::new().kind(Kind::Metadata))
        .authors(fava_follows::follows_of([bob])),   // a description, opened later
)?;
```

B needs inner reads to be unopened descriptions that the outer read opens and maps, which reworks
`LiveFilter`, `flat_map` and every protocol helper. A changes only the helpers' parameter
(`&Fava` to the handle) and is what "takes a FavaHandle with the default values" already implies.

Recommendation: A. Protocol helpers take a `&FavaHandle<P>`; plain `Fava` calls give them its default
handle. Work: code, M (fava-follows, fava-simple-groups, their callers in e2e apps and tests; spec
fava-scope A13 and Protocols A3 updated with it). Depends on nothing. Plain change is enough. B only if he
wants zero handle-passing.

### fava-subscriptions not-met: an exclusive scope also shows the app's own events ("3 y")

Today: `FavaHandle::subscription_options` passes `sources: relay_sources(exclusive_relays)`
(`crates/fava/src/lib.rs:360-370`), and `relay_sources` builds only `Source::Relay(url)`
(`:372-374`). The level admits a record only if one of its sources is in that set
(`crates/fava-subscriptions/src/lib.rs:823-828`, and `:1885-1890` for ephemeral), so a queued
publication, whose only source is `Source::Local` (`:436`), is hidden under `exclusive_relays` until a
listed relay accepts it.

His words:

> 3 y

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent's 16:56
question was "3. Exclusive scopes also show your own events? Yes." (read in the raw session).

> there is no "pending_projection", there is no "shiould this publication be shown" -- that's always a YES!

2026-09-19 07:25, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Later and unconditional; it
supersedes his 2026-09-07 10:09 "if it's easy" idea to show it only when the publication targets a
listed relay.

Verdict: SETTLED.

Work: code, S. `relay_sources` adds `Source::Local` to the admitted set (it also reaches the store
query through the same `sources`, so both paths agree). One test: an exclusive `watch` shows a queued
note before any relay has it. Update fava-scope A6 and this spec's Design paragraph. Plain change. Risk:
events the app accepted with `Fava::accept` (also `Source::Local`) now show too, which is what "your
own events" means.

### fava-subscriptions A19 / not-met: remove NIP-50 search

Today: the 2026-09-23 change `remove-nip50-search` deleted relay search, search provenance and the
SQLite table, and chose to set `filter.search = None` wherever fava takes a filter:
`crates/fava-subscriptions/src/lib.rs:1180`, `crates/fava-events/src/lib.rs:292, 712, 780, 796`,
`crates/fava-relay/src/wire.rs:84`. Left over: the event-store conformance suite still asserts that a
store matches `search` (`crates/fava-event-store/tests/conformance.rs:641, 650, 763, 833, 1178-1179`,
test `filters_time_limits_distinct_ties_and_search`), and the store benchmark runs a
"search limit 20" filter (`crates/fava-event-store/tests/bench.rs:154-221, 317-318`). The stores match
it because they call `nostr`'s `Filter::match_event` (`crates/fava-event-store-sqlite/src/lib.rs:1199`);
searching the store crates' `src` for `search` finds nothing of their own.

His words:

> completely remove from everything anything related to nip-50 search; it's too early to support that

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`.

Verdict: SETTLED.

Work: delete, S. Remove the search cases from `conformance.rs` (rename the test to drop "_and_search")
and the search entry and word-picking from `bench.rs`. Keep the stripping: `nostr::Filter` has the
field and cannot lose it. Plain change. Event-store owns the files; Event store A21 is the same item,
so do it once.

### fava-subscriptions A17 (Open): the placeholder signature

Today: an unsigned publication is a `nostr::Event` with `Signature::from_byte_array([0; 64])`
(`crates/fava-publications/src/lib.rs:96-109`, `placeholder_event`), and `has_zero_signature` tells
the two apart inside fava-publications (`:96-98, 1344, 1355, 1963`). `nostr::Event::sig` is a fixed 64-byte
`Signature`; it has no empty or null value.

His words:

> I'm very confident this is something you told me you had already done somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or something like that or even explicitly "signature-pending")

2026-08-12 10:17, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. Predecessor, where events
crossed an FFI as JSON and a string field could be empty.

> the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field you fucking motherfcuker, stop inventing bullshit that's not needed! its a fucking event!!!!!

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

Verdict: RULE-DECIDED. The later and firmer rule is "it's an `Event`, invent nothing". The only
`Event` fava2 has is `nostr::Event`, whose empty signature is 64 zero bytes; a null or
"signature-pending" signature needs a second event type or an `Option<Signature>` wrapper, which is
exactly what he forbade. The 2026-08-12 wish was for a JSON surface fava2 does not have.

Work: spec, S: drop "Open" from A17 (and fava-publications A4, fava-accounts A20): the empty signature is 64
zero bytes. No code.

The rest of A17 (retained publications reach the level by fava-subscriptions reading fava-publications, where
his 2026-09-15 11:27 words had fava-publications call `Events::accept`) is fava-events A19; see Simplify below.

### pad: load-older (pending 8)

Today: no read has an older-page operation (`git grep -n -i -E 'load_older|load older|older_page|page'
master -- crates/fava-subscriptions/src crates/fava/src` finds nothing; `limit` in the same file hits
`filters_without_limits`, `crates/fava-subscriptions/src/lib.rs:470`).

His words:

> 3. pagination => out of scope

2026-09-07 10:12, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> REQ-HIST-001: not important; we don't need to concern ourselves with any guarantee -- if the app wants more backfill they can send queries themselves

2026-08-19 19:10, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Predecessor. Corpus search for
"paginat", "load older", "older events", "scroll", "backfill" found nothing later.

Verdict: SETTLED (not built; an app opens a read with `until`).

Work: doc, S: delete pad pending item 8. A26 already says this.

### pad: finding-relays signal (pending 5)

Today: `Results::eose` is `!routing_pending && every relay is Eosed or Closed`
(`crates/fava-subscriptions/src/lib.rs:2306-2314`), and `routing_pending` means only "the held demand
is for an older request number" (`:2042, 2173`). `RouteState` has only `id`, `revision`,
`destinations` (`crates/fava-routing/src/lib.rs:210-225`): nothing says a router is still looking up.
The outbox router starts a 10002 lookup per author (`crates/fava-router-outbox/src/lib.rs:100-171`)
and gives no destination for that author until it lands. So a routed read of an author whose relay
list is still being fetched shows no relays and `eose == true` (an empty relay set is vacuously all
Eosed): "done, nothing found" while nothing was asked.

His words:

> 7. I really dislike the Loading/Ready/Incomplete states; we should just report outcomes, not interpret them / label them.

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> the one thing I didn't see spelled out is that any subscribers, and routers benefit from it, need to know when a relay sent EOSE so can know "there's no 10002 for pubkey 1"

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`.

Verdict: RULE-DECIDED. "A router has not answered yet" is an outcome, not a label, and an EOSE flag
that reads true before anything was asked is wrong output, not a design choice; nobody needs asking
whether "done" may be reported while routers are still looking. No new app-facing field: the
aggregate `eose` stays false while a router still owes an answer.

Work: code, M. fava-routing exposes, per route, that a router's answer is still pending (the outbox sets
it while a lookup it started for that route is open); `fava-subscriptions` folds it into
`routing_pending`. The same fact is what fava-publications' routed "done for now" (pad pending 1c, fava-routing
A22) needs, so build it once in `fava-routing` and hand it to the fava-routing reviewer. Plain change
unless the router trait change is large.

### pad: `Match::sources()` (pending 6)

Today: there is no `Match` type (`git grep -n -E '(struct|enum|type) Match( |<|;|\{)' master --
crates examples` returns nothing, while the same pattern with `EventRecord` hits
`crates/fava-event-model/src/lib.rs:76`). Every read returns `EventRecord`, and
`EventRecord::sources()` (`:101`) gives every source that contributed the event, relays included.

His words:

> any REQ needs to be able to explain from which relays we receie different things

2026-07-29 11:10, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Predecessor.

Verdict: NOT-A-THING. The pad item names a type from before `one-event-level`; the capability is on
`EventRecord`.

Work: doc, S: delete pad pending item 6.

### pad: live-wait-for and the wait-with-timeout helpers (pending 14; notes-dx)

Today: `fava-live` has `snapshot`, `changed`, `map`, `zip`, `all`
(`crates/fava-live/src/lib.rs:213, 440`; `derived.rs:183, 192, 209`) and no `wait_for`. E2E apps
hand-write wait loops: 16 `fn wait_*` in seven apps under `examples/e2e/` (six in
`simple-groups/main.rs`, 221-384). The notes-dx pad proposes `Live::wait_for(timeout, predicate)` and
`Publication::wait_terminal(timeout)`.

His words:

> and this sub.eosed().changed().await thing is signal based thing? it just looks so insanely boilerplaty, I mean, coming from svelte and shit like that.... is this how normal rust libraries do reactivity?

2026-09-15 09:55, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> no, we can keep the combinators thing out

2026-09-15 09:57, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. His answer to the agent's offer
of `wait_until`, `wait_true()`, `stream()` and the `eosed()`/`relays()` accessors as "a small follow-up
change".

Verdict: SETTLED (not in the library now). A timeout inside the library is also safety machinery he
did not ask for.

Work: doc, S: delete pad pending 14 and the notes-dx "Fix" proposal, or mark it declined 2026-09-15.
Optional and the agent's call: fold the e2e apps' identical loops into one helper in
`examples/crates/e2e-support` (app code, not library API).

### pad 16 fragment: "`count` is not reachable via `fava`"

Today: `Fava::count` (`crates/fava/src/lib.rs:265`) and `FavaHandle::count` (`:345`) exist and run
through `Subscriptions::count` (`crates/fava-subscriptions/src/lib.rs:1138`).

Verdict: NOT-A-THING (stale line).

Work: doc, S: drop that clause from pad pending 16.

### fava-subscriptions A29: authentication as a relay status

Owned by Authentication A18. Not reviewed here.

## Simplify / cohesion

- Test-only doors on `Subscriptions`: `subscribe(request)` and `watch(request)` without options
  (`crates/fava-subscriptions/src/lib.rs:1113, 1148`) are called only from tests (`lib.rs` test module
  from `:2923`, `tests/stream.rs:281, 833`); `Fava` uses only `subscribe_with`/`watch_with` (via
  `FavaHandle`, `crates/fava/src/lib.rs:350-357`). Rule:

> Request::from shouldn’t be kept because of a fucking test! /cohesive ! /simplify

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

  Work: delete the two, rename `*_with` to `subscribe`/`watch`. S.
- `SubscribeOptions` re-spells the resolved scope (`relay_work`, `on_relays`, `routing`,
  `include_history`, `sources`, `account`; `lib.rs:142-149`) though `fava-scope` already has
  `ResolvedScope` (`crates/fava-scope/src/lib.rs:128`); `FavaHandle::subscription_options` copies one
  into the other (`crates/fava/src/lib.rs:360-370`), and `include_history` is the scope's `cache`
  under a second name. fava-publications does the same with `PublishOptions`
  (`crates/fava-publications/src/lib.rs:560`). His words:

> fava-subscribe should literally just receive the damn favahandler, I dont know why you want to remove it.

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

  Work: `Subscriptions` takes `&ResolvedScope`; `exclusive_relays` to sources (with `Local`, above)
  is computed in one place. M; shared with the fava-scope and fava-publications reviewers.
- Two error types for one level: `subscribe`/`watch` return `SubscribeError::Store(String)`, a
  stringified `EventStoreError`, while `query`/`count` return `EventStoreError`
  (`lib.rs:396-408, 1118-1147`). One error type (keep `EventStoreError`, or one enum) is simpler. S.
  Rule: one way of querying (2026-08-19 21:01 above).
- `#[doc(hidden)] pub fn begin_sync_hold_measurement` / `end_sync_hold_measurement` (`lib.rs:37-50`)
  are public only for one benchmark in `crates/fava/tests/multiplexing.rs:2290-2308`. "No API kept for
  tests": move the probe behind `cfg(test)` in-crate or drop the assertion. S.
- Search stripping is repeated: `Subscriptions::open` strips (`lib.rs:1180`) and then opens the level
  with `Events::watch_with_options` (`:1206`), which strips again (`crates/fava-events/src/lib.rs:712`),
  as do `Watch::refilter` (`:292`), `Events::query` (`:780`) and `count` (`:796`). `Events::watch`,
  `query` and `count` have no non-test caller (`crates/fava/src/lib.rs:1275` is in its test module;
  the rest are `fava-events` tests and README). Keep one strip per public entry that apps reach
  (`Subscriptions::open`, the relay wire at `crates/fava-relay/src/wire.rs:84`); the rest go with the
  fava-events reviewer's test-only doors. S, after that item.
- Retained publications reach the level through a second input (`PublicationEvents`,
  `lib.rs:421-441`) beside the fava-events watch, while his 2026-09-15 11:27 words had fava-publications hand
  each new publication to `Events::accept`. Owned by fava-events A19; noted here because removing it would
  make the level one input.

## Summary

SETTLED 6 (RelayReply::eose; EOSE as a per-relay status; exclusive shows own events; NIP-50
leftovers; load-older; live-wait-for). RULE-DECIDED 2 (placeholder signature; finding-relays).
OPEN 1 (how the scope reaches nested reads: mechanism only). NOT-A-THING 2 (Match sources; `count`
not reachable). Deferred to other areas: A29 (Authentication), the publication input path (fava-events).

Order, smallest first, dependencies noted:
1. Doc-only: delete pad items 6, 8, 14 and the pad-16 clause; reword item 5 as the routing hand-off
   (item 8 below); A17 and A6 spec updates.
2. Delete `RelayReply::eose` (S).
3. Exclusive scope admits `Source::Local` (S).
4. NIP-50 conformance/bench leftovers (S, with Event store A21).
5. Test-only `Subscriptions::subscribe`/`watch`, sync-hold probe, one error type (S each).
6. `Subscriptions` takes the resolved scope (M; with fava-scope/fava-publications).
7. Protocol helpers take the handle, if he picks A (M; after 6 so the handle's scope flows through
   one type).
8. Router-pending fact in routing, folded into `Results::eose` (M; shared with fava-publications' routed
   "done for now").
