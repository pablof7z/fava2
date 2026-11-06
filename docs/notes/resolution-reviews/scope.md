# Resolution review: scope

Reviewer's own reading of master at 40187b4 (`git show master:…` / `git grep … master`, run this
turn), the whole person corpus (fava2 and predecessors), the raw digdig chat logs for the agent
messages he answered (archives 58 and 1456, 1828), and the pad `/Users/pablofernandez/Work/fava2/pads/loose-ends` (`default.md`,
`questions-from-specs.md`). No active OpenSpec change on master touches scope
(`git ls-tree master openspec/changes/` lists only `archive`).

### fava-scope Nested scope reach (A13; pad fava-scope A13, fava-subscriptions A25, protocols A3)

Today: a scope covers only the operation its handle performs. The helpers that build a request's
live inputs take `&Fava` and run under the shared defaults: `fava_follows::follow_lists` and
`follows` (`crates/fava-follows/src/lib.rs:12-29`, `fava: &Fava<P>` then `fava.subscribe(…)`),
`fava_simple_groups::saved_by`, `events_in`, `state_of` (`crates/fava-simple-groups/src/lib.rs:227`,
`265`, `287`; `events_in` builds its own `fava.scoped(…)` from the shared defaults at 272-283). Six
non-test call sites in `crates` and `examples` (reactive-feed, relay-query-routing-explorer,
simple-groups apps).

His words:

> ok, so we've converged on that -- update the file

2026-09-07 09:53, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Answering an agent that said
"its settings apply to the outer query; the nested follow queries keep their own scopes, so locally
cached follows can drive a feed acquired from selected relays" (chat log archive 1828).

> fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for.

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

Searched the whole corpus after 09-10 for `nested`, `inner query`, `follows_for`, `inside the
subscribe`, `outer scope`, `&Fava`, `fava_follows`, `follows(`: the only later hit is his
2026-09-10 21:02 sketch `fava_follows::follows(&fava, me)`, which is about re-subscription on
follow changes, not scope. Nothing withdraws the 09-10 statement.

Verdict: SETTLED. The later, unhedged 09-10 statement decides it. The "flip-flop" dissolves once
helpers take the handle: passing the same handle gives his 09-10 behaviour; an app that wants the
09-07 case (cached follows driving a relay-limited feed) builds the input from a different handle.
One door, both cases.

Work: code. Helpers that open observations take a `&FavaHandle<P>` instead of `&Fava<P>`
(`fava-follows`: `follow_lists`, `follows`; `fava-simple-groups`: `saved_by`, `events_in`,
`state_of`), and their six app call sites pass the handle the outer operation uses.
`events_in` must narrow the caller's scope to the group hosts instead of starting from the shared
defaults; the smallest way is to drop its internal `scoped` and have the app pass
`fava.scoped(fava_simple_groups::scope(groups))?` (the door that already exists for publishing),
so one handle serves both. `state_of` needs `relays()` from the handle or keeps a `&Fava` for the
NIP-11 read only (implementation choice). Files: `crates/fava-follows/src/lib.rs`,
`crates/fava-simple-groups/src/lib.rs`, `crates/fava/src/lib.rs` (if the handle must expose
`relays()`), the three example apps, READMEs. Size M. Risk: low-medium (signature change across
protocol crates and examples; no runtime logic changes). Depends on nothing; the fava-scope spec's A13
and Design "Reads" paragraph change with it. Plain change is enough (no OpenSpec).

### fava-scope Exclusive scopes show the app's own events ("3 y"; A6 first half)

Today: `exclusive_relays` becomes `SubscribeOptions::sources` as `Source::Relay` URLs only
(`crates/fava/src/lib.rs:366`, `372-374`). A record is admitted only if one of its sources is in
that set (`crates/fava-subscriptions/src/lib.rs:823-832`), so a record whose only source is
`Source::Local` (a queued publication, or `Fava::accept`) never passes until a listed relay has
accepted it.

His words:

> 3 y
> 4 y
> 5 y
> 6 no
> 7 y

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 3 of the
agent's 16:56 list was "Exclusive scopes also show your own events? Yes." (chat log archive 58,
line 2365 region). The same proposition at 15:42 read "An exclusive scope also shows your own
local events, so your group post appears before the host echoes it".

> there is no "pending_projection", there is no "shiould this publication be shown" -- that's always a YES!

2026-09-19 07:25, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Later and general: a
publication is always shown locally.

Searched `own events|own local|echo|exclusive|exclusively|only from` across both corpora: no later
message withdraws "3 y". His 2026-09-07 10:09 item 4 (show a queued event only if its destination
could satisfy the read's relay limits, "if it's easy to implement") is earlier and softer; the
09-11 and 09-19 answers are unconditional.

Verdict: SETTLED.

Work: code. In the admission check, `Source::Local` always passes: either
`relay_sources` adds `Source::Local` to the allowlist (`crates/fava/src/lib.rs:372`) or
`install_merged` treats `Local` as admitted (`crates/fava-subscriptions/src/lib.rs:823`). The first
is one line and keeps the check in one place. Update the tests that assert the opposite (search
`exclusive` tests in `crates/fava/src/lib.rs` 711-840 and `crates/fava-subscriptions/src/lib.rs`
4026-4110, 4820-4840). Size S. Risk low. Independent. Spec A6 and the Reads paragraph change.
Plain change.

### fava-scope exclusive_relays and publish destinations (A6 "or to publish to", 2026-09-17 definition)

Today: `FavaHandle::publish` passes `on_relays`, `routing`, `relay_work`, `account` and never
`exclusive_relays` (`crates/fava/src/lib.rs:328-338`); `PublishOptions` has no such field
(`crates/fava-publications/src/lib.rs:560-565`). A scope with `exclusive_relays: [r1]` and
`on_relays: [r3]` publishes to r3.

His words:

> sources.exclusive_relays = from what relays to accept events from or to publish to

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> oh so you are just asking for more confirmation and that's it but your proposal doesn't deviate at all from what I told you I wanted....?

2026-09-17 10:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. The agent's 10:35 restatement
he answered listed "`sources.exclusive_relays`: only accept events from these relay URLs; for
publication, only allow these destinations" (chat log archive 1456). At 10:38 the agent dropped only
the subset rule (`on_relays` ⊆ `exclusive_relays`), not the destination limit.

> for item 02, any mix of exclusive relays and demand for routing should simply faily at the scoped() call level -- any invalid combination should immediately fail

2026-09-17 15:25, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. This removed routed
destinations under exclusivity (master: `crates/fava-scope/src/lib.rs:173`), so the limit now only
bites when an app names `on_relays` outside `exclusive_relays`.

Verdict: SETTLED. His definition, restated to him and confirmed, has never been withdrawn; the
spec writer's "no later words settle it" missed the 10:36 confirmation of the 10:35 restatement.

Work: code. In `FavaHandle::publish`, pass `on_relays ∩ exclusive_relays` when `exclusive_relays`
is set (routing is already off by the scope rule). An empty intersection then falls into the
existing `PublishError::NoDeliveryPath` (`crates/fava-publications/src/lib.rs:1320-1321`), which
matches his 2026-09-18 "no local-only publication". Size S. Risk low. Independent. Spec A6 and the
Publishing paragraph change. Plain change.

### fava-scope cache: false does not write to the cache ("10 no", "6 no"; A7; pad Unsourced, fava-event-store A24)

Today: `fava-events` `accept` takes no scope; every non-ephemeral verified event goes to
`store.save` (`crates/fava-events/src/lib.rs:649`), and only records the store reports `Held` are
emitted to subscriptions (`crates/fava-events/src/lib.rs:676-686`). `cache` only sets
`include_history` for the caller's watch (`crates/fava/src/lib.rs:365`,
`crates/fava-subscriptions/src/lib.rs:1206-1211`).

His words:

> 10 no. Also, ephemeral events should never be written to the cache.

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 10 was
"`cache: false` affects reads only, and every event is still written to the cache: **yes**. One relay
REQ serves several scopes, so "don't store" can't be per scope." His next sentences reject the
reason given ("it's not the event cache the one that multiplexes to active observers").

> 3 y
> 4 y
> 5 y
> 6 no

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 6: "Replacements
and deletions always reach the cache, even with cache off? Yes." The design he said no against had
"The cache writer saves what subscriptions want, plus every replacement and deletion, whatever the
scope" and delivered first, cached fire-and-forget (chat log archive 58, 16:56).

> "selected": ["Adopt side-thread design"]

2026-09-14 11:05, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The option he chose:
"dumb store (query + save, read-your-writes), store-before-notify, fava-events owns Nostr rules via
queries under one check+save lock". This reversed the deliver-first pipeline the "no" answers were
given against; master is this design (the store's save result gates delivery).

> sources.cache = query the cache?

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. His last definition of the
field speaks only of reading; it does not withdraw the 09-11 answers.

Searched the whole corpus after 2026-09-11 for `written to|writes? to|saved? to|stored? in … cache`,
`cache … false|off`, `use_cache`, `cache-only`, `every event`, `source of truth`: no further words
on cache-off writing.

Verdict: OPEN. His words are firm, but they were given against a deliver-first design he replaced
three days later with store-before-notify, and honouring them on master needs a new boundary: the
relay ingest would have to know, per event, whether any cache-using subscription wants it (one REQ
serves many subscriptions of different scopes), and events that are not saved would need the
replacement/deletion rules applied somewhere other than the store's save, which is today their only
home.

Question: When the only thing that asked a relay for an event is a subscription with the cache
turned off, should that event still be saved on disk?

```rust
// Feed opened with the cache off: "show me only what relays send from now on".
let live = fava.scoped(Scope { sources: Sources { cache: Some(false), ..Default::default() }, ..Default::default() })?
    .subscribe(Filter::new().kind(Kind::TextNote))?;
// Relay sends note N. Later, a normal subscription opens for the same notes.
// Saved: the later subscription shows N at once.  Not saved: it shows N only if a relay sends it again.
```

Recommendation: save it; `cache: false` means "don't show stored history" only, matching his
2026-09-17 definition. Not saving costs a second home for the replacement/deletion rules and
per-request bookkeeping of which scopes asked, and leaves later readers with stale versions (the
"6 no" consequence the agent spelled out). If he keeps "no", the work is L (fava-relay REQ
provenance, fava-events delivery without save, rules outside the store) and belongs to the
event-store/fava-events areas.

Work (if recommendation accepted): spec only (fava-scope A7, the Requested-not-met entry, event-store
A24, the pad lines). If rejected: code L, OpenSpec-sized, crosses fava-relay, fava-events,
fava-event-store.

### fava-scope A8 cache-off reads and queued publications

Today: retained publications are read for every subscription, regardless of `include_history`
(`crates/fava-subscriptions/src/lib.rs:1204-1205`, `self.publications.current()` read before and
independent of the caller watch's `include_history`).

His words:

> there is no "pending_projection", there is no "shiould this publication be shown" -- that's always a YES!

2026-09-19 07:25, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. Later than, and replacing, his
2026-09-07 10:09 "if it's easy to implement" idea that a no-cache query not match queued events.

Verdict: SETTLED; master already does it.

Work: spec. Delete the `Open:` in A8 and cite the 09-19 words; drop the pad `questions-from-specs`
line "fava-scope A8". Size S. No code.

### fava-scope A17 read with relays on but nothing to ask

Today: `subscribe` with `relays` true, empty `on_relays` and routing off opens no REQ and still
observes; `SubscribeError` has only `Store` (`crates/fava-subscriptions/src/lib.rs:396-398`).
Publishing the same scope is refused (`crates/fava-publications/src/lib.rs:1320-1321`).

His words:

> 2. "explicitly empty relay set" => error -- empty relay set and a use_relays: true or .publish() is a failure, right?

2026-09-07 10:09, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Asked in the old model
(`use_relays` plus an explicit relay set); the agent never answered it.

> publish with relays=false or empty on_relays and routing false should immediately error out for publication -- i.e. there's no point in saying .publish() when we have guarantee that the publication will never be sent anywhere

2026-09-18 14:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. Decides only the publish half;
its reason ("never be sent anywhere") does not carry to reads, which still observe.

Verdict: OPEN. His only words on the read half are a question ending "right?", from before
`fava.scoped`, and the one re-decision covers publishing only.

Question: A subscription says "use relays" but names no relay and turns routing off, so it can
never ask a relay. Should `subscribe` fail, as publishing does, or quietly behave like `watch`?

```rust
let h = fava.scoped(Scope { sources: Sources { on_relays: Some(BTreeSet::new()), ..Default::default() }, ..Default::default() })?;
h.subscribe(filter)?; // today: Ok, never asks a relay. Proposed: Err(no relay to ask)
h.watch(filter)?;     // Ok either way
```

Recommendation: fail on `subscribe` only (new `SubscribeError` variant), matching his 09-07 words
and the publish rule; `watch`, `query` unaffected. Work if yes: code S
(`crates/fava-subscriptions/src/lib.rs` or `FavaHandle::subscribe`), check that
`fava_simple_groups::events_in` with an empty group set is not relied on to succeed.

### fava-scope Scope::account is a key, not a signer or session (pad fava-accounts A14)

Today: `Scope::account: Update<Option<PublicKey>>` (`crates/fava-scope/src/lib.rs:65-67`).

His words:

> let's focus on minimal changes, don't change anything just because I use the wrong name like "Signer" or "Account"

2026-09-17 08:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. Given right after his 08:07
"it should be a signer or a session", answering whether to introduce a `Session`.

Verdict: SETTLED; master matches.

Work: none in code; drop the pad line "fava-accounts A14" as a question. S.

### fava-scope Pad "Unsourced: cache:false neither reads nor writes the cache has no words"

Today: `docs/specs/scope.md` (master) already sources it to the 2026-09-11 15:42 "10 no" and 18:11
"6 no" (section "Unsourced": "None").

Verdict: NOT-A-THING (stale pad line). The substance is the cache-off item above.

Work: pad edit only.

## Simplify / cohesion

- `Scope::resolve` has no non-test caller: `git grep -n -E '\.resolve\(\)|Scope::resolve' master --
  crates examples` hits only `crates/fava-scope/src/lib.rs` tests (217-588) and
  `crates/fava-live/src/derived.rs` tests (435, 448, 491); `Fava` uses `ResolvedScope::apply`
  (`crates/fava/src/lib.rs:141`, `153`). Rule: no API kept for tests ("Request::from shouldn’t be
  kept because of a fucking test!", 2026-09-11 15:42). RULE-DECIDED: delete; tests use
  `ResolvedScope::default().apply(&scope)`. Also fix `crates/fava-scope/README.md`, which names
  `Scope::resolve`. S.
- `Scope::new()` duplicates `Scope::default()`; its only caller is a fava-scope test
  (`crates/fava-scope/src/lib.rs:217`; `git grep -n 'Scope::new()' master -- crates examples`).
  Rule: one door per thing. RULE-DECIDED: delete. S.
- `crates/fava-live/src/derived.rs:386-500` keeps three tests of a `Live<Scope>` and live scope
  composition, plus a `fava-scope` dev-dependency (`crates/fava-live/Cargo.toml:13`,
  `BUILD.bazel:22`) that exists only for them. Live scopes were removed ("let's remove capability of
  live changing relays", 2026-09-17 15:01). No production `Live<Scope>`
  (`git grep 'Live<Scope>' master -- crates examples` hits only that test). RULE-DECIDED: delete
  the tests and the dev-dependency. S.
- `Scope::merge` has no non-test caller (only `crates/fava-live/src/derived.rs:432`, `478`, tests).
  It has an app job (combining a protocol crate's scope with an account), but struct-update syntax
  `Scope { account: …, ..fava_simple_groups::scope(g) }` does the same since every field is public.
  Decide with the nested-scope change, which may need it for `events_in`; delete if that change
  does not use it.
- Relay-source allowlist implemented twice: `fava-subscriptions` filters by `sources`
  (`crates/fava-subscriptions/src/lib.rs:823`), while `fava-events` `WatchOptions::sources`
  (`crates/fava-events/src/lib.rs:67-72`, `745`) and the store `query(…, sources)` also accept one,
  but every production call passes `None` (`crates/fava-subscriptions/src/lib.rs:1208-1218`;
  `fava-events` internal queries at 683, 836, 871 pass `None`; no non-test caller of
  `Events::query` in `fava`, routers, relay, publications, follows, simple-groups). Only
  tests (`crates/fava-events/tests/watch.rs:206`, store conformance) set it. Rules: one door per
  thing; no API kept for tests. Hand off to the event-store/fava-events reviewers (stay in change scope).
- `Subscriptions::subscribe` and `Subscriptions::watch` (default options,
  `crates/fava-subscriptions/src/lib.rs:1113-1115`, `1147-1149`) have only test callers; `Fava` uses
  `subscribe_with`/`watch_with` (`crates/fava/src/lib.rs:352`, `357`). Rule: no API kept for tests.
  Hand off to subscriptions.

## Summary

Verdicts: SETTLED 5 (nested scope reach; exclusive shows own events; exclusive limits publish
destinations; A8 queued publications under cache off; Scope::account is a key), RULE-DECIDED 3
(delete `Scope::resolve`, `Scope::new`, the `Live<Scope>` tests and dev-dependency; two more
hand-offs), OPEN 2 (cache-off writes; A17 empty-path subscribe), NOT-A-THING 1 (pad Unsourced line).

Order, smallest first, no dependencies between the first five:
1. Spec/pad: A8 and `Scope::account` closed; pad Unsourced and fava-accounts A14 lines removed.
2. Delete `Scope::resolve`, `Scope::new`, the fava-live `Live<Scope>` tests and dev-dependency;
   fix the fava-scope README.
3. `Source::Local` always admitted under `exclusive_relays` (one line in `relay_sources` plus tests).
4. Publish destinations limited to `on_relays ∩ exclusive_relays` (one line in
   `FavaHandle::publish` plus a test).
5. Protocol helpers take the handle (fava-follows, fava-simple-groups, three example apps); decide
   `Scope::merge` there.
6. After his answers: cache-off writes (spec only if he takes the recommendation) and A17.
