# Resolution review: event-store

Reviewer read `docs/specs/event-store.md`, `product.md`, `misc.md` and `AGENTS.md` at master
40187b4, the `fava2/loose-ends` pad (`default.md`, `questions-from-specs.md`), and the code
(`crates/fava-event-store`, `crates/fava-event-store-sqlite`, `crates/fava-event-model`, the store
calls in `crates/fava-events/src/lib.rs`). Line numbers are master's (`git show master:<path>`).
Corpus searches ran over `fava2-person.jsonl` and `predecessors-person.jsonl` with the concept and
the user's own words (terms listed per item).

### fava-event-store A5 (a held copy is verified again)

Today: `Events::accept` asks `store.has_event_id`; on `Ok(true)` it still calls `verify(event)`
(id hash plus Schnorr) before `save` records the relay (`crates/fava-events/src/lib.rs:553-566`).
The reason is the store's input type: `EventStore::save(&[VerifiedEvent], ..)`
(`crates/fava-event-store/src/lib.rs:48-52`), and `VerifiedEvent::new` always checks id and
signature (`crates/fava-event-model/src/lib.rs:46-54`).

His words:

> when relayB sends us event 1 after we have already verified event 1's signature (because relayA already sent it or because it was already in our database somehow) we skip signature verification but we byte-for-byte check that the signature is what we expect.

2026-08-12 18:11, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`. NMP; the same rule carried into fava2 below.

> * when a relay sends us an event for which we alrady have the fucking signature checked via schnorr we *can* do a string comparison to validate its good; if it's not good we know the relay is evil and can do something about it
> * events going out from the database MUST NOT BE FUCKING VALIDATED

2026-08-17 15:29, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> Even verify the ID is retardedly wrong; only verify the event and signature if it’s going to be ingested because it’s a new fucking event!!!

2026-09-14 13:16, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The plan he then
let the agent write down (15:55-16:10) said "Held copy: goes to the store unverified, which
records the source". Searched `verif`, `VerifiedEvent`, `held copy`, `byte-for-byte`, `string
comparison` after 2026-09-14: nothing later reverses it.

Verdict: SETTLED.

Work: code, M. A copy of a held id is not hashed and not Schnorr-checked. Recommended shape: the
store receives the copy as a plain event and, inside `save`, records the new source only if the
signature bytes equal the held copy's (his "*can* do a string comparison"; cheap once the
signature is readable without parsing JSON, see A15). This drops `VerifiedEvent` as the store's
input type; nothing else in the store needs it (only `fava-events` calls `save`). Files:
`fava-event-model` (`VerifiedEvent` stays a `fava-events`-internal or goes), `fava-event-store`
trait, `fava-event-store-sqlite` `save_event` (`:394-409` already handles the held-id branch),
`fava-events` `accept`, conformance cases. Risk: low; a copy whose signature differs is simply not
credited to that relay. Do after A4 (same function). Plain change, no OpenSpec needed. Shared with
the fava-events reviewer (fava-events A3).

### fava-event-store A4 (`save` returns one `Retention` per event)

Today: `save` returns `Vec<Retention>` (`Held`/`Dropped`) per input
(`crates/fava-event-store/src/lib.rs:48-52`; built at
`crates/fava-event-store-sqlite/src/lib.rs:641-662`). `fava-events` streams an event only when it
is `Held` (`crates/fava-events/src/lib.rs:674-689`) and guards against a store returning the wrong
number of results with `RetentionCountMismatch` (`:651-663`, `:966-982`). `Retention` was added in
commit 4f30de9 (2026-09-16), after the conversation below.

His words:

> why on earth would event-cache-stores' save FORCE implemetnations to return a result of what happened, return a commit number, why? DO LESS.

2026-09-14 13:53, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> why does save() need to return `kept`?

2026-09-14 15:28, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The agent answered
that one bit per event was still needed so a re-sent, already-deleted note is not shown; the user
answered with his model and on that exact case:

> 2. whatever, I don't care. if it comes to it fava event store's put can emit a signal so that we know when an event that has already been deleted was attempted to be stored, so we can send a signal to all subscribers "event id is actually dweleted" -- doesn't matter much really

2026-09-14 15:55, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The agent's next
plan said "`save` returns nothing" and listed the re-sent deleted event as an accepted gap. The
14:22 "sure, whatever" to `Changes { kept, removed }` came before 15:28 and 15:55. Searched
`retention|Held|Dropped|save\(\)|returns nothing` after 2026-09-14: no later words.

Verdict: SETTLED.

Work: delete, M. `save` returns `Result<(), EventStoreError>`. Delete `Retention`
(`fava-event-model/src/lib.rs:67-72`), `RetentionCountMismatch`, the per-event bookkeeping in the
fava-event-store-sqlite `save` (`:641-662`), and the conformance case `batch_replacement_reports_final_ordered_retention`.
`fava-events` streams what it decided at arrival, as his model has it: the replaceable LRU and
deletion targets it already computes (`crates/fava-events/src/lib.rs:571-638`). Two things change
visibly, both accepted by him: a re-sent note whose deletion is already stored can be streamed
once; an event already expired on arrival: `fava-events` skips it with one `is_expired` check at
arrival (the store still refuses to keep it). Test stores that forward `save` in
`fava-events/tests/watch.rs`, `fava-publications/tests/owner_transitions.rs`,
`fava-publications/src/lib.rs:2764`, `fava-relay/src/tests.rs:146` follow the signature. Plain
change. Do before A5.

### fava-event-store A21 (NIP-50 search still in the store's tests and benchmark)

Today: `fava-events` clears `search` before every store call (`crates/fava-events/src/lib.rs:292,
712, 780, 796`). The store itself matches with nostr's `Filter::match_event`
(`crates/fava-event-store-sqlite/src/lib.rs:1199`), which applies `search`; the conformance suite
asserts search works (`crates/fava-event-store/tests/conformance.rs:641, 650, 833`, case
`filters_time_limits_distinct_ties_and_search`), and the benchmark times "search limit 20"
(`crates/fava-event-store/tests/bench.rs:154-221, 317-318`).

His words:

> completely remove from everything anything related to nip-50 search; it's too early to support that

2026-09-15 15:06, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Searched `search|nip-?50`
after 2026-09-15: only the 09-14 18:31 complaint about a separate search path, which agrees.

Verdict: SETTLED.

Work: delete, S. Remove the two `search` cases from the conformance suite and rename the case to
`filters_time_limits_distinct_and_ties`; remove the "search limit 20" shape and its `first_word`
input from the benchmark. No store code changes: no caller hands the store a `search`. Plain change.

### fava-event-store A24 (a scope with the cache off still writes to the cache)

Today: every event a relay sends goes `fava-relay` → `Events::accept` → `store.save`
(`crates/fava-relay/src/relay.rs:792`; `crates/fava-events/src/lib.rs:649`), whatever the scope of
the subscriptions that asked for it. The scope's `cache` only decides whether stored history is
read (`include_history: self.scope.cache()`, `crates/fava/src/lib.rs:365`).

His words:

> 10 no. Also, ephemeral events should never be written to the cache.

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Question 10 was
"`cache: false` affects reads only, and every event is still written to the cache: yes. One relay
REQ serves several scopes, so 'don't store' can't be per scope."

> 6 no

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Question 6 was
whether replacements and deletions a cache-off subscription received still reach the cache.

> sources.cache = query the cache?
> …
> fava.scoped({ sources: { exclusive_relays: [relay1, relay2], relays: false, cache: false } }.subscribe(....) -> receive events without creating any REQ demands on any relay, without loading anything from the cache

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. Speaks of reading only.

Both "no" answers were given when the design delivered first and cached "fire and forget". Three
days later he chose store-before-delivery ("Adopt side-thread design", 2026-09-14 11:05) and made
`has_event_id` the gate that stops a copy from being verified twice. His rule on this kind of
conflict:

> if I say "we need X" and it makes the design for "Y" more awkward, it's much better to be aware of it, perhaps the fact that it makes Y more awkward or weird makes "we need X" not worth it.

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Searched `cache: ?false|cache off|write.{0,20}cache|written to the cache|from_stores|use_cache`
from 2026-09-01: nothing after 09-17 on writes.

Verdict: OPEN. His words say "don't write"; the architecture he chose later makes that expensive,
and he has not seen the cost.

Question: When an app turns the cache off for one subscription, should the events that
subscription's relays send still be saved to the cache?

Context: one relay REQ can serve a cache-off and a cache-on subscription at once, and an event on
the wire does not say which one it came for. Not saving means `fava-events` must work out, per
event, whether any open cache-using subscription wants it (the cache's contents then depend on
which screens happen to be open), and the "have we seen this id" check no longer knows the event,
so the same note arriving from a second relay is signature-checked again, against "verify only
once".

```rust
// Feed A: cache on.  Feed B: cache off.  Both ask relay1 for kind:1 by alice.
fava.scoped(Scope { sources: Sources { cache: Some(false), ..Default::default() }, ..Default::default() })
    .subscribe(Filter::new().kind(Kind::TextNote).author(alice))?;
// relay1 sends note N once, for both. Today N is saved; A and B both show it.
// "Don't write": N is saved only because A is open; close A first and N is not saved,
// and when relay2 later sends N it is verified again.
```

Recommendation: the cache flag controls reading only; every verified, non-ephemeral event is
saved. If he agrees, the work is spec only (drop the "not met" line in event-store and scope). If
he keeps "don't write", the work is L in `fava-events`/`fava-subscriptions` (per-event
cache-interest tracking) and the verify-once rule needs its own id set.

### fava-event-store A3 (the store takes a set of sources, not the scope)

Today: `query`/`count` take `(filters, Option<&BTreeSet<Source>>)`
(`crates/fava-event-store/src/lib.rs:58-69`); `fava` turns the scope's exclusive relays into that
set (`relay_sources`, `crates/fava/src/lib.rs:372-374`). The store reads nothing else from a scope.
`fava-scope` depends only on `nostr` (its `Cargo.toml`), so passing the scope would add no heavy
dependency.

His words:

> I think the store should use this same scope, as well as fava-events, fava-publish

2026-09-11 14:10, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent replied
that day that the scope stays in the store's API; the change to sources was never put to him.

> Each fucking crate should concern itself with what it fucking does, not with the rotation of the axis of the fucking earth!!!

2026-08-24 13:40, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

Searched `scope` with `store|cache` after 2026-09-11: the 09-15 07:36 message is about the app's
`fava.query`, not the store.

Verdict: OPEN. His words ("I think") and his crate rule point different ways, and an agent told him
the opposite of what was built.

Question: Should the cache store be handed the whole scope, or only the list of relays a read is
restricted to?

Context: of the scope's parts (account, cache on/off, relays to ask, routing, exclusive relays)
the store can use only the last; the rest is decided before the store is called (a cache-off read
never reaches it; the account only answers AUTH).

```rust
// today
fn query(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>) -> Result<Vec<EventRecord>, EventStoreError>;
// with the scope
fn query(&self, filters: &[Filter], scope: &ResolvedScope) -> Result<Vec<EventRecord>, EventStoreError>;
//   every store must then know to ignore account, routing, relays and cache
```

Recommendation: keep the source set. The app still speaks one scope; the store only sees the part
it acts on. Work either way: spec S (record the choice); code M only if he wants the scope.

### fava-event-store A15 (events stored as JSON, parsed on every read)

Today: `events.json TEXT` (`crates/fava-event-store-sqlite/src/lib.rs:32-33`), written with
`serde_json::to_string` (`:529`), read and parsed per candidate (`:1182-1198`); ids and authors are
32-byte blobs (`:32`).

His words:

> wait, are you literally just working on fixing this one thing while keeping all the bad design instead of incorporating everything we should from nostrdb? like are you not even going to replace the horrible storage of events as fucking json instead of binary??!??!

2026-07-12 21:08, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`. NMP.

> but parsing the json on the way out is a fairly expensive function, if we already parsed it I don't get why we need to store it as json; what's the point of that?

2026-08-17 15:12, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. First Fava.

> json parsing, signature verification, id verification, all that stuff is costly -- I want to understand when and how we are gating these expensive operations.

2026-09-15 09:30, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. The agent reported that
fava-event-store-sqlite stores JSON and reparses it, and proposed items including "stored events avoid JSON
reconstruction: benchmark JSON versus binary records; choose the durable representation" and
"queries materialize only delivered results". He answered:

> ok, do it, and then opus subagent to create a proposed proper, cohesive, simple-yet-correct fixes. One subagent for each item.

2026-09-15 10:34, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. Against: "the fucking space on
disk ... is so far off from being a priority" (2026-08-17 15:24) is about disk size, not read
cost. Searched `json|binary|nostrdb|reparse|decode` after 2026-09-15: nothing reverses it.

Verdict: SETTLED (the direction: no JSON parse on read). The format is the agent's.

Work: code, M. Store each event in a compact binary form (fixed 32-byte id and pubkey, 64-byte
signature, created_at, kind, then tags and content, kept exactly as they arrived so broken tags
survive) and decode that on read; measure against JSON on the 1M-event benchmark first, as he
asked in NMP ("measure things"). No compatibility: an old dev file is deleted, not read. The
`Json` error variant goes. Do after the materialization work below, so the benchmark isolates the
format. Plain change; the representation is private to fava-event-store-sqlite.

### fava-event-store pad 17 (query materialization: per-candidate `SELECT json`, `count` builds full records)

Today: for each index candidate the store runs a second `SELECT json` by rowid (with a `kind IN`
re-check) (`crates/fava-event-store-sqlite/src/lib.rs:1182-1196`), parses JSON (`:1198`), runs
`match_event` (`:1199`), then reads that event's sources with a statement prepared anew per
candidate (`read_metadata`, `:1222-1231`), even when the read is not restricted to sources and the
caller discards them. `count` runs the same path with limits off and returns `.len()` (`:685-695`,
`:1101-1108`).

His words:

> This needs PROPER SUPPORT at the store level, not a hack. /opsx:propose

2026-09-11 12:21, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, about indexes serving
every NIP-01 filter. Plus the 2026-09-15 09:30 and 10:34 messages quoted under A15 (the item
"queries materialize only delivered results: remove N+1 reads, implement direct counting").

> Keep count.

2026-09-11 13:40, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED.

Work: code, M, in `fava-event-store-sqlite` only. Fetch the event in the index query (join, one
statement per page, `prepare_cached`); read sources only when the read is restricted or the caller
needs them; answer `count` with `SELECT COUNT` when the chosen index covers every field of the
filter, and otherwise check candidates without building `EventRecord`s. Conformance
`count_equals_query_without_limit` and `indexed_queries_equal_match_event_scan` already guard it;
the benchmark measures it. Plain change. Before A15.

### fava-event-store count path (`Fava::count` never reaches the store's `count`)

Today: `Fava::count` → `Subscriptions::count`, which opens a subscription, materializes every
record and returns `.len()` (`crates/fava-subscriptions/src/lib.rs:1138-1145`). `EventStore::count`
is reached only through `Events::count` (`crates/fava-events/src/lib.rs:787-801`); no non-test code
calls `Events::count` (searched `events\.count\(|Events::count|\.events\.count` in `crates` and
`examples`: exit 1; the same search for `events\.query\(` hits two test lines). The pad's item 16
records the same.

His words: "Keep count." (2026-09-11 13:40, quoted under pad 17) keeps the store's `count`. His
rule on two ways:

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design.

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Verdict: RULE-DECIDED.

Work: code, M. `Subscriptions::count` asks the store's `count` (through `fava-events`) and adds the
queued, not-yet-stored publications that match; it stops materializing. Depends on pad 17 (a real
count) and on the fava-events reviewer's decision about `Events::query`/`count` (his "remove",
2026-09-14 16:24): if `Events::count` goes, this becomes its one production caller or the store's
`count` has none. Plain change.

### fava-event-store A18 (`SqliteEventStore::open` and its schema check)

Today: two constructors. `create` makes or opens any file with `CREATE TABLE IF NOT EXISTS`
(`crates/fava-event-store-sqlite/src/lib.rs:188-195`, `:31-54`). `open` refuses a file that is not
WAL or lacks a table, through a read-only check connection (`:198-233`, list `:56-72`). Every app,
example, README and non-store test uses `create`; `open` is called only by the store's own tests
(`:1312-1342`, inside `#[cfg(test)]` from `:1251`) and the conformance fixture's reopen
(`crates/fava-event-store/tests/conformance.rs:1249, 1264`). Searched
`SqliteEventStore::(open|create)` over `crates` and `examples`.

His words:

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless -- there's literally nothing to be migrated so what's the point of testing how they perform under seeing a schema that will never be seen? those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Four minutes later he
kept one such check for the first Fava's redb store ("Keep it (Recommended)"); that was another
codebase's store.

> so you're saying "two consumers"... one is the examples thing you just added, the other are fucking tests?
>
> and because of that this shitty stupid thing can't be deleted? are you serious?

2026-09-02 20:59, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Verdict: RULE-DECIDED (one door; no API kept for tests). The 17:58 keep does not bind here: no app
opens a fava2 cache through a checking door.

Work: delete, S. Remove `open`, `REQUIRED_OBJECTS`, the four refusal tests and the
`InvalidDatabase` uses tied to them; the conformance fixture reopens with the one constructor.
Name: the one constructor keeps the name `create` unless the name review prefers `open` (rusqlite's
`Connection::open` also creates a missing file); no new name is introduced. README of the crate
updated. Leaves the redb publication-store tests to the verification/fava-publications reviewers. Plain
change.

### fava-event-store construction (stores passed when fava is built; crates grouped in folders)

Today: the app builds the store, wraps it (`Events::new(store)`), builds `Accounts` and
`Publications`, then calls `Fava::new(accounts, events, publications)`
(`crates/fava/src/lib.rs:84-90`; e.g. `examples/e2e/reactive-feed/main.rs:95-109`). Crates sit flat
under `crates/` (`git ls-tree -d master crates/`: 22 flat directories, no `crates/stores`).

His words:

> 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... })
>
> 3. I don't know if it's idiomatic to organize crates this way, but wouldn't it be nicer to have crates/routers/outbox/ which defines Fava::Routers::Outbox.new(), for example? or crates/stores/event-cache-sqlite which defines Fava::Store::EventCacheSqlite.new()

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 2/3. Perfect. We're in convergenace on that point. Mark this part as settled in a file of API-EXPLORATION-CONVERGED.md so we track the things we've agreed on.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> I wanted that installing routers should be done at fava construction, no "install_routers" thing just like Fava::new().routers([ router1, outbox, whatever ])

2026-09-10 10:49, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. Today's "ok" (Sep 24-25) to
keeping master's `Fava` shape covers cloning, not construction. Searched
`\.stores\(|crates/stores|crates/routers|Fava::new|folder|flat` after 2026-09-07: no reversal.

Verdict: SETTLED (shape; the syntax was marked illustrative).

Work: code, L, owned by the fava reviewer. For this area: the app hands fava a store
(`.stores(..)` or the idiomatic equivalent) and never calls `Events::new`; `fava-event-store` and
`fava-event-store-sqlite` move under `crates/stores/` (Cargo members, Bazel labels, every
`BUILD.bazel` dep). Do last; it touches every example.

## Simplify / cohesion

- Two hand-written LRUs with linear upkeep on the hot path: `RecentIds` in fava-event-store-sqlite
  (`crates/fava-event-store-sqlite/src/lib.rs:136-179`; `touch` does `VecDeque::retain` over up to
  4,096 ids, `remove_bytes` scans every key) and `LruMap` in `fava-events` (`:425-460`, same
  `retain`). `has_event_id` also takes the writer connection's mutex before looking at the LRU
  (`:578-582`), so every duplicate check from every relay waits behind a running save; multiplexing
  is his headline measure. Use one LRU crate for both and check the LRU without the writer lock.
  He asked this for routing: "we should probably use an actual lru crate instead of implementing
  our own?" (2026-09-07 09:26, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`).
- `RetentionCountMismatch` (`crates/fava-events/src/lib.rs:966-982`) defends against a store bug;
  goes with A4 (no protection machinery).
- One rule, six doors: `search` is cleared in `fava-events` four times (`:292, 712, 780, 796`), in
  `fava-subscriptions` (`src/lib.rs:1180`) and in `fava-relay` (`src/wire.rs:84`). Clear it once
  where filters enter; owners: events and fava-subscriptions reviewers.
- `RepostTarget::try_from` re-verifies an event's id and signature
  (`crates/fava-publications/src/lib.rs:213-221`), typically one read out of the cache; he said
  "sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST" (2026-08-17 15:15, Claude Code
  session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`). Owner: fava-publications reviewer.
- `MAX_RANGES = 4_096` (`crates/fava-event-store-sqlite/src/lib.rs:22`, used `:1006-1079`) is an
  invented planner threshold (a fall-through, not a refusal). His 2026-08-26 13:30 "if we can get
  rid of them that would be a lot better" (Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`)
  applies; choose the driver by estimated range count instead. Low priority; fold into pad 17.
- Stale pointers: `// Prescribed by event-cache-stores design decision 7`
  (`crates/fava-event-store-sqlite/src/lib.rs:30`) names an archived OpenSpec change;
  `crates/fava-event-store/README.md:10-12` says a new engine invokes `conformance!` in its own
  `tests/conformance.rs`, but the only invocation is in `fava-event-store`
  (`tests/conformance.rs:1270`); `crates/fava-event-model/README.md` lists `Retention` and
  "`VerifiedEvent` is the only store input" (both change with A4/A5).
- `SqliteEventStoreError::InvalidDatabase` also guards the store's own rows (relay URL missing or
  unparsable, `:1240-1245`); after A18 that is its only use. Fold into a plain SQLite/decoding error.

## Summary

SETTLED 6 (A5, A4, A21, A15, pad 17, construction); RULE-DECIDED 2 (count path, A18); OPEN 2 (A24,
A3); NOT-A-THING 0.

Order: (1) A21 test/benchmark cleanup, S. (2) A18 delete `open`, S, with the stale-pointer doc
fixes. (3) A4 `save` returns nothing, M. (4) A5 copies unverified, M (same function as 3; the
signature comparison is cheapest after 6). (5) Pad 17 materialization and real `count`, M, with the
LRU/writer-lock fix. (6) A15 binary form, measured against JSON, M. (7) Count path through the
store, M (after 5 and the fava-events decision on `Events::count`). (8) Construction and `crates/stores/`,
L, with the fava owner. A24 and A3 wait on him; neither blocks 1-7.
