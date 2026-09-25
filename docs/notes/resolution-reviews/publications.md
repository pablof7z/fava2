# Resolution review: publications

Master `40187b4`. Code facts from `git show master:<path>` / `git grep ... master` run this turn; `lib.rs` below
means `crates/fava-publications/src/lib.rs` unless named otherwise.

### publications N1 (A13) Routed publication is not done until its routers have finished

Today: `PublicationState::is_terminal()` returns false for any routed, unstopped publication (`lib.rs:681-697`,
first branch `if self.routing && !self.stopped { return false; }`). Routers report no "finished": `RouterWork` has
only `routes` and `changes` (`crates/fava-routing/src/lib.rs:155-164`); `RouteState` holds id, revision,
destinations only (`:210-225`). Absence: `git grep -n -E "finding_relays|fn finished|lookup_pending|is_settled" master -- crates/fava-routing crates/fava-router-outbox crates/fava-publications crates/fava-subscriptions` → no hit; the same
command's `fn routes\(` alternative hits `fava-routing/src/lib.rs:158` and `fava-router-outbox/src/lib.rs:364`.

His words:

> 2. yes, we don't say "its done publishing" until we have a finished result from the routers, for example, in the case of outbox router it would be once we have an EOSE for the 10002 of the people we wanted to deliver to

2026-09-07 10:32, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Answering the agent's point that an
automatically discovered single relay must not finish a publication early.

> to be clear, publications doesn't name ANY router, it just says that it needs routes for the event, it doesn't know, but there could be 3 or 5 or 1 routers sending it results. publications knows NOTHING about whether there is 1 router or 5, whther there are fallbacks or not. it's completely irrelevant to it.

2026-09-10 09:20, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED. The what is his; the mechanism is implementation, which AGENTS.md rule 9 leaves to us. His
09-10 words fix where the fact lives: Routing aggregates it, Publications reads one bool and never a router name.

Work: code, M. `RouterWork::finished(&self) -> bool` (default `true`, so fixed routers like app/fallback need no
change); Outbox answers `false` while a lookup for any of this request's pubkeys has had EOSE from no indexer
(the moment `outbox-lookup-memory` records its no-list result); `RouteState::finished()` = every work finished.
Publications, on the first route revision with `finished()`, takes the last destinations and closes its
destination set (`routing` becomes false and the route is dropped), so `is_terminal()` then works unchanged for
routed publications. Files: `crates/fava-routing/src/lib.rs`, `crates/fava-router-outbox/src/lib.rs`, `lib.rs`.
Same fact serves the read side ("finding relays", routing A22, pad pending 5). Risk: an indexer that never answers
keeps a publication open; that is honest (still looking) and is bounded by N3's give-up once decided. Depends on:
nothing. Plain change is enough.

### publications N2 (A13) What "published" means: default rule plus `done_when`

Today: master has only `is_terminal()` and `all_destinations_accepted()` (`lib.rs:681`, `:701`); the latter is
false for every routed publication (`:702-704`). Absence: `git grep -n -E "done_when|publish_settings|fn is_published|fn published" master -- crates` → no hit; `git grep -n "fn all_destinations_accepted" master -- crates` hits `lib.rs:701`.

His words:

> 1. let's allow publishing to define what "published" means in some explicit way, and we default to "published to 2 relays or 100% of relays (in case only one relay was provided) and we publish to at least one relay" but maybe an app can say that published=done means "must be published to relay1, relay2 and some other relay".
>
> We don't need to overengineer this at all, it could be a simple as fava.publish().done_when(some_app_provided_function)
>
> or Fava::new().publish_settings({ done_when: some_app_provided_function })
>
> and simply we call some_app_provided_function with the current publishing state and the app decides when to say "yup, ok, this was published, thanks"

2026-09-07 10:09, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 1. yes

2026-09-07 10:32, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Answering the agent's item 1: "one app-wide
function supplied when constructing Fava, applying to recovered queue entries too. per-publication closures would
need a separate restoration mechanism." This settles the shape the 10:09 message left hedged.

Verdict: SETTLED (default rule and shape: one app-wide function given when building `Fava`).

Work: code, M. `PublicationState::published() -> bool`, computed by the app's function if given, else the default:
explicit set of one relay → that relay accepted; otherwise ≥2 accepted answers, and for routed publications only
after N1's `finished()`. Given where `Fava::new` is heading (pad pending 10, `fava-assembly`), the function is a
constructor argument there, not a per-publish option. Files: `lib.rs`, `crates/fava/src/lib.rs`; e2e
`publication-progress` asserts it. Edge his 10:32 "yes" accepted: routers that find only one relay leave the
publication not published. Depends on N1. Feeds N4 (retention keys on `published()`). Plain change.

### publications N3 (A12) A relay that never answers is given up on

Today: each unanswered destination holds one `Relay::send` future until the answer or `stop()` (spec A12; `lib.rs`
`ensure_deliveries`); no attempt count, deadline or give-up. Absence: `git grep -n -i -E "give_up|gave_up|GaveUp|deadline|max_attempts" master -- crates/fava-publications crates/fava-relay/src` → no hit; `git grep -n "fn stop(" master -- crates/fava-publications/src/lib.rs` hits `:1227`, `:2358`.

His words:

> no, obviously I don't want things that are rejected permanently to be retried forever; and even things that are seemingly temporary like a relay offline or a rate-limit shouldn't be attempted forver!

2026-07-29 13:37, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*

> point 1 about making gave up cover never-reachable relays a follow up, not something we'll do in this effort

2026-08-15 09:35, Codex session `01a004ac-cef7-7510-9b86-60f16261e891`. *Predecessor.*

> A relay that keeps failing eventually gets given up on: yes, give up after a while

2026-08-18 21:01, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> would it be better to have like a "Cancelled" state instead of GaveUp? it could be Cancelled + reason like "user cancelled" or "attempts exhausted" or "authentication user rejected" or "relay restricted" or something like that?

2026-09-04 07:10, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. fava2: still assumes attempts can run out.

> "Delivery policy. An unconfirmed send still ends as Stopped, and refusal reasons still aren't saved; DeliveryState has no field for them." => that would mean it's still unsent, pending, or whatever is the prior state.

2026-09-10 17:53, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. A lost send is still pending, not
ended; says nothing against an eventual give-up.

Verdict: OPEN. That it gives up is his and firm; "after a while" has no number, and what the app then sees is a
product call (the 09-04 "Cancelled + reason" idea vs "unsent, pending" of 09-10). Relays A30 is the same item: do
it once, in Publications (the relay stays unaware, per his 09-04 11:32 rule that publish() knows nothing of why a
relay failed).

Question: A relay you publish to never answers (offline for weeks). How long should fava keep trying before it
stops and shows that relay as "gave up"? Example: you post while relay3 is down; relay1 and relay2 accept; relay3
is still down 3 days later.

```rust
// proposal: one new answer, recorded by Publications when the deadline passes
enum Sent { Accepted { message: String }, Refused { message: String }, GaveUp }
```

Recommendation: 7 days from the publication's admission, counted across restarts (admission time is already the
event's `created_at`), no attempt counting; record `Sent::GaveUp`, which settles that relay like an answer, so
`is_terminal()` and N4 retention need nothing else. No per-app setting until an app asks.

Work (after the answer): code, S-M, `lib.rs` (+ wire format), README. Depends on nothing; interacts with N4.

### publications N4 (A19) Keep only unpublished items durably; published ones in memory only

Today: every publication is committed and kept whatever its state; no removal call (`lib.rs:2153-2175` commits the
full state; `Publications::new` reads it all back, `:976`). Absence: `git grep -n -E "pub fn (remove|forget|discard|prune|clear)" master -- crates/fava-publications/src/lib.rs` → no hit; `git grep -n "pub fn stop" master -- crates/fava-publications/src/lib.rs` hits `:2358`.

His words:

> to settle:
>
> * the publishing storage doesn't need to keep perfect delivery history forever, we wantt to keep the stuff that is unpublished (until the app explicitly removes it for example), and for stuff that has been published we can just keep a receipt in memory that doesn't surive restarts. We should probably provide a signaling interface or something like that so the app can show a button that shows events that are waiting to be published and an itnerface for the user to go in and see what's going on with the publishing of the events and do soemthing about each event.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Direct answer to the agent's question
"should the outbox retain completed delivery history". Nothing later reopens it (searched `retain|history|receipt|keep.*published|survive` from 2026-09-07 on: only this message and unrelated hits).

> … Also, cancelling a publish should be kiss. Stop sending to new relays (ie remove whatever demands etc that are not fulfilled yet) no need to do anything fancy or special

2026-09-12 09:19, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED (published → memory only; unpublished → durable). How the app "removes" one is RULE-DECIDED:
one door per thing, so `Publication::stop()` is the removal; no second `remove` call.

Work: code, M. The store commits only publications with `!published()` and not stopped; a stopped or published one
stays in the in-memory snapshot (and keeps sending in this session if not stopped) and is gone after restart. A
failed one (signing error) stays durable until stopped, so the app can show it. Tests in `lib.rs` and the redb
crate that assert a stopped/finished publication survives a reopen (`stop_retains_event_destinations_and_answers_and_survives_restart`, `lib.rs:4416`; `stopped_publication_reopens_terminal_with_its_event_and_destinations`, `fava-publications-redb/src/lib.rs:577`; `restart_preserves_failed_accepted_and_stopped_publications_on_one_level`, `crates/fava/tests/shutdown_release.rs:383`) flip. Depends on N2 (`published()`), and on N3 for relays that never answer. Plain change.

### publications N5 Protocol crates name their relays; the app does not name them when publishing

Today: a group post is `fava.scoped(group_scope([group]))?.publish(apply(group, builder))?`
(`examples/e2e/simple-groups/main.rs:371-373`); `fava_simple_groups::apply` adds the `h` tag
(`crates/fava-simple-groups/src/lib.rs:754`) and `scope` returns the host-relay `Scope` (`:773`). Absence: `git grep -n -E "pub fn publish" master -- crates/fava-simple-groups/src` → no hit; `git grep -n -E "pub fn (apply|scope)" master -- crates/fava-simple-groups/src` hits `:754`, `:773`.

His words:

> 3. Nip29 should be appending the relays it wants to publish to and have those in the event builder. The .to(relays) at publish time must not be necessary.

2026-08-28 04:23, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. *Predecessor.*

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. Later: relays (and account) are given
only through a scope, so relays inside the builder would be a second door.

> … the app says groups = nip29::group.on(['relay1', 'relay2'] (or whatever the actual code is)
> groups.publish(\<some-event-goes-here>)
>
> groups.publish is nip29 code, underlying the crate will add whatever h tag, and say "nmp, publish this event to relay1 and relay2" …

2026-08-17 20:02, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. *Predecessor.*

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event.

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.*

Verdict: SETTLED. The 08-28 goal (the app does not name group relays) and the 09-17 rule (scope is the only way to
name relays) both hold with the composite his 08-17 words describe: the group crate publishes through the one
primitive. No relay field on the builder.

Work: code, S. `fava_simple_groups::publish(fava: &FavaHandle, group: &SimpleGroup, builder) -> Result<Publication, PublishError>`
= `fava.scoped(scope([group]))?.publish(apply(group, builder))` (takes a handle so `fava.scoped(bob)` still
publishes as Bob). `apply` and `scope` stay public (the "non-batteries-included" primitives he asked for on
2026-08-17 21:34). Update `examples/e2e/simple-groups`. Protocols A13 is the same item; the agent-written openspec
SHALL it names is archived text, no action. Plain change.

### publications A4 Pending signature is all zeros

Today: `placeholder_event` sets `Signature::from_byte_array([0; 64])` (`lib.rs:100-108`); `has_zero_signature`
(`:96-97`). `nostr` `=0.45.3` (workspace `Cargo.toml:46`) has `Event.sig: Signature`, a fixed 64-byte value
(`nostr-0.45.3/src/event/mod.rs:70`), so it
cannot be empty.

His words:

> … this is incorrect; we already put sig: "0000000..." while the remote signer responds; I'm very confident this is something you told me you had already done somewhere else (although I wish the sig wasn't a bunhc of 0000 but rather either null or "" or something like that or even explicitly "signature-pending")

2026-08-12 10:17, Codex session `019ff524-d366-7402-9195-71d530f8ebb8`. *Predecessor.*

> … fava-events doesn't have "pending rows" -- it just has no rows. the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field you fucking motherfcuker, stop inventing bullshit that's not needed! its a fucking event!!!!!

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

Verdict: SETTLED. The later, firmer words make the pre-signature value the ordinary `Event` and reject new types;
the only `Event` with "an empty sig field" is the 64 zero bytes. A null/"" signature needs a fava event type or an
`Option<Signature>` wrapper, which is what 09-15 forbids. The 08-12 line is a wish, withdrawn by that.

Work: spec/doc only, S: drop "Open" from A4; say "all-zero = the empty signature". No code.

### publications A12 Unanswered destination is never given up

Same item as N3. Verdict: OPEN (see N3).

### publications A13 `is_settled` vs `is_terminal` (this week's design result)

Today: `is_terminal()` `lib.rs:681`; `git grep -c "is_terminal()" master -- crates examples` counts uses in
`examples/e2e/publication-progress/src/main.rs` (11), `publish-as-account/main.rs` (2),
`replaceable-update/src/main.rs` (1), `examples/crates/e2e-repl/src/{args,run}.rs` (1 each), and tests in
`fava-publications`, `fava-publications-redb`, `fava-follows`, `fava`. The Sep 24 design + critic (pad `default.md` pending 1) rejected a new `is_settled` that
would replace `is_terminal`, because a router that answers nothing yet (Outbox before its 10002 lookup,
`fava-router-outbox/src/lib.rs:388-392`) makes an empty set look settled.

His words: none on `is_settled`. Rule:

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, but primitives should be carefully designed instead of, for example, having many different ways of construting an event.

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Predecessor.*

Verdict: RULE-DECIDED. Agree with the design result: keep one predicate, `is_terminal()`. N1 makes it true for
routed publications once routers finish; N2's `published()` is a different fact (the app's "good enough"), not a
second terminal.

Work: none beyond N1/N2. Drop `is_settled` / `publication-settled` from the pad and `dx.md` queue.

### publications A17 A store failure fails the whole owner

Today: private `enum Condition { Running, Failed(StoreFailure), Closed }` (`lib.rs:719-721`); any non-`Committed`
commit after admission calls `fail_locked` (`:2166-2178`, `:2192-2200`), after which `publish` returns
`PublishError::Failed` (`:1336`) and progress calls `ProgressError::Failed` (`:2148`). `StoreCommit::{Committed,
Aborted, Indeterminate}` (`:815-819`); `MemoryPublicationStore::push_outcome` queues failures for tests (`:880`),
used by `crates/fava/src/lib.rs:2228` (test module) and `crates/fava/tests/shutdown_release.rs:603`.

His words:

> this is 100% not needed. 100%. Complete deletion. Any type of "persistence error" is completely fine to just lose the data.

2026-08-18 20:29, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> … and before adding a bunch of crap like all these "fail safety" bullshit, I want to be asked whether it's worth it or not (with enough context to actually make the call)

2026-08-18 20:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> I'm just saying that RelayDocumentState, RelayReadPhase, RelayReadEnd, AccountsAuthenticationSigner, PublicationRouting, MaterializationState, PublicationsCondition ... pretty much NONE of this shit needs to exist!

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

> as for "RelayReadPhase, RelayReadEnd, RelayDocumentState, MaterializationState and PublicationsCondition" and all that bullshit, all that shit sounds retarded, so why would that shit need to be kept? explain to me what they fucking are.

2026-09-10 18:35, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. At 18:55 in the same session he
answered `/opsx:propose` to the agent's plan whose text said "`MaterializationState` goes away, and so do
`PublicationsCondition` and `Stopped`: a broken store shows up as an error from the call that hit it." The public
type went; the behavior it named (owner fails, every later call errors) stayed.

Verdict: SETTLED. Three statements, two of them fava2, and an accepted plan, all say: no owner-failure state; a
failed write loses that write.

Work: delete, M. `lib.rs`: remove `Condition::Failed`, `fail`/`fail_locked`, `PublishError::{Failed, Aborted,
Indeterminate}`, `ProgressError::Failed`, `StoreCommit` (commit returns `Result<(), StoreFailure>`), and
`push_outcome`. Admission: if the commit fails, `publish` returns one `PublishError::Store(StoreFailure)`, nothing
retained (the "call that hit it"). After admission: update memory and notify regardless of the commit result, log
nothing extra; the data may be lost on restart, as he allowed. `Condition` shrinks to running/closed (shutdown).
Delete the store-failure tests in `lib.rs`, `crates/fava/tests/shutdown_release.rs:603` area and
`crates/fava-publications/tests/owner_transitions.rs` cases that exist only for failure; the
`publication-progress` app's `RefuseOneCommitStore` (`examples/e2e/publication-progress/src/main.rs:125`),
`store_failure_scenario` (`:655`), its README lines (`README.md:36-49`) and the supervisor's store-failure relay
(`examples/crates/e2e-support/live/run-supervised.py:496-513`, `:681-699`) go too. Risk: low;
removes code. Plain change; do before N4 (N4 rewrites the commit path).

### publications A18a Tests that an old stored layout is refused

Today: `fava-publications-redb/src/lib.rs` has six `*_refused_without_modification` tests (`:476`, `:509`, `:554`,
`:626`, `:660`, `:699`), the fixture `tests/fixtures/pre_one_event_level_state.hex` (`:140-141`), and
`!raw.contains("\"reasons\"")` (`:451`). `decode_store_state` refuses a non-routed publication with no destinations,
"persisted publication has no delivery path" (`lib.rs:2599-2603`), which only a hand-edited file can contain
(`publish` refuses it first, `:1320-1321`). Wire structs use `#[serde(deny_unknown_fields)]` (`lib.rs:2488-2513`),
so any other layout already fails to decode.

His words:

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless -- there's literally nothing to be migrated so what's the point of testing how they perform under seeing a schema that will never be seen? those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor.*

> Keep it (Recommended)

2026-08-30 17:58, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Predecessor.* His pick for exactly
one thing: "Keep `validate_schema` and `redb_schema_mismatch_refuses_without_fallback`. ~15 lines. A stale dev store
from the previous build refuses to open with a named error rather than partially deserializing into wrong state."

> this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`.

Verdict: SETTLED. The two 08-30 answers do not conflict once read together: one check that a stale store refuses
to open, with one test, stays; the per-shape tests and shape-checking code are "completely pointless". Master has no
version stamp; `deny_unknown_fields` gives the refusal. Five fixtures of named former layouts are tests of prior
versions, which 09-06 also rules out. (The verification owner left this open; I read the 17:58 option text, which
scopes "Keep it" to a single check and its single test.)

Work: delete, S. Keep one test: a stored value in another layout makes `Publications::new` fail and leaves the file
unchanged (use a synthetic layout, not a former one). Delete the other five `*_refused_*` tests, the `.hex` fixture,
the `"reasons"` assertion, and the "no delivery path" decode check with its test. Fold into A18b (the tests move
with the store anyway). Plain change.

### publications A18b Does redb stay for the publication store?

Today: `RedbPublicationStore` keeps one JSON value (`encode_store_state`) under one key of one redb table
(`fava-publications-redb/src/lib.rs:19-110`). `redb` is used by no other crate (`git grep -n -E "redb *=|redb.workspace" master -- '*Cargo.toml'` → workspace `Cargo.toml:52` and `crates/fava-publications-redb/Cargo.toml:11` only).

His words:

> I honestly think NONE of the publish queue should be on a database, it should literally just be a json file or something like that where we keep the events that still haven't achieved "terminality" -- I don't know, it should just be simple

2026-08-18 20:36, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Predecessor.*

> can't we keep the unpublished events in something simpler than the redb thing? usually its just a handful of events, not this massive database of indexed things, lmdb and all that shit

2026-08-19 08:34, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.*

> redb doesnt NEED to go -- I'm just saying that I dont know if its justified -- it's a research task.

2026-08-19 08:44, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. *Predecessor.*

> "Publications owns redb directly—no publication storage adapter" ?
>
>
> does that mean that they are publishing queue always writes to redb directly? that's a massive coupling

2026-09-04 09:34, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. Keep a storage adapter.

Verdict: RULE-DECIDED. He left the choice to research; the research is done by master itself: redb holds one JSON
blob, i.e. a JSON file with a database around it. Rule: keep nothing "just in case" (AGENTS.md 31), simplest design
that meets the need (a handful of unpublished events after N4). Not an architecture question: the adapter trait
stays.

Work: code + delete, S-M. Replace `crates/fava-publications-redb` with a file adapter (write temp + rename; same
`encode/decode_store_state`); drop `redb` from the workspace. Five files use `RedbPublicationStore` (`git grep -l`).
Naming per A18c. Do after A17 (commit signature changes) and together with A18a.

### publications A18c Name of the store

Today: `pub trait PublicationStore` (`lib.rs:827`), `MemoryPublicationStore` (`:857`), `RedbPublicationStore`
(`fava-publications-redb/src/lib.rs:19`).

His words:

> 1. I don't like "publications store", it's not so precise; it's more like "unpublished queue store"
>
> 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... })

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 1. `outbox` doesn't work because it conflicts with the outbox router. Outbox is a well-known term in nostr. How about "PublishQueue"?

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Naming the queue itself (the agent had called
it "outbox"); the crate that owns it he later called `fava-publications` himself (2026-09-10 08:21).

Verdict: SETTLED. He rejected "publications store" and named the store "unpublished queue store"; after N4 it holds
exactly the unpublished queue.

Work: code rename, S: `UnpublishedQueueStore` (trait), `MemoryUnpublishedQueue`, `FileUnpublishedQueue`; builder
key `unpublished_queue` when `fava-assembly` lands. Do with A18b.

### publications A19 Every publication kept forever

Same item as N4. Verdict: SETTLED (see N4).

### publications A21 Does the unsigned event go through `fava-events`?

Today: Subscriptions reads Publications as a store of its own (`crates/fava-subscriptions/src/lib.rs:416-445`,
`PublicationOwner::current` turns each retained publication's event into a `Source::Local` record); Events stores
only the signed, verified copy (`lib.rs:2104` refuses a bad signature).

His words:

> … * publish queue's store adapter should also serve as a cache, i.e. if I publish a kind:1 while offline and I have an active subscription, my unpublish kind:1 shouldn't be in the event cache because it might not even be signed yet (remote signer for example), but it should be in the unpublished store so that the store can also provide matching events for a subscription

2026-09-07 09:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> … `Publications::unsigned` should likely not exist -- no, it should definitely not exist.
>
> someone, perhaps fava-events, just asks to fava-publications, in the same way it asks to whatever event cache exists "hey, I have this new observation thingy with this filter, what events do you have stored that match it?" it also asks fava-publications "hey, do you have a filter that matches this thing?" and when a new fava-publication happens fava-publications sends it to fava-events accept() thing, yes, even before its fucking signature arrives. …

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

Verdict: SETTLED as master. 09-07 says the unsigned event is served by the queue's store, not the cache; 09-15's
first half says the same ("asks fava-publications ... like whatever event cache exists"), its "perhaps" hedges the
rest, and the 09-19 agreement (one level all reads see) is what master does. Sending it to `accept()` would push an
unsigned event into the verifying path he placed the cache behind.

Work: spec, S: close events A19 / publications A21 "Open". No code.

### publications offline note across restart (pad pending 1a, "unsent events after restart")

Today: solved by the one event level: `Publications::new` reads the store (`lib.rs:976`) and Subscriptions reads
Publications (`crates/fava-subscriptions/src/lib.rs:416-445`). The two restart tests both reopen SQLite
(`crates/fava/tests/shutdown_release.rs:163` builds `SqliteEventStore::create` at `:183`; `:383`); none uses a fresh
`MemoryEventStore` (`git grep -n "MemoryEventStore" master -- crates/fava/tests/shutdown_release.rs` → no hit;
`git grep -n "SqliteEventStore" master -- crates/fava/tests/shutdown_release.rs` hits).

His words:

> the event becomes immediately visible (as unsigned if the signer is not yet available because we're offline) in observers that have filters matching the new event.
>
> Once we go online the publishing continues.

2026-09-03 20:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

Verdict: NOT-A-THING for code (master does it); RULE-DECIDED for the one missing proof.

Work: code (test), S: one `crates/fava` test: publish with the signer attached but unavailable, drop everything,
rebuild with the same publication store and a fresh `MemoryEventStore`, subscribe, see the unsigned event; attach
the signer, see it signed. After N4, add: a published one is gone after restart. Check at the same time what
`wait_and_sign` does when the account is not yet attached after restart (resume path `lib.rs:1935-1989`).

### publications `publications_of` (pad pending 1b)

Today: absent (`git grep -n -E "publications_of|publication_for_event" master -- crates` → no hit;
`git grep -n "pub fn publications" master -- crates` hits `lib.rs:746`, `crates/fava/src/lib.rs:238`). An app
filters `fava.publications().current().publications()` by `event().id` and waits on `fava.publication(id)`.

His words: the one-way rule quoted under A13 above.

Verdict: RULE-DECIDED (one door per thing): do not add it. Work: none; remove from the pad and the `dx.md` queue
(`publication-for-event`).

### publications same-second edit tie (pad pending 15)

Today: `fava_follows::follow`/`unfollow` return a builder "with no timestamp; publishing sets it"
(`crates/fava-follows/src/lib.rs:47-83`); admission stamps now (A3). Two edits in one second, or an edit of a base
stamped this second, tie on `created_at` and the lower id wins, so the newer edit can lose. Absence: `git grep -n -E "newest_created_at|created_at \+ 1|as_secs\(\) \+ 1" master -- crates` → no hit; `git grep -n "custom_created_at" master -- crates` hits (e.g. `fava-event-model/src/lib.rs:229`).

His words:

> for the offline alice, the bob, then actual event on the relay + alice + bob follow, the question would be what created_at to use, it would probably need to be the time where we sign the actual event, or perhaps the best known version + 1?

2026-08-12 19:03, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. *Predecessor.*

> the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best

2026-09-04 14:48, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

Verdict: RULE-DECIDED. A bug fix inside his "best-known version" rule, using his own "+ 1"; no product call.

Work: code, S: the edit helpers (`fava-follows`, and any other builder made from a base record) set
`created_at = max(now, base.created_at + 1)`. Not in `fava-publications` (Publications must not read the cache).
Queued as `replacement-timestamps`; belongs to protocols. Plain change.

### publications publishing without a Tokio runtime (pad pending 20)

Today: four `let Ok(runtime) = tokio::runtime::Handle::try_current() else { return; }` (`lib.rs:1640`, `:1795`,
`:1900`, `:1937`): a `Publications` used outside a runtime accepts publishes that never sign, route or send.

His words: none on runtimes. Rule (AGENTS.md 35, requested behavior works by default) and his 09-04 11:32 goal that
a publish proceeds "automatically" once its conditions hold.

Verdict: RULE-DECIDED.

Work: code, S: capture a `tokio::runtime::Handle` in `Publications::new` (error if none) and spawn on it; delete the
four silent returns. Removes the reason tests call `advance_*` by hand (see Simplify).

### publications A11 / Unsourced "first answer settles; never sent again"

Today: first answer recorded, later ones ignored (spec A11; `answers` map, `lib.rs:660-666`).

His words:

> about 3. remember these events, by the time they are attempted to be sent are already signed, so they are idempotent at the relay level; publishing to relay1 event with id 1 twice is completely harmless.

2026-07-28 20:56, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. *Predecessor.*

Verdict: RULE-DECIDED (keep; simplest: an answered relay has nothing left to do, and an app that wants another try
publishes again, his 2026-08-18 21:40 words, spec A25). Work: spec, S: move from "Unsourced" to agent decision.

## Simplify / cohesion

- `advance_signing()` / `advance_event_acceptance()` are `pub` (`lib.rs:1472`, `:1486`); outside the owner's own
  driving (`:1923-1924`) only tests and the README call them (`fava-publications-redb/src/lib.rs:339,417,418,446,530,599,770`;
  `lib.rs` tests; `crates/fava/tests/shutdown_release.rs:936`; `crates/fava-publications/README.md:47`). Rule: no
  API kept for tests ("Request::from shouldn't be kept because of a fucking test!", 2026-09-11 15:42, Claude Code
  session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`). Make private once the runtime item lands. S.
- `MemoryPublicationStore::push_outcome` (`lib.rs:880`) is test-only; goes with A17.
- `install_relays` / `install_routing` (`lib.rs:1113`, `:1142`) are public two-phase wiring whose only production
  caller is `Fava::new` (`crates/fava/src/lib.rs:124-125`): the app builds `Publications::new(store, accounts, events)`
  and then hands it to `Fava::new(accounts, events, publications)` (`:84`), so a mismatched `Accounts`/`Events`
  compiles. One door: `Fava` builds the owner from the store (pad pending 10, `fava-assembly`); then both become
  private. M, belongs to fava assembly.
- `PublicationId` is minted before any check (`lib.rs:1319`), so `PublishError::NoDeliveryPath { id }` and the other
  refusals name a publication that never exists (spec A1). Drop `id` from refusal variants. S. Fold into A17
  (which rewrites `PublishError`).
- `Condition` (`lib.rs:719`) shrinks to running/closed after A17; `Publication::changed()`'s "owner failed" end
  (A15) then only means shutdown.
- `lib.rs` is 5,515 lines (`wc -l` on `git show master:...`), most of it inline tests (pad pending 19). Move tests to
  `tests/` when touching A17/N4, not as its own change.
- Naming drift: "store" for what he calls the unpublished queue store (A18c).

## Summary

Counts: SETTLED 9 (N1, N2, N4=A19, N5, A4, A17, A18a, A18c, A21); RULE-DECIDED 7 (A13 keep `is_terminal`,
A18b redb → file, fresh-memory restart test, no `publications_of`, same-second tie, no-runtime, A11); OPEN 1
(N3=A12 give-up); NOT-A-THING 1 (offline note after restart, code side).

Order (dependencies, smallest first):
1. A4, A21, A11: spec text only.
2. Same-second tie (`fava-follows`, S) and N5 group `publish` composite (S): independent.
3. No-runtime fix, then make `advance_*` private (S).
4. A17: delete owner-failure machinery, drop `id` from refusals (M).
5. A18a+b+c together: file adapter named `UnpublishedQueueStore`, redb crate and legacy-layout tests deleted (S-M).
6. N1: routers report finished; Publications closes the routed set (M).
7. N2: `published()` with the default rule and an app-wide `done_when` (M), then the fresh-memory restart test.
8. N4: persist only unpublished, `stop()` removes (M). Then N3 once he answers.
